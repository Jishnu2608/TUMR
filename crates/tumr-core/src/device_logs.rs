//! USB-401: the device log (logcat) per device, with the retention the owner decided (USB-D6).
//!
//! * A stream per device (`adb logcat -v epoch -T 1`, new lines only) while a session uses it;
//!   lines go to a bounded in-memory buffer (what clients read) and to a retention file.
//! * Retention files: `<home>/device-logs/<device id>/<run start ms>.log`, local only. A "run"
//!   is one session on a device: a reconnect or a switch back continues its file (TB-57). Kept: the current and the previous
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

/// OPT-113: the tags under which Android writes about apps that start, crash or do not answer.
const ABOUT_APPS: &[&str] = &[
    "ActivityManager",
    "ActivityTaskManager",
    "AndroidRuntime",
    "DEBUG",
    "crash_dump64",
    "crash_dump32",
    "libc",
    "tombstoned",
    "Zygote",
    "Process",
];

/// The in-memory lines of one device (bounded; Clear hides what is there now).
#[derive(Debug, Default)]
pub struct Buffer {
    lines: VecDeque<DevLine>,
    next: u64,
    /// Lines up to this sequence number were cleared from the view.
    cleared_at: u64,
    /// Device time of the newest line when the view was cleared.
    cleared_ms: u64,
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

    /// OPT-113: whether lines after `since` may concern an app: Android's own lines about starts,
    /// crashes and apps that do not answer, or a line of one of its processes. When lines were
    /// dropped meanwhile the answer is yes. Also the cursor for the next question.
    #[must_use]
    pub fn news(&self, since: u64, pids: &std::collections::HashSet<u32>) -> (bool, u64) {
        let unseen = self
            .lines
            .front()
            .is_none_or(|first| first.seq > since.saturating_add(1));
        let news = (unseen && self.next > since)
            || self
                .lines
                .iter()
                .rev()
                .take_while(|l| l.seq > since)
                .any(|l| pids.contains(&l.pid) || l.level == 'F' || ABOUT_APPS.contains(&&*l.tag));
        (news, self.next)
    }

    /// USB-403: text bytes held now.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// USB-D6 (1): Clear = the visible buffer only.
    pub fn clear(&mut self) {
        self.cleared_at = self.next;
        self.cleared_ms = self.lines.iter().map(|l| l.at_ms).max().unwrap_or(0);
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
        // TB-23: a line that came late stands where it belongs
        v.sort_by_key(|l| l.at_ms);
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
            for line in log_lines(std::io::BufReader::new(f)) {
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
    /// TB-23: brings lines the live reader missed.
    pub catch_up: Arc<CatchUp>,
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

/// TB-23: the lines of a log, whatever bytes apps wrote. `BufRead::lines` ends at the first line
/// that is not valid UTF-8; the reader then started again at that line, over and over, and every
/// later line was lost until the phone had dropped it.
fn log_lines(mut reader: impl BufRead) -> impl Iterator<Item = String> {
    std::iter::from_fn(move || {
        let mut line = Vec::new();
        match reader.read_until(b'\n', &mut line) {
            Ok(n) if n > 0 => {
                let text = String::from_utf8_lossy(&line);
                Some(text.trim_end_matches(['\r', '\n']).to_string())
            }
            _ => None,
        }
    })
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
    /// TB-57: per device, the session whose log was written last, and its file.
    last: HashMap<String, (String, PathBuf)>,
}

impl DeviceLogs {
    /// OPT-113: the lines of the device that is followed now (there is only one).
    #[must_use]
    pub fn live(&self) -> Option<Arc<Mutex<Buffer>>> {
        self.streams.values().next().map(|s| s.buffer.clone())
    }

    /// The file for `session` on this device: its own one goes on after a reconnect. Returns also
    /// whether it is a continued one.
    fn file_for(&mut self, dir: &Path, device_id: &str, session: &str) -> (PathBuf, bool) {
        if let Some((s, file)) = self.last.get(device_id) {
            if s == session && file.is_file() {
                return (file.clone(), true);
            }
        }
        let file = dir.join(format!("{}.log", crate::diag_api::now_ms()));
        self.last
            .insert(device_id.to_string(), (session.to_string(), file.clone()));
        (file, false)
    }

    /// Files being written now (never pruned).
    #[must_use]
    pub fn active(&self) -> Vec<PathBuf> {
        self.streams.values().map(|s| s.file.clone()).collect()
    }
}

/// Starts the stream of a device for `session`; the same session goes on in its file. `adb` is TUMR's adb, `cap_bytes` the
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
    session: &str,
    cap_bytes: u64,
) -> Result<(), String> {
    let dir = root(home).join(device_id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (file, continued) = {
        let mut g = logs.lock().unwrap_or_else(PoisonError::into_inner);
        // the reader before (it may still hold the file) ends first
        g.streams.remove(device_id);
        g.file_for(&dir, device_id, session)
    };
    // exists before the retention check below, so it counts as the newest run
    let mut made = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(|e| e.to_string())?;
    if continued {
        let _ = writeln!(made, "--------- the device is connected again");
    }
    drop(made);
    let mut child = spawn_logcat(adb, serial, None)?;
    let stdout = child.stdout.take().ok_or("adb logcat gave no output")?;
    let child = Arc::new(Mutex::new(Some(child)));
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let buffer = Arc::new(Mutex::new(Buffer::default()));
    let out = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&file)
        .map_err(|e| e.to_string())?;
    let intake = Arc::new(Mutex::new(Intake::new(
        home, &file, cap_bytes, out, &buffer,
    )));
    let catch_up = Arc::new(CatchUp {
        intake: intake.clone(),
        port: adb.1,
        serial: serial.to_string(),
        last: Mutex::default(),
    });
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
        g.streams.insert(
            device_id.to_string(),
            Stream {
                device_id: device_id.to_string(),
                file: file.clone(),
                buffer: buffer.clone(),
                note,
                child: child.clone(),
                stopped: stopped.clone(),
                catch_up: catch_up.clone(),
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
    let (adb_path, adb_port, serial) = (adb.0.to_path_buf(), adb.1, serial.to_string());
    if serial.starts_with("emulator-") {
        // TB-23: TUMR's own emulator keeps minutes of log instead of seconds. A phone's buffer is
        // a setting of the phone and stays as it is.
        let _ = tumr_device::adb::shell(adb_port, &serial, "logcat -G 4M");
    }
    {
        let catch_up = catch_up.clone();
        let stopped = stopped.clone();
        // OPT-127: TUMR's emulator keeps minutes of log (TB-23), so there it is no hurry
        let every = if serial.starts_with("emulator-") {
            CATCH_UP_EMULATOR
        } else {
            CATCH_UP
        };
        let _ = std::thread::Builder::new()
            .name("tumr-device-log-catch-up".into())
            .spawn(move || {
                while !stopped.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(every);
                    catch_up.run(false);
                }
            });
    }
    let _ = std::thread::Builder::new()
        .name("tumr-device-log".into())
        .spawn(move || {
            let mut stdout = Some(stdout);
            let mut last_time: Option<String> = None;
            let mut restarts: u32 = 0;
            // USB-507: the phone may drop a reader that falls behind (seen under a 10 000
            // lines/s flood); restart from the last line seen while the stream is wanted
            loop {
                let Some(reader) = stdout.take() else { break };
                let mut got_any = false;
                for line in log_lines(std::io::BufReader::new(reader)) {
                    got_any = true;
                    if let Some(t) = line.split_whitespace().next() {
                        if t.contains('.') && t.starts_with(|c: char| c.is_ascii_digit()) {
                            last_time = Some(t.to_string());
                        }
                    }
                    lock(&intake).live(&line);
                }
                lock(&intake).flush();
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
                    lock(&intake).restarted();
                }
            }
        });
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How often the catch-up reads the device's log buffer (busy phones keep about 10 s).
const CATCH_UP: Duration = Duration::from_secs(4);
const CATCH_UP_EMULATOR: Duration = Duration::from_secs(12);
/// The live reader gets this long to deliver a line before the catch-up adds it.
const LATE_MS: u64 = 1000;

/// TB-23: the newest `limit` matching lines of a run's file. A busy phone writes thousands of
/// lines in a second, so the lines in memory may cover less than a minute; the file has them all.
/// `after_ms`: the view was cleared at that time.
#[must_use]
pub fn read_file(file: &Path, f: &Filter, limit: usize, after_ms: u64) -> Vec<DevLine> {
    let Ok(file) = std::fs::File::open(file) else {
        return Vec::new();
    };
    let mut found: VecDeque<DevLine> = VecDeque::new();
    for line in log_lines(std::io::BufReader::new(file)) {
        let Some((at_ms, pid, level, tag, text)) = crate::diag_api::parse_epoch_line(&line) else {
            continue;
        };
        let l = DevLine {
            seq: u64::MAX, // not in memory; the cursor of the answer is the memory's
            at_ms,
            pid,
            level,
            tag: clip(&tag, MAX_TAG),
            text: clip(&text, MAX_LINE),
        };
        if at_ms > after_ms && f.matches(&l) {
            found.push_back(l);
            if found.len() > limit.saturating_mul(2).max(1000) {
                // caught-up lines stand a little later in the file than their time
                found.make_contiguous().sort_by_key(|l| l.at_ms);
                let skip = found.len() - limit.min(found.len());
                found.drain(..skip);
            }
        }
    }
    let mut v: Vec<DevLine> = found.into();
    v.sort_by_key(|l| l.at_ms);
    let skip = v.len().saturating_sub(limit);
    v.drain(..skip);
    v
}

/// TB-23: puts the lines of the live reader and of the catch-up into the buffer and the file,
/// each line once.
struct Intake {
    home: PathBuf,
    file: PathBuf,
    cap_bytes: u64,
    out: std::io::BufWriter<std::fs::File>,
    written: u64,
    since_prune: u64,
    buffer: Arc<Mutex<Buffer>>,
    /// Per line (its text with time and thread): when, how often the live reader brought it, and
    /// how often it was taken in.
    seen: HashMap<u64, (u64, u32, u32)>,
    newest_ms: u64,
    /// The catch-up has compared everything before this time.
    checked_ms: u64,
}

impl Intake {
    fn new(
        home: &Path,
        file: &Path,
        cap_bytes: u64,
        out: std::fs::File,
        buffer: &Arc<Mutex<Buffer>>,
    ) -> Self {
        Self {
            home: home.to_path_buf(),
            file: file.to_path_buf(),
            cap_bytes,
            out: std::io::BufWriter::new(out),
            written: 0,
            since_prune: 0,
            buffer: buffer.clone(),
            seen: HashMap::new(),
            newest_ms: 0,
            checked_ms: 0,
        }
    }

    fn key(line: &str) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        line.hash(&mut h);
        h.finish()
    }

    /// A line of the live reader; it may have come through the catch-up already.
    fn live(&mut self, line: &str) {
        let Some(parsed) = crate::diag_api::parse_epoch_line(line) else {
            self.keep(line, None); // `--------- beginning of main`
            return;
        };
        let ms = parsed.0;
        if self.checked_ms == 0 {
            self.checked_ms = ms;
        }
        self.newest_ms = self.newest_ms.max(ms);
        let e = self.seen.entry(Self::key(line)).or_insert((ms, 0, 0));
        e.1 += 1;
        if e.1 > e.2 {
            e.2 += 1;
            self.keep(line, Some(parsed));
        }
        if self.seen.len() > 50_000 {
            self.forget();
        }
    }

    /// The device's own log buffer: takes in what the live reader did not bring, for lines before
    /// `until`. Returns how many those were.
    fn dump(&mut self, lines: impl Iterator<Item = String>, until_newest: bool) -> usize {
        type Parsed = (u64, u32, char, String, String);
        let mut all: Vec<(String, Parsed)> = lines
            .filter_map(|l| crate::diag_api::parse_epoch_line(&l).map(|p| (l, p)))
            .collect();
        let Some(newest) = all.iter().map(|(_, p)| p.0).max() else {
            return 0;
        };
        let settled = newest.saturating_sub(LATE_MS);
        let until = if until_newest { newest + 1 } else { settled };
        let from = self.checked_ms;
        all.retain(|(_, p)| p.0 >= from && p.0 < until);
        let mut times: HashMap<u64, u32> = HashMap::new();
        let mut added = 0;
        for (line, parsed) in all {
            let key = Self::key(&line);
            let n = times.entry(key).or_insert(0);
            *n += 1;
            let e = self.seen.entry(key).or_insert((parsed.0, 0, 0));
            if *n > e.2 {
                e.2 += 1;
                added += 1;
                self.keep(&line, Some(parsed));
            }
        }
        // also after the device's clock went back
        self.checked_ms = settled.max(if newest < from { 0 } else { from });
        self.newest_ms = newest.max(if newest < from { 0 } else { self.newest_ms });
        self.forget();
        self.flush();
        added
    }

    /// Lines too old to come again.
    fn forget(&mut self) {
        let oldest = self.checked_ms.min(self.newest_ms).saturating_sub(30_000);
        self.seen.retain(|_, (ms, _, _)| *ms >= oldest);
    }

    /// The live reader starts again at the last line it had: the same lines come once more.
    fn restarted(&mut self) {
        for (_, live, _) in self.seen.values_mut() {
            *live = 0;
        }
        let at = crate::diag_api::now_ms();
        let _ = writeln!(self.out, "# {GAP_MARKER}");
        lock(&self.buffer).push(at, 0, 'W', "TUMR", GAP_MARKER);
    }

    fn keep(&mut self, line: &str, parsed: Option<(u64, u32, char, String, String)>) {
        // USB-506: file contents, places and nearby devices never reach the disk
        let masked = tumr_diagnostics::privacy_mask(line);
        // the run's own file never grows past the whole cap
        if self.written + (masked.len() as u64) < self.cap_bytes {
            let _ = writeln!(self.out, "{masked}");
            self.written += masked.len() as u64 + 1;
            self.since_prune += masked.len() as u64 + 1;
        }
        let parsed = if masked == line {
            parsed
        } else {
            crate::diag_api::parse_epoch_line(&masked)
        };
        if let Some((ms, pid, level, tag, text)) = parsed {
            lock(&self.buffer).push(ms, pid, level, &tag, &text);
        }
        // the cap over all devices, now and then while writing
        if self.since_prune > 4 * 1024 * 1024 {
            self.since_prune = 0;
            self.flush();
            let _ = prune(
                &root(&self.home),
                std::slice::from_ref(&self.file),
                KEEP_RUNS,
                MAX_AGE,
                self.cap_bytes,
                SystemTime::now(),
            );
        }
    }

    fn flush(&mut self) {
        let _ = self.out.flush();
    }
}

/// TB-23: Android skips lines for a live reader now and then (its log buffer is small and moves
/// on); a short read of the buffer brings them.
pub struct CatchUp {
    intake: Arc<Mutex<Intake>>,
    port: u16,
    serial: String,
    last: Mutex<Option<std::time::Instant>>,
}

impl std::fmt::Debug for CatchUp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatchUp").finish_non_exhaustive() // the serial stays out of logs
    }
}

impl CatchUp {
    /// A first request's lines: from memory, or from the run's file when memory no longer has
    /// enough of them. Also the next cursor.
    #[must_use]
    pub fn read(&self, f: &Filter, limit: usize) -> (Vec<DevLine>, u64) {
        let (buffer, file) = {
            let mut i = lock(&self.intake);
            i.flush();
            (i.buffer.clone(), i.file.clone())
        };
        let (lines, next, incomplete, cleared) = {
            let b = lock(&buffer);
            let (lines, next) = b.read(f, limit);
            (lines, next, b.dropped > 0, b.cleared_ms)
        };
        if f.since == 0 && incomplete && lines.len() < limit {
            return (read_file(&file, f, limit, cleared), next);
        }
        (lines, next)
    }

    /// `now`: somebody reads the log, so everything up to this moment counts.
    pub fn run(&self, now: bool) {
        // one at a time; a reader that asks again at once gets what is there
        let mut last = lock(&self.last);
        if now && last.is_some_and(|t| t.elapsed() < Duration::from_millis(600)) {
            return;
        }
        let from = lock(&self.intake).checked_ms;
        if from == 0 {
            return; // no line yet
        }
        let cmd = format!("logcat -d -v epoch -T {}.{:03}", from / 1000, from % 1000);
        let dump =
            tumr_device::adb::shell_bytes(self.port, &self.serial, &cmd, Duration::from_secs(15));
        if let Ok(bytes) = dump {
            let added = lock(&self.intake).dump(log_lines(bytes.as_slice()), now);
            if added > 0 {
                tracing::debug!(lines = added, "device log: caught up");
            }
        }
        *last = Some(std::time::Instant::now());
    }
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

    /// OPT-113: what makes TUMR look at the device before the 10 s are over.
    #[test]
    fn news_about_an_app() {
        let mut b = Buffer::default();
        let app = std::collections::HashSet::from([42]);
        assert_eq!(b.news(0, &app), (false, 0));
        b.push(1, 7, 'I', "SurfaceFlinger", "x");
        let (news, at) = b.news(0, &app);
        assert!(!news, "another process");
        b.push(2, 42, 'D', "MyTag", "hello");
        let (news, at) = b.news(at, &app);
        assert!(news, "the app's own line");
        assert!(!b.news(at, &app).0, "nothing since");
        for (tag, level) in [("ActivityManager", 'I'), ("anything", 'F'), ("DEBUG", 'E')] {
            b.push(3, 1, level, tag, "ANR in com.x");
            assert!(b.news(at, &app).0, "{tag}");
        }
        // more lines than the memory holds since the last question: something may be among them
        let (_, at) = b.news(at, &app);
        for i in 0..=BUFFER_LINES as u64 {
            b.push(4 + i, 7, 'I', "noise", "x");
        }
        assert!(b.news(at, &app).0);
    }

    /// TB-57: two unplugs removed the log of the fault that was being looked for.
    #[test]
    fn a_reconnect_goes_on_in_the_same_file() {
        let root = tmp("again");
        let dev = root.join("d-0123456789ab");
        let mut logs = DeviceLogs::default();
        let (first, again) = logs.file_for(&dev, "d-0123456789ab", "s-1");
        assert!(!again);
        // the file was deleted (`Delete retained logs`): a new one
        assert!(!logs.file_for(&dev, "d-0123456789ab", "s-1").1);
        std::fs::create_dir_all(&dev).unwrap();
        let first = logs
            .file_for(&dev, "d-0123456789ab", "s-1")
            .0
            .clone()
            .max(first);
        std::fs::write(&first, "line").unwrap();
        for _ in 0..3 {
            assert_eq!(
                logs.file_for(&dev, "d-0123456789ab", "s-1"),
                (first.clone(), true)
            );
        }
        assert!(!logs.file_for(&root.join("d-b"), "d-b", "s-1").1);
        assert!(!logs.file_for(&dev, "d-0123456789ab", "s-2").1);
        let _ = std::fs::remove_dir_all(root);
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

    /// TB-23: lines the live reader missed are taken in once, in either order of arrival.
    #[test]
    fn the_catch_up_brings_missed_lines_once() {
        let dir = tmp("catch-up");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("1.log");
        let buffer = Arc::new(Mutex::new(Buffer::default()));
        let out = std::fs::File::create(&file).unwrap();
        let mut i = Intake::new(&dir, &file, 1 << 20, out, &buffer);
        let line = |ms: u32, n: &str| format!("  100.{ms:03}  7  8 I App : {n}");
        let texts = || -> Vec<String> {
            let (v, _) = lock(&buffer).read(&Filter::default(), 100);
            v.into_iter().map(|l| l.text).collect()
        };
        i.live(&line(1, "one"));
        i.live(&line(4, "four"));
        i.live(&line(4, "four")); // twice in the same millisecond, on purpose
        let dump: Vec<String> = [
            (1, "one"),
            (2, "two"),
            (3, "three"),
            (4, "four"),
            (4, "four"),
        ]
        .map(|(ms, n)| line(ms, n))
        .into();
        // the newest second is left to the live reader, unless somebody asks
        assert_eq!(i.dump(dump.clone().into_iter(), false), 0);
        assert_eq!(i.dump(dump.clone().into_iter(), true), 2);
        assert_eq!(texts(), ["one", "two", "three", "four", "four"]);
        // the live reader brings one of them late, and the next dump has them all again
        i.live(&line(3, "three"));
        assert_eq!(i.dump(dump.clone().into_iter(), true), 0);
        // after a restart the live reader repeats its last lines
        i.restarted();
        i.live(&line(4, "four"));
        i.live(&line(4, "four"));
        i.live(&line(5, "five"));
        let all = texts();
        assert_eq!(all.iter().filter(|t| *t == "four").count(), 2);
        assert_eq!(all.iter().filter(|t| *t == "three").count(), 1);
        assert!(all.contains(&"five".to_string()));
        i.flush();
        let on_disk = std::fs::read_to_string(&file).unwrap();
        assert_eq!(on_disk.matches("App : two").count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TB-23: a chatty phone pushes an app's lines out of memory, not out of the answer.
    #[test]
    fn lines_pushed_out_of_memory_come_from_the_file() {
        let dir = tmp("from-file");
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("1.log");
        let out = std::fs::File::create(&file).unwrap();
        let buffer = Arc::new(Mutex::new(Buffer::default()));
        let c = CatchUp {
            intake: Arc::new(Mutex::new(Intake::new(&dir, &file, 1 << 30, out, &buffer))),
            port: 1,
            serial: String::new(),
            last: Mutex::default(),
        };
        let push = |sec: usize, tag: &str, text: &str| {
            lock(&c.intake).live(&format!("  {sec}.000  7  8 I {tag} : {text}"));
        };
        push(100, "App", "mine 1");
        push(101, "App", "mine 2");
        for n in 0..BUFFER_LINES {
            push(200 + n / 100, "Noise", &format!("n{n}"));
        }
        let mine = Filter {
            tag: Some("App".into()),
            ..Filter::default()
        };
        assert!(lock(&buffer).read(&mine, 100).0.is_empty(), "not in memory");
        let texts =
            |limit| -> Vec<String> { c.read(&mine, limit).0.into_iter().map(|l| l.text).collect() };
        assert_eq!(texts(100), ["mine 1", "mine 2"]);
        assert_eq!(texts(1), ["mine 2"], "the newest");
        // a follower asks only for what is new
        let (_, next) = c.read(&mine, 100);
        let later = Filter {
            since: next,
            ..mine.clone()
        };
        assert_eq!(c.read(&later, 100).0, Vec::<DevLine>::new());
        // cleared stays cleared
        lock(&buffer).clear();
        assert_eq!(texts(100), Vec::<String>::new());
        push(9000, "App", "mine 3");
        assert_eq!(texts(100), ["mine 3"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_with_broken_bytes_does_not_end_the_log() {
        let log: &[u8] =
            b"1.1 1 1 I A: one\r\n1.2 1 1 I A: bad \xff\xfe byte\n\n1.3 1 1 I A: three";
        let lines: Vec<String> = log_lines(log).collect();
        assert_eq!(lines.len(), 4, "{lines:?}");
        assert_eq!(lines[0], "1.1 1 1 I A: one");
        assert!(lines[1].starts_with("1.2 1 1 I A: bad ") && lines[1].ends_with(" byte"));
        assert_eq!(lines[3], "1.3 1 1 I A: three");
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
                catch_up: Arc::new(CatchUp {
                    intake: Arc::new(Mutex::new(Intake::new(
                        &home,
                        &home.join("x.log"),
                        1,
                        std::fs::File::create(home.join("x.log")).unwrap(),
                        &Arc::default(),
                    ))),
                    port: 1,
                    serial: String::new(),
                    last: Mutex::default(),
                }),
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
