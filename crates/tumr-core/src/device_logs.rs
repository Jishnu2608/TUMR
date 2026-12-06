//! USB-401: the device log (logcat) per device, with the retention the owner decided (USB-D6).
//!
//! * A stream per device (`adb logcat -v epoch -T 1`, new lines only) while a session uses it;
//!   lines go to a bounded in-memory buffer (what clients read) and to a retention file.
//! * Retention files: `<home>/device-logs/<device id>/<run start ms>.log`, local only. A "run"
//!   is one stream (session start, reattach, Core restart). Kept: the current and the previous
//!   run per device ([`KEEP_RUNS`]), never older than 7 days ([`MAX_AGE`]), all together at
//!   most `[storage] device_logs_cap_mb` (default [`DEFAULT_CAP_MB`]); enforced at Core start,
//!   at each new run and while writing.
//! * **Clear** empties the visible buffer only: never `logcat -c`, never a retained file.
//!   **Delete retained logs** removes the files, only when confirmed.
//! * Export is always sanitised (DIA-005) and carries a personal-data warning; there is no raw
//!   export. Nothing in this module uses the network.
//!
//! The phone's serial is used for adb only; folders and clients see the opaque device ID.

use std::collections::{HashMap, VecDeque};
use std::fmt::Write as _;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use serde::Serialize;

/// Runs kept per device: the current and the previous one.
pub const KEEP_RUNS: usize = 2;
/// Retained logs are never older than this.
pub const MAX_AGE: Duration = Duration::from_secs(7 * 24 * 3600);
/// Default for `[storage] device_logs_cap_mb`.
pub const DEFAULT_CAP_MB: u64 = 200;
/// Lines kept in memory per device (what clients read).
pub const BUFFER_LINES: usize = 20_000;
/// USB-403: bytes of log text kept in memory per device; the oldest lines go first.
pub const BUFFER_BYTES: usize = 8 * 1024 * 1024;
/// USB-403: the longest log line kept (longer ones are cut, marked).
pub const MAX_LINE: usize = 4096;
/// USB-403: the longest tag kept.
pub const MAX_TAG: usize = 128;

/// USB-403: `text` cut to at most `max` bytes at a character boundary, marked when cut.
#[must_use]
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max.saturating_sub(16);
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{} …[cut]", &text[..end])
}
/// The warning every export carries.
pub const EXPORT_WARNING: &str = "Device logs may contain personal information that apps wrote (names, messages, places, account details). TUMR masked known secrets and e-mail addresses; check the file before sharing it.";

/// One device log line.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct DevLine {
    pub seq: u64,
    pub at_ms: u64,
    pub pid: u32,
    pub level: char,
    pub tag: String,
    pub text: String,
}

/// What a client asks for (all optional).
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub since: u64,
    pub pids: Option<Vec<u32>>,
    pub min_level: Option<char>,
    pub tag: Option<String>,
    pub grep: Option<String>,
    pub from_ms: Option<u64>,
    pub to_ms: Option<u64>,
}

/// Severity order of logcat levels.
#[must_use]
pub fn level_rank(c: char) -> u8 {
    match c.to_ascii_uppercase() {
        'D' => 1,
        'I' => 2,
        'W' => 3,
        'E' => 4,
        'F' | 'A' => 5,
        _ => 0,
    }
}

impl Filter {
    #[must_use]
    pub fn matches(&self, l: &DevLine) -> bool {
        l.seq > self.since
            && self.pids.as_ref().is_none_or(|p| p.contains(&l.pid))
            && self
                .min_level
                .is_none_or(|m| level_rank(l.level) >= level_rank(m))
            && self
                .tag
                .as_deref()
                .is_none_or(|t| l.tag.eq_ignore_ascii_case(t))
            && self.from_ms.is_none_or(|f| l.at_ms >= f)
            && self.to_ms.is_none_or(|t| l.at_ms <= t)
            && self.grep.as_deref().is_none_or(|g| {
                let g = g.to_lowercase();
                l.text.to_lowercase().contains(&g) || l.tag.to_lowercase().contains(&g)
            })
    }
}

/// The in-memory lines of one device (bounded; Clear hides what is there now).
#[derive(Debug, Default)]
pub struct Buffer {
    lines: VecDeque<DevLine>,
    next: u64,
    /// Lines up to this sequence number were cleared from the view.
    cleared_at: u64,
    /// USB-403: text bytes held now.
    bytes: usize,
    /// USB-403: lines dropped to stay under the limits (count since start).
    pub dropped: u64,
}

impl Buffer {
    pub fn push(&mut self, at_ms: u64, pid: u32, level: char, tag: &str, text: &str) {
        self.next += 1;
        let tag = clip(tag, MAX_TAG);
        let text = clip(text, MAX_LINE);
        self.bytes += tag.len() + text.len();
        self.lines.push_back(DevLine {
            seq: self.next,
            at_ms,
            pid,
            level,
            tag,
            text,
        });
        // USB-403: line count and bytes both bounded; the oldest go first
        while self.lines.len() > BUFFER_LINES || self.bytes > BUFFER_BYTES {
            match self.lines.pop_front() {
                Some(old) => {
                    self.bytes = self.bytes.saturating_sub(old.tag.len() + old.text.len());
                    self.dropped += 1;
                }
                None => break,
            }
        }
    }

    /// USB-404: the newest line `f` turns into a value (e.g. a start-up time).
    pub fn newest<T>(&self, f: impl Fn(&DevLine) -> Option<T>) -> Option<T> {
        self.lines.iter().rev().find_map(f)
    }

    /// USB-403: text bytes held now.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// USB-D6 (1): Clear = the visible buffer only.
    pub fn clear(&mut self) {
        self.cleared_at = self.next;
    }

    /// Lines after the filter's cursor (at most `limit`, the newest) and the next cursor.
    #[must_use]
    pub fn read(&self, f: &Filter, limit: usize) -> (Vec<DevLine>, u64) {
        let mut v: Vec<DevLine> = self
            .lines
            .iter()
            .filter(|l| l.seq > self.cleared_at && f.matches(l))
            .cloned()
            .collect();
        let skip = v.len().saturating_sub(limit);
        v.drain(..skip);
        (v, self.next)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.lines.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}

/// `<home>/device-logs`.
#[must_use]
pub fn root(home: &Path) -> PathBuf {
    home.join("device-logs")
}

/// A retained run file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunFile {
    pub path: PathBuf,
    pub started_ms: u64,
    pub size: u64,
    pub modified: SystemTime,
}

/// The run files of one device folder, newest first.
#[must_use]
pub fn runs(dir: &Path) -> Vec<RunFile> {
    let mut v: Vec<RunFile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let started_ms = p
                .file_stem()?
                .to_str()?
                .parse::<u64>()
                .ok()
                .filter(|_| p.extension().is_some_and(|x| x == "log"))?;
            let m = e.metadata().ok()?;
            Some(RunFile {
                path: p,
                started_ms,
                size: m.len(),
                modified: m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            })
        })
        .collect();
    v.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
    v
}

/// USB-D6 retention over all device folders: runs beyond [`KEEP_RUNS`] per device, files older
/// than `max_age`, then the oldest files until the total is under `cap_bytes`. `active` files
/// (being written) are never deleted. Returns what was removed.
#[must_use = "the removed files are worth logging"]
pub fn prune(
    root: &Path,
    active: &[PathBuf],
    keep_runs: usize,
    max_age: Duration,
    cap_bytes: u64,
    now: SystemTime,
) -> Vec<PathBuf> {
    let mut removed = Vec::new();
    let mut left: Vec<RunFile> = Vec::new();
    for dev in std::fs::read_dir(root).into_iter().flatten().flatten() {
        if !dev.path().is_dir() {
            continue;
        }
        for (i, r) in runs(&dev.path()).into_iter().enumerate() {
            let old = now
                .duration_since(r.modified)
                .is_ok_and(|age| age > max_age);
            if !active.contains(&r.path) && (i >= keep_runs || old) {
                if std::fs::remove_file(&r.path).is_ok() {
                    removed.push(r.path);
                }
            } else {
                left.push(r);
            }
        }
    }
    let mut total: u64 = left.iter().map(|r| r.size).sum();
    left.sort_by_key(|r| r.started_ms);
    for r in left {
        if total <= cap_bytes {
            break;
        }
        if active.contains(&r.path) {
            continue;
        }
        if std::fs::remove_file(&r.path).is_ok() {
            total = total.saturating_sub(r.size);
            removed.push(r.path);
        }
    }
    removed
}

/// USB-D6: a sanitised export of the retained runs of one device (oldest first), with the
/// warning on top. There is no raw variant.
#[must_use]
pub fn export_text(device_id: &str, files: &[RunFile]) -> String {
    let mut out =
        format!("# TUMR device log export — device {device_id} — sanitised\n# {EXPORT_WARNING}\n");
    let mut files: Vec<&RunFile> = files.iter().collect();
    files.sort_by_key(|r| r.started_ms);
    for r in files {
        let _ = write!(out, "\n# run started {} (Unix ms)\n", r.started_ms);
        if let Ok(f) = std::fs::File::open(&r.path) {
            for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                out.push_str(&tumr_diagnostics::sanitize(&line));
                out.push('\n');
            }
        }
    }
    out
}

/// One device's live stream.
#[derive(Debug)]
pub struct Stream {
    pub device_id: String,
    pub file: PathBuf,
    pub buffer: Arc<Mutex<Buffer>>,
    /// USB-502-Q1: "this phone keeps only about N s of log", measured after the start.
    pub note: Arc<Mutex<Option<String>>>,
    /// The running `adb logcat`; replaced when the reader restarts it (USB-507).
    child: Arc<Mutex<Option<std::process::Child>>>,
    /// Set when the stream ends, so the reader does not restart it.
    stopped: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stopped
            .store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(mut c) = self
            .child
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

/// USB-507: the line TUMR adds where the phone's log reader stopped and was restarted.
pub const GAP_MARKER: &str =
    "TUMR: the phone's log reader stopped (the phone dropped it, often under a log flood) and was restarted; lines in between may be missing";

/// USB-701: whether `adb get-state` says the device is online (a few seconds at most).
fn device_ready(adb: (&Path, u16), serial: &str) -> bool {
    let mut cmd = std::process::Command::new(adb.0);
    cmd.args(["-P", &adb.1.to_string(), "-s", serial, "get-state"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "device")
}

/// USB-701: Core's own helper processes (device log readers) live in one kill-on-close job, so
/// Windows ends them when the Core ends — also when it is killed.
pub fn core_children() -> Option<&'static tumr_platform::job::KillOnCloseJob> {
    static JOB: std::sync::OnceLock<Option<tumr_platform::job::KillOnCloseJob>> =
        std::sync::OnceLock::new();
    JOB.get_or_init(|| tumr_platform::job::KillOnCloseJob::new().ok())
        .as_ref()
}

/// `adb logcat` for one device: new lines only, or from `since` (`-v epoch` time) after a restart.
fn spawn_logcat(
    adb: (&Path, u16),
    serial: &str,
    since: Option<&str>,
) -> Result<std::process::Child, String> {
    let mut cmd = std::process::Command::new(adb.0);
    cmd.args([
        "-P",
        &adb.1.to_string(),
        "-s",
        serial,
        "logcat",
        "-v",
        "epoch",
        "-T",
    ])
    .arg(since.unwrap_or("1"))
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("cannot start adb logcat: {e}"))?;
    if let Some(job) = core_children() {
        let _ = job.assign(&child);
    }
    Ok(child)
}

/// All device streams of the Core.
#[derive(Debug, Default)]
pub struct DeviceLogs {
    pub streams: HashMap<String, Stream>,
}

impl DeviceLogs {
    /// Files being written now (never pruned).
    #[must_use]
    pub fn active(&self) -> Vec<PathBuf> {
        self.streams.values().map(|s| s.file.clone()).collect()
    }
}

/// Starts (or restarts: a new run) the stream of a device. `adb` is TUMR's adb, `cap_bytes` the
/// storage cap.
///
/// # Errors
/// adb cannot be started or the folder cannot be created.
#[allow(clippy::too_many_lines)] // spawn, register, prune, then the reader thread
pub fn start(
    logs: &Mutex<DeviceLogs>,
    home: &Path,
    adb: (&Path, u16),
    serial: &str,
    device_id: &str,
    cap_bytes: u64,
) -> Result<(), String> {
    let dir = root(home).join(device_id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let started = crate::diag_api::now_ms();
    let file = dir.join(format!("{started}.log"));
    // exists before the retention check below, so it counts as the newest run
    std::fs::File::create(&file).map_err(|e| e.to_string())?;
    let mut child = spawn_logcat(adb, serial, None)?;
    let stdout = child.stdout.take().ok_or("adb logcat gave no output")?;
    let child = Arc::new(Mutex::new(Some(child)));
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let buffer = Arc::new(Mutex::new(Buffer::default()));
    // USB-502-Q1: measured in the background (reads the phone's buffer once, read only)
    let note = Arc::new(Mutex::new(None));
    {
        let (note, serial, port) = (note.clone(), serial.to_string(), adb.1);
        std::thread::spawn(move || {
            let n = tumr_device::perf::log_window(port, &serial)
                .and_then(tumr_device::perf::log_window_note);
            *note.lock().unwrap_or_else(PoisonError::into_inner) = n;
        });
    }
    {
        let mut g = logs.lock().unwrap_or_else(PoisonError::into_inner);
        // a new run: the previous stream of this device ends (its file is the previous run)
        g.streams.remove(device_id);
        g.streams.insert(
            device_id.to_string(),
            Stream {
                device_id: device_id.to_string(),
                file: file.clone(),
                buffer: buffer.clone(),
                note,
                child: child.clone(),
                stopped: stopped.clone(),
            },
        );
        let active = g.active();
        let removed = prune(
            &root(home),
            &active,
            KEEP_RUNS,
            MAX_AGE,
            cap_bytes,
            SystemTime::now(),
        );
        if !removed.is_empty() {
            tracing::info!(
                files = removed.len(),
                "device logs: retention removed old runs"
            );
        }
    }
    let home = home.to_path_buf();
    let (adb_path, adb_port, serial) = (adb.0.to_path_buf(), adb.1, serial.to_string());
    let _ = std::thread::Builder::new()
        .name("tumr-device-log".into())
        .spawn(move || {
            let Ok(f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
            else {
                return;
            };
            let mut out = std::io::BufWriter::new(f);
            let mut written: u64 = 0;
            let mut since_prune: u64 = 0;
            let mut stdout = Some(stdout);
            let mut last_time: Option<String> = None;
            let mut restarts: u32 = 0;
            // USB-507: the phone may drop a reader that falls behind (seen under a 10 000
            // lines/s flood); restart from the last line seen while the stream is wanted
            loop {
                let Some(reader) = stdout.take() else { break };
                let mut got_any = false;
                for line in std::io::BufReader::new(reader)
                    .lines()
                    .map_while(Result::ok)
                {
                    got_any = true;
                    if let Some(t) = line.split_whitespace().next() {
                        if t.contains('.') && t.starts_with(|c: char| c.is_ascii_digit()) {
                            last_time = Some(t.to_string());
                        }
                    }
                    // USB-506: file contents, places and nearby devices never reach the disk
                    let line = tumr_diagnostics::privacy_mask(&line);
                    // the run's own file never grows past the whole cap
                    if written + (line.len() as u64) < cap_bytes {
                        let _ = writeln!(out, "{line}");
                        written += line.len() as u64 + 1;
                        since_prune += line.len() as u64 + 1;
                    }
                    if let Some((ms, pid, level, tag, text)) =
                        crate::diag_api::parse_epoch_line(&line)
                    {
                        buffer
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .push(ms, pid, level, &tag, &text);
                    }
                    // the cap over all devices, now and then while writing
                    if since_prune > 4 * 1024 * 1024 {
                        since_prune = 0;
                        let _ = out.flush();
                        let _ = prune(
                            &root(&home),
                            std::slice::from_ref(&file),
                            KEEP_RUNS,
                            MAX_AGE,
                            cap_bytes,
                            SystemTime::now(),
                        );
                    }
                }
                let _ = out.flush();
                if stopped.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                // a reader that keeps dying (device gone): back off, give up after ~2 minutes
                restarts = if got_any { 0 } else { restarts + 1 };
                if restarts > 20 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(
                    500 * u64::from(restarts.min(10)) + 200,
                ));
                if stopped.load(std::sync::atomic::Ordering::SeqCst) {
                    break;
                }
                // USB-701: only when the phone is back (a reader started for a missing phone hangs
                // waiting for it, and the loop would pile them up: 79 were seen), and only after
                // the previous reader has ended
                if !device_ready((&adb_path, adb_port), &serial) {
                    restarts += 1;
                    continue;
                }
                if let Some(mut old) = child.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    let _ = old.kill();
                    let _ = old.wait();
                }
                let Ok(mut c) = spawn_logcat((&adb_path, adb_port), &serial, last_time.as_deref())
                else {
                    restarts += 1;
                    continue;
                };
                stdout = c.stdout.take();
                *child.lock().unwrap_or_else(PoisonError::into_inner) = Some(c);
                if got_any {
                    tracing::warn!("device log: the phone's log reader stopped; restarted");
                    let at = crate::diag_api::now_ms();
                    let _ = writeln!(out, "# {GAP_MARKER}");
                    buffer
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(at, 0, 'W', "TUMR", GAP_MARKER);
                }
            }
        });
    Ok(())
}

/// Ends a device's stream (its file stays as a retained run).
pub fn stop(logs: &Mutex<DeviceLogs>, device_id: &str) {
    logs.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .streams
        .remove(device_id);
}

/// USB-D6 (2): deletes the retained runs of `device_id` (all devices when `None`); the file a
/// stream writes now is emptied, not removed. Returns how many files were deleted or emptied.
pub fn delete_retained(logs: &Mutex<DeviceLogs>, home: &Path, device_id: Option<&str>) -> usize {
    let active = logs.lock().unwrap_or_else(PoisonError::into_inner).active();
    let mut n = 0;
    let dirs: Vec<PathBuf> = match device_id {
        Some(d) => vec![root(home).join(d)],
        None => std::fs::read_dir(root(home))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect(),
    };
    for dir in dirs {
        for r in runs(&dir) {
            let ok = if active.contains(&r.path) {
                std::fs::OpenOptions::new()
                    .write(true)
                    .truncate(true)
                    .open(&r.path)
                    .is_ok()
            } else {
                std::fs::remove_file(&r.path).is_ok()
            };
            if ok {
                n += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-devlogs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn run(dir: &Path, started: u64, bytes: usize) -> PathBuf {
        std::fs::create_dir_all(dir).unwrap();
        let p = dir.join(format!("{started}.log"));
        std::fs::write(&p, vec![b'x'; bytes]).unwrap();
        p
    }

    #[test]
    fn a_third_run_removes_the_oldest() {
        let root = tmp("runs");
        let dev = root.join("d-0123456789ab");
        let a = run(&dev, 1000, 10);
        let b = run(&dev, 2000, 10);
        let c = run(&dev, 3000, 10);
        let removed = prune(
            &root,
            std::slice::from_ref(&c),
            KEEP_RUNS,
            MAX_AGE,
            u64::MAX,
            SystemTime::now(),
        );
        assert_eq!(removed, vec![a.clone()]);
        assert!(!a.exists() && b.exists() && c.exists());
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn logs_older_than_seven_days_go() {
        let root = tmp("age");
        let dev = root.join("d-0123456789ab");
        let a = run(&dev, 1000, 10);
        let later = SystemTime::now() + MAX_AGE + Duration::from_secs(60);
        assert_eq!(
            prune(&root, &[], KEEP_RUNS, MAX_AGE, u64::MAX, later),
            vec![a]
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn the_size_cap_removes_the_oldest_first_but_never_the_active_file() {
        let root = tmp("cap");
        let p1 = run(&root.join("d-aaaaaaaaaaaa"), 1000, 600);
        let p2 = run(&root.join("d-bbbbbbbbbbbb"), 2000, 600);
        let p3 = run(&root.join("d-bbbbbbbbbbbb"), 3000, 600);
        // cap 1000 bytes: 1800 → remove 1000.log (oldest), still 1200 > 1000 → 2000.log
        let removed = prune(
            &root,
            std::slice::from_ref(&p3),
            KEEP_RUNS,
            MAX_AGE,
            1000,
            SystemTime::now(),
        );
        assert_eq!(removed, vec![p1.clone(), p2.clone()]);
        assert!(p3.exists(), "the file being written stays");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn filters() {
        let mut b = Buffer::default();
        b.push(1000, 10, 'D', "App", "starting");
        b.push(2000, 11, 'E', "Other", "boom user@example.com");
        b.push(3000, 10, 'W', "App", "slow");
        let all = |f: Filter| {
            b.read(&f, 100)
                .0
                .into_iter()
                .map(|l| l.seq)
                .collect::<Vec<_>>()
        };
        assert_eq!(all(Filter::default()), [1, 2, 3]);
        assert_eq!(
            all(Filter {
                pids: Some(vec![10]),
                ..Filter::default()
            }),
            [1, 3]
        );
        assert_eq!(
            all(Filter {
                min_level: Some('W'),
                ..Filter::default()
            }),
            [2, 3]
        );
        assert_eq!(
            all(Filter {
                tag: Some("app".into()),
                ..Filter::default()
            }),
            [1, 3]
        );
        assert_eq!(
            all(Filter {
                grep: Some("BOOM".into()),
                ..Filter::default()
            }),
            [2]
        );
        assert_eq!(
            all(Filter {
                from_ms: Some(1500),
                to_ms: Some(2500),
                ..Filter::default()
            }),
            [2]
        );
        assert_eq!(
            all(Filter {
                since: 2,
                ..Filter::default()
            }),
            [3]
        );
        assert_eq!(
            b.read(&Filter::default(), 1).0.len(),
            1,
            "limit keeps the newest"
        );
    }

    /// USB-403: 10 000 lines a second for 10 minutes (6 million lines, here with long lines so
    /// the byte limit is what holds) never holds more than the limits, and pushing is far faster
    /// than 10 000 lines a second.
    #[test]
    #[allow(clippy::cast_precision_loss)] // a rate, for the message
    fn a_log_flood_stays_within_the_limits() {
        let mut b = Buffer::default();
        let long = "x".repeat(10_000); // clipped to MAX_LINE
        let line = "ActivityManager: Start proc 12345:com.example/u0a301 for top-activity";
        let t0 = std::time::Instant::now();
        let total: u64 = 6_000_000;
        for i in 0..total {
            let text = if i % 1000 == 0 { long.as_str() } else { line };
            b.push(i, 1, 'I', "Tag", text);
        }
        let secs = t0.elapsed().as_secs_f64();
        assert!(b.len() <= BUFFER_LINES);
        assert!(b.bytes() <= BUFFER_BYTES, "{} bytes", b.bytes());
        assert_eq!(b.dropped + b.len() as u64, total);
        assert!(
            (total as f64) / secs > 10_000.0,
            "{:.0} lines/s",
            (total as f64) / secs
        );
        let (v, _) = b.read(&Filter::default(), 5);
        assert!(v.iter().all(|l| l.text.len() <= MAX_LINE));
    }

    #[test]
    fn long_lines_are_cut_at_a_character_boundary() {
        let s = "é".repeat(5000);
        let c = clip(&s, MAX_LINE);
        assert!(c.len() <= MAX_LINE && c.ends_with("…[cut]"));
        assert_eq!(clip("short", MAX_LINE), "short");
    }

    /// USB-506: an export holds no file contents, places or nearby devices, and no serial.
    #[test]
    fn exports_hold_no_file_payloads_or_places() {
        let home = tmp("privacy");
        let dev = root(&home).join("d-0123456789ab");
        std::fs::create_dir_all(&dev).unwrap();
        let f = dev.join("1000.log");
        let png = format!("data:image/jpeg;base64,{}", "/9j/4AAQSkZJRg".repeat(30));
        std::fs::write(
            &f,
            format!(
                "1.0 1 1 I Cam: frame {png}\n1.0 1 1 I Loc: Location[fused 12.971599,77.594566]\n1.0 1 1 I Bt: seen AA:BB:CC:DD:EE:FF\n"
            ),
        )
        .unwrap();
        let t = export_text(
            "d-0123456789ab",
            &[RunFile {
                path: f,
                started_ms: 1000,
                size: 0,
                modified: SystemTime::now(),
            }],
        );
        for bad in ["base64,", "/9j/4AAQ", "12.971599", "AA:BB:CC:DD:EE:FF"] {
            assert!(!t.contains(bad), "{bad} in the export:\n{t}");
        }
        assert!(
            t.contains("[file data]") && t.contains("[location]") && t.contains("[device address]")
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn clear_hides_the_view_only() {
        let root = tmp("clear");
        let dev = root.join("d-0123456789ab");
        let f = run(&dev, 1000, 10);
        let mut b = Buffer::default();
        b.push(1, 1, 'I', "t", "a");
        b.clear();
        b.push(2, 1, 'I', "t", "b");
        let (v, _) = b.read(&Filter::default(), 100);
        assert_eq!(v.iter().map(|l| l.text.as_str()).collect::<Vec<_>>(), ["b"]);
        assert!(f.exists(), "Clear never touches retained files");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn delete_retained_removes_files_and_empties_the_active_one() {
        let home = tmp("delete");
        let dev = root(&home).join("d-0123456789ab");
        let old = run(&dev, 1000, 10);
        let cur = run(&dev, 2000, 10);
        let logs = Mutex::new(DeviceLogs::default());
        logs.lock().unwrap().streams.insert(
            "d-0123456789ab".into(),
            Stream {
                device_id: "d-0123456789ab".into(),
                file: cur.clone(),
                buffer: Arc::default(),
                note: Arc::default(),
                child: Arc::default(),
                stopped: Arc::default(),
            },
        );
        assert_eq!(delete_retained(&logs, &home, Some("d-0123456789ab")), 2);
        assert!(!old.exists());
        assert_eq!(
            std::fs::metadata(&cur).unwrap().len(),
            0,
            "the active file is emptied"
        );
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn export_is_sanitised_and_warns() {
        let root = tmp("export");
        let p = root.join("1000.log");
        std::fs::write(
            &p,
            "1.0 1 1 I Mail: to someone@example.com password=hunter2\n",
        )
        .unwrap();
        let files = runs(&root);
        let t = export_text("d-0123456789ab", &files);
        assert!(t.contains(EXPORT_WARNING));
        assert!(
            !t.contains("someone@example.com") && !t.contains("hunter2"),
            "{t}"
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn never_clears_the_phone_log_and_never_uses_the_network() {
        let src = include_str!("device_logs.rs");
        let code = src.split("#[cfg(test)]").next().unwrap();
        for bad in ["logcat\", \"-c", "\"-c\"", "http://", "https://", "reqwest"] {
            assert!(!code.contains(bad), "{bad}");
        }
    }
}

#[cfg(test)]
mod reader_speed {
    /// USB-507-F1: what one device-log line costs in the reader (mask, parse, buffer).
    /// `cargo test -p tumr-core --release reader_speed -- --ignored --nocapture`
    #[test]
    #[ignore = "measurement"]
    fn per_line_cost() {
        let line = "1700000000.269  4242  4242 I TumrHw  : flood line 5992900 of the USB-507 memory test, padding to a typical log line length";
        let n: u32 = 200_000;
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(tumr_diagnostics::privacy_mask(line));
        }
        let mask = t.elapsed().as_secs_f64();
        let t = std::time::Instant::now();
        for _ in 0..n {
            std::hint::black_box(crate::diag_api::parse_epoch_line(line));
        }
        let parse = t.elapsed().as_secs_f64();
        let mut b = super::Buffer::default();
        let t = std::time::Instant::now();
        for i in 0..n {
            b.push(
                u64::from(i),
                1,
                'I',
                "TumrHw",
                "flood line padding to a typical log line length",
            );
        }
        let push = t.elapsed().as_secs_f64();
        let per = |s: f64| s / f64::from(n) * 1e6;
        println!(
            "per line: mask {:.2} µs, parse {:.2} µs, push {:.2} µs -> {:.0} lines/s",
            per(mask),
            per(parse),
            per(push),
            f64::from(n) / (mask + parse + push)
        );
    }
}
