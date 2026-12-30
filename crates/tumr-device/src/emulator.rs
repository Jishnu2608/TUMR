//! DEV-003 / DEV-009: headless emulator boot.
//!
//! * Start `emulator -avd <name> -no-window -gpu host -port <console> -grpc <port>
//!   -grpc-use-token` with the isolated environment through the Supervisor (DEV-004): ports
//!   from the port allocator, process tree in a kill-on-close Job Object (no orphaned `qemu`
//!   processes if the Core dies), restart policy `Never` (a crash is a device error).
//! * Wait until the device is online on the product's adb server and `sys.boot_completed=1`.
//! * Render health check ([`crate::health`]): a black launcher means a broken GPU session.
//! * Warm boot: after a healthy cold boot the product saves the snapshot `tumr_warm` and records
//!   the GPU mode and emulator version next to it. The next boot loads the snapshot only when
//!   both still match; otherwise (or when the health check fails after a warm boot) it boots
//!   cold and saves a fresh snapshot. POC-006 finding 1.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tumr_supervisor::{Lease, PortAllocator, PortRange, ProcessSpec, RestartPolicy, Supervisor};

use crate::adb;
use crate::console::Console;
use crate::health::{self, Health};

/// Name of the product's warm-boot snapshot inside each AVD.
pub const SNAPSHOT: &str = "tumr_warm";
/// TB-69: the same moment saved a second time. About one state in ten is bad (the emulator's own
/// fault, at random), and a bad one never starts: then this one does.
pub const SPARE: &str = "tumr_warm2";
/// Sidecar file in the AVD folder: how the snapshot was taken.
pub const RECORD_FILE: &str = "tumr-snapshot.json";
/// TB-28: the developer's apps that should be on the emulator at the next start.
pub const APPS_FILE: &str = "tumr-apps.json";
/// GPU modes the product boots with: hardware (DEC-006) and the software fallbacks.
pub const GPU_MODES: [&str; 2] = ["host", "swiftshader"];

/// HW-12: older mode names TUMR still accepts, and what they mean now. Measured with emulator
/// 37.2.13 (`-help-gpu` lists `auto host software lavapipe swiftshader swangle`; headless, every
/// software name selects `SwiftShader` for GLES, and `angle_indirect` no longer uses ANGLE /
/// Direct3D). Re-check with `emulator -help-gpu` and the `gles_mode_selected` log line when the
/// emulator is updated.
pub const GPU_MODE_ALIASES: [(&str, &str); 4] = [
    ("swiftshader_indirect", "swiftshader"),
    ("angle_indirect", "swiftshader"),
    ("software", "swiftshader"),
    ("swangle", "swiftshader"),
];

/// The mode TUMR passes for a name (a [`GPU_MODES`] entry or an alias), case-insensitive.
#[must_use]
pub fn canonical_gpu_mode(name: &str) -> Option<&'static str> {
    let n = name.trim().to_ascii_lowercase();
    GPU_MODES.iter().copied().find(|m| *m == n).or_else(|| {
        GPU_MODE_ALIASES
            .iter()
            .find(|(alias, _)| *alias == n)
            .map(|(_, m)| *m)
    })
}

/// HW-12: the GLES renderer the emulator actually selected (`gles_mode_selected:<x>` in its log,
/// the last one), for example `host` or `swiftshader`.
#[must_use]
pub fn renderer_in_log(log: &str) -> Option<String> {
    log.lines().rev().find_map(|l| {
        let rest = l.split("gles_mode_selected:").nth(1)?;
        let r: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        (!r.is_empty()).then_some(r)
    })
}

/// Start of the [`boot`] error when the screen stayed black after a cold boot (HW-01 falls back
/// to software graphics on it).
pub const RENDER_FAILED: &str = "render health check failed after a cold boot";

/// How the warm-boot snapshot was taken.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotRecord {
    pub name: String,
    pub gpu: String,
    pub emulator: String,
    pub saved_unix: u64,
    /// HW-07: graphics driver version when the snapshot was saved (`host` mode restores the
    /// GPU state the driver built; a newer driver gets a cold boot). Older records have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_driver: Option<String>,
    /// SNAP-002: the phone's memory; a state only fits the size it was saved with (`None`: from
    /// before this was recorded, 4096 MB).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ram_mb: Option<u32>,
    /// TB-69: [`SPARE`] holds the same moment. Only then may it be loaded: an older one would put
    /// the apps and their data back to that time.
    #[serde(default)]
    pub spare: bool,
    /// TB-114: what the emulator took of the PC's memory at the first save after its last full
    /// start, and at this save.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<(u64, u64)>,
}

/// TB-114: the emulator (37.2.13) never gives some of its graphics memory back, not even when all
/// of Android is stopped, and carries it on in its saved state: 6.2 GB became 7.8 in nine restarts.
/// Only a full start helps. It takes longer, so it comes when it is worth it, and sooner when the
/// PC is short of memory.
const GROWN: u64 = 1024;
const GROWN_SHORT: u64 = 512;
/// What should stay free on the PC beside the emulator.
const LEAVES: u64 = 3072;
/// What a fresh emulator takes beside Android's own memory, for states from before this was noted.
const BESIDE: u64 = 2048;

/// Why this state is not worth loading any more.
fn outgrown(r: &SnapshotRecord, free_mb: u64) -> Option<String> {
    let (first, now) = r.memory_mb?;
    let short = free_mb < now + LEAVES;
    let grown = now.saturating_sub(first);
    let limit = if short { GROWN_SHORT } else { GROWN };
    let gb = |mb: u64| format!("{}.{}", mb / 1024, mb % 1024 * 10 / 1024);
    (grown > limit).then(|| {
        format!(
            "the emulator had grown from {} to {} GB over its last starts, and a full start gives that back; apps and data stay",
            gb(first),
            gb(now)
        )
    })
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[must_use]
pub fn read_record(avd_dir: &Path) -> Option<SnapshotRecord> {
    let text = std::fs::read_to_string(avd_dir.join(RECORD_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn write_record(avd_dir: &Path, r: &SnapshotRecord) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(r).map_err(std::io::Error::other)?;
    std::fs::write(avd_dir.join(RECORD_FILE), text)
}

pub fn forget_record(avd_dir: &Path) {
    let _ = std::fs::remove_file(avd_dir.join(RECORD_FILE));
}

/// TB-116: a new Android plays media at 5 of 15, which is hardly heard on a PC.
const VOLUME: u8 = 12;
const VOLUME_FILE: &str = "tumr-volume.txt";

/// Whether the media volume was never changed: Android stores it only then.
fn never_set(setting: &str) -> bool {
    matches!(setting.trim(), "" | "null" | "5")
}

/// TB-116: makes a new emulator's sound audible, once. Afterwards the volume is the user's.
pub fn make_audible(port: u16, serial: &str, avd_dir: &Path) {
    let done = avd_dir.join(VOLUME_FILE);
    if done.exists() {
        return;
    }
    let ask = "settings get system volume_music_speaker";
    let Ok(now) = adb::shell(port, serial, ask) else {
        return; // the next start tries again
    };
    if never_set(&now) {
        // done only when a later start still finds it: until then a saved state may bring 5 back
        let set = format!("cmd audio set-volume 3 {VOLUME}");
        let _ = adb::shell(port, serial, &set);
        return;
    }
    let _ = std::fs::write(done, "the media volume was looked at once\n");
}

/// The memory in the emulator's `config.ini` (`hw.ramSize=4096`), in MB.
fn ram_of(avd_dir: &Path) -> Option<u32> {
    std::fs::read_to_string(avd_dir.join("config.ini"))
        .ok()?
        .lines()
        .find_map(|l| l.trim().strip_prefix("hw.ramSize="))?
        .trim()
        .parse()
        .ok()
}

/// `Ok` when the warm snapshot may be loaded; otherwise why the boot must be cold.
pub fn warm_usable(
    avd_dir: &Path,
    gpu: &str,
    emulator: &str,
    gpu_driver: Option<&str>,
) -> Result<SnapshotRecord, String> {
    let r = read_record(avd_dir).ok_or("no warm snapshot yet")?;
    if canonical_gpu_mode(&r.gpu) != canonical_gpu_mode(gpu) {
        return Err(format!(
            "the snapshot was taken with GPU mode '{}', this boot uses '{gpu}'",
            r.gpu
        ));
    }
    if r.emulator != emulator {
        return Err(format!(
            "the snapshot was taken with emulator {}, now {emulator}",
            r.emulator
        ));
    }
    // HW-07: only the graphics card's mode keeps driver state in the snapshot; a record without
    // a driver (older TUMR) is trusted rather than forcing every user into a cold boot
    if gpu == "host" {
        if let (Some(then), Some(now)) = (r.gpu_driver.as_deref(), gpu_driver) {
            if then != now {
                return Err(format!(
                    "the graphics driver changed since the snapshot ({then} → {now})"
                ));
            }
        }
    }
    let (then, now) = (r.ram_mb.unwrap_or(4096), ram_of(avd_dir).unwrap_or(4096));
    if then != now {
        return Err(format!(
            "the snapshot was taken with {then} MB of memory, now {now}"
        ));
    }
    if !avd_dir.join("snapshots").join(&r.name).is_dir() {
        return Err("the snapshot files are missing".into());
    }
    match outgrown(&r, crate::pc::free_memory() >> 20) {
        Some(why) => Err(why),
        None => Ok(r),
    }
}

/// `Pkg.Revision` of the emulator package (`<sdk>/emulator/source.properties`).
#[must_use]
pub fn emulator_version(emulator_dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(emulator_dir.join("source.properties")).ok()?;
    text.lines()
        .find_map(|l| l.strip_prefix("Pkg.Revision="))
        .map(|v| v.trim().to_string())
}

/// Console ports of emulators adb already knows (`emulator-5554` → 5554), so a user's own
/// emulator that just closed its port is not reused immediately.
#[must_use]
pub fn console_ports_in_use(serials: &[String]) -> Vec<u16> {
    serials
        .iter()
        .filter_map(|s| s.strip_prefix("emulator-")?.parse().ok())
        .collect()
}

/// `key=value` lines of an emulator discovery file (`pid_<n>.ini`).
#[must_use]
pub fn parse_discovery(text: &str) -> HashMap<String, String> {
    text.lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect()
}

/// The discovery file of the emulator on `console_port` (gRPC port and token).
#[must_use]
pub fn find_discovery(dirs: &[PathBuf], console_port: u16) -> Option<HashMap<String, String>> {
    let want = console_port.to_string();
    dirs.iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("pid_"))
        .filter_map(|e| std::fs::read_to_string(e.path()).ok())
        .map(|t| parse_discovery(&t))
        .find(|m| m.get("port.serial") == Some(&want))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BootMode {
    Cold,
    Warm,
}

/// What a boot did and how long it took.
#[derive(Debug, Clone, Serialize)]
pub struct BootReport {
    pub avd: String,
    pub serial: String,
    pub console_port: u16,
    pub grpc_port: Option<u16>,
    /// Token for the emulator's gRPC endpoint; never shown to clients.
    #[serde(skip)]
    pub grpc_token: Option<String>,
    pub gpu: String,
    pub mode: BootMode,
    /// Why the boot was cold (no snapshot, GPU / version mismatch, failed health check, ...).
    pub cold_reason: Option<String>,
    /// From process start until the health check passed.
    pub seconds: f64,
    /// From process start until `sys.boot_completed=1`.
    pub boot_completed_seconds: f64,
    pub health: Health,
    pub snapshot_saved: bool,
    /// TB-28: apps that were on this emulator and are not any more (it was ended without saving,
    /// or had to start cold).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub apps_gone: Vec<String>,
    /// Launches needed (2 when a warm boot had to be redone cold).
    pub attempts: u32,
    pub log: String,
}

#[derive(Debug, Clone)]
pub struct BootOptions {
    pub supervisor: Supervisor,
    pub ports: PortAllocator,
    pub emulator_exe: PathBuf,
    pub avd: String,
    pub avd_dir: PathBuf,
    /// Isolated child environment (incl. `ANDROID_ADB_SERVER_PORT` of the product's server).
    pub env: HashMap<String, String>,
    /// TB-38: variables taken out of the emulator's inherited environment.
    pub env_remove: Vec<String>,
    pub adb_port: u16,
    pub log_dir: PathBuf,
    pub discovery_dirs: Vec<PathBuf>,
    pub gpu: String,
    /// HW-07: the graphics driver version now (recorded with a snapshot, compared at warm boot).
    pub gpu_driver: Option<String>,
    pub force_cold: bool,
    /// Show the emulator's own window (debugging); the product preview is headless.
    pub window: bool,
    pub save_snapshot: bool,
    pub cold_timeout: Duration,
    pub warm_timeout: Duration,
}

impl BootOptions {
    /// Defaults: `-gpu host` (DEC-006), headless, snapshot saving on, 5 min cold / 90 s warm.
    #[must_use]
    pub fn new(emulator_exe: &Path, avd: &str, avd_dir: &Path, adb_port: u16) -> Self {
        Self {
            supervisor: Supervisor::new(),
            ports: PortAllocator::new(),
            emulator_exe: emulator_exe.to_path_buf(),
            avd: avd.to_string(),
            avd_dir: avd_dir.to_path_buf(),
            env: HashMap::new(),
            env_remove: Vec::new(),
            adb_port,
            log_dir: std::env::temp_dir(),
            discovery_dirs: Vec::new(),
            gpu: "host".into(),
            gpu_driver: None,
            force_cold: false,
            window: false,
            save_snapshot: true,
            cold_timeout: Duration::from_secs(300),
            warm_timeout: Duration::from_secs(90),
        }
    }

    /// Command-line arguments for one launch.
    ///
    /// TB-116: with sound, so that apps can be heard on this PC. Its microphone stays out: only
    /// `-allow-host-audio` would let it in.
    #[must_use]
    pub fn args(&self, console: u16, grpc: u16, state: Option<&str>) -> Vec<String> {
        let mut a: Vec<String> = [
            "-avd",
            &self.avd,
            "-gpu",
            &self.gpu,
            "-no-boot-anim",
            "-port",
            &console.to_string(),
            "-grpc",
            &grpc.to_string(),
            "-grpc-use-token",
            // the product saves its own snapshot explicitly, so quick-boot never overwrites it
            // with an unchecked state on exit
            "-no-snapshot-save",
        ]
        .iter()
        .map(ToString::to_string)
        .collect();
        if !self.window {
            a.push("-no-window".into());
        }
        // to compare with and without in the stress test
        if std::env::var_os("TUMR_NO_SOUND").is_some() {
            a.push("-no-audio".into());
        }
        if let Some(state) = state {
            a.extend(["-snapshot".into(), state.into()]);
        } else {
            a.push("-no-snapshot-load".into());
        }
        a
    }
}

/// Supervisor name of an AVD's emulator process.
#[must_use]
pub fn process_name(avd: &str) -> String {
    format!("emulator:{avd}")
}

/// A running emulator started by the product. Holds its port leases while it runs.
#[derive(Debug)]
pub struct Instance {
    supervisor: Supervisor,
    name: String,
    _leases: Vec<Lease>,
    /// TB-28: how to save the state at a stop; `None` for emulators that never start from one.
    keep: Option<Keep>,
    /// OPT-133: somebody used it: an app, a touch, a setting. Until then the state it was loaded
    /// from is still the right one, and a stop need not write it (2.6 to 3.6 GB) again.
    used: bool,
    pub report: BootReport,
}

/// What [`Instance::stop_keeping`] needs to save the emulator's state.
#[derive(Debug, Clone)]
struct Keep {
    avd_dir: PathBuf,
    adb_port: u16,
    gpu_driver: Option<String>,
    emulator: String,
}

impl Instance {
    #[must_use]
    pub fn pid(&self) -> Option<u32> {
        self.supervisor.status(&self.name).and_then(|s| s.pid)
    }

    #[must_use]
    pub fn is_running(&self) -> bool {
        self.supervisor.is_running(&self.name)
    }

    /// OPT-133: from now on a stop saves the state.
    pub fn mark_used(&mut self) {
        self.used = true;
    }

    /// OPT-133: whether the state on the disk is still the one this emulator was loaded from.
    fn unchanged(&self, avd_dir: &Path) -> bool {
        !self.used
            && self.report.mode == BootMode::Warm
            && self.report.apps_gone.is_empty()
            && read_record(avd_dir).is_some()
    }

    /// TB-28: saves the emulator's state, then stops it. A warm start puts the whole disk back to
    /// the saved state, so without this every app and its data since then would be gone. Nothing
    /// is saved when the screen does not draw, or when none of the developer's apps is (or was)
    /// on it.
    ///
    /// # Errors
    /// The state was not saved, and why; the emulator is stopped all the same.
    pub fn stop_keeping(mut self) -> Result<(), String> {
        let saved = self.save_state();
        self.stop();
        saved
    }

    fn save_state(&mut self) -> Result<(), String> {
        let Some(keep) = self.keep.clone() else {
            return Err("this emulator keeps no state".into());
        };
        if !self.is_running() || !self.report.health.ok {
            return Err("it had stopped or did not draw".into());
        }
        if self.unchanged(&keep.avd_dir) {
            return Err("nothing was done on it; the state before is kept".into());
        }
        let serial = self.report.serial.clone();
        // asked first: with a stuck disk every other question below waits for its time limit
        if !disk_settles(keep.adb_port, &serial, DISK) {
            forget_record(&keep.avd_dir);
            return Err("its disk did not answer; the next start is a full one".into());
        }
        // TB-124: seen 2026-12-29: each of the steps below waited for its own limit, 184 s in all
        let gone = || -> Result<(), String> {
            if echoes(keep.adb_port, &serial) {
                return Ok(());
            }
            Err(format!("{SILENT}; nothing is saved"))
        };
        let apps = own_apps(keep.adb_port, &serial)?;
        // OPT-101: the first stop after a cold start saves in any case: else there is no state
        if apps.is_empty()
            && read_apps(&keep.avd_dir).is_empty()
            && read_record(&keep.avd_dir).is_some()
        {
            return Err("no app was put on it".into());
        }
        // a quiet state: no app in front or in the background, everything written to the disk
        let _ = adb::shell(keep.adb_port, &serial, "input keyevent KEYCODE_HOME");
        // TB-84: `kill-all` leaves an app with a running service (TUMR Mate). A state saved with one
        // that had drawn often comes back with a broken picture: the next app is black.
        let mut open = apps.clone();
        // OPT-115: the emulator refuses to save while Chrome (a web project) draws with Vulkan
        open.push(CHROME.into());
        let chrome = crate::app::pid(keep.adb_port, &serial, CHROME).is_some();
        gone()?;
        let _ = adb::shell(keep.adb_port, &serial, &stop_apps(&open));
        if chrome {
            // it gives its graphics back a little later
            std::thread::sleep(CHROME_ENDS);
        }
        gone()?;
        let _ = adb::shell(keep.adb_port, &serial, "am kill-all");
        gone()?;
        let before = read_record(&keep.avd_dir);
        let grpc = self
            .report
            .grpc_port
            .map(|p| crate::grpc::Emulator::new(p, self.report.grpc_token.clone()));
        // TB-46: a frozen screen still shows its last picture; saved, it would come back frozen
        if !crate::focus::ensure(keep.adb_port, &serial)
            || !check_render(keep.adb_port, &serial, grpc.as_ref()).ok
        {
            return Err("its screen did not draw".into());
        }
        // TB-60: such a state is not saved, and the one it came from is not used again
        if starts_no_apps(keep.adb_port, &serial) {
            forget_record(&keep.avd_dir);
            return Err("it started no new apps; the next start is a fresh one".into());
        }
        if let Err(e) = save_snapshot(&keep, &mut self.report) {
            // OPT-115: an app that has just ended may still hold the graphics for a moment
            if !e.contains(SAVE_SKIPPED) {
                return Err(e);
            }
            std::thread::sleep(Duration::from_secs(2));
            save_snapshot(&keep, &mut self.report)?;
        }
        self.note_memory(&keep.avd_dir, before.as_ref());
        write_apps(&keep.avd_dir, &apps);
        save_spare(&keep, &self.report);
        Ok(())
    }

    /// TB-114: how much the emulator takes now, beside what it took after its last full start.
    fn note_memory(&self, avd_dir: &Path, before: Option<&SnapshotRecord>) {
        let bytes: u64 = self
            .supervisor
            .pids(&self.name)
            .into_iter()
            .filter_map(|pid| tumr_platform::process::committed_bytes(pid).ok())
            .sum();
        let now = bytes >> 20;
        let Some(r) = read_record(avd_dir).filter(|_| now > 0) else {
            return;
        };
        let first = if self.report.mode == BootMode::Warm {
            before.and_then(|b| b.memory_mb).map_or_else(
                || now.min(u64::from(r.ram_mb.unwrap_or(4096)) + BESIDE),
                |(first, _)| first,
            )
        } else {
            now
        };
        tracing::info!(first, now, "the emulator's memory in MB at this save");
        let r = SnapshotRecord {
            memory_mb: Some((first, now)),
            ..r
        };
        let _ = write_record(avd_dir, &r);
    }

    /// Ends an emulator that hangs, without asking it first.
    fn kill(self) {
        self.supervisor.remove(&self.name);
    }

    /// Asks the emulator to quit (console `kill`), then ends the process tree if it does not.
    pub fn stop(self) {
        if self.is_running() {
            if let Ok(mut c) = Console::connect(self.report.console_port, Duration::from_secs(3)) {
                let _ = c.command("kill");
            }
            let _ = self
                .supervisor
                .wait_exit(&self.name, Duration::from_secs(15));
        }
        // ends qemu and any other member of the job, then forgets the process
        self.supervisor.remove(&self.name);
        // SNAP-004: the emulator holds its 4 GB memory file open while it runs, so it can only go
        // now; Windows may need a moment to let go of it
        if let Some(keep) = &self.keep {
            for _ in 0..10 {
                let _ = prune_quickboot(&keep.avd_dir);
                if !keep.avd_dir.join("snapshots").join(QUICKBOOT).exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
    }
}

/// TB-69: whether the emulator's disk finishes its writes (0.4 to 1.1 s measured). A state saved
/// in the middle of a disk write waits for that write forever once it is loaded: `sync` never
/// ends, and whatever touches the same files hangs with it, at once or minutes later (lists of
/// processes, installs, app starts), while simple commands still get an answer.
fn disk_settles(adb_port: u16, serial: &str, limit: Duration) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        let left = limit.saturating_sub(start.elapsed());
        match adb::shell_bytes(
            adb_port,
            serial,
            "sync; echo done",
            left.max(Duration::from_secs(1)),
        ) {
            Ok(b) if String::from_utf8_lossy(&b).contains("done") => return true,
            // the connection may be new right after a start: ask again
            _ => std::thread::sleep(Duration::from_millis(300)),
        }
    }
    false
}

/// Part of the system image, so it is not among the installed apps.
const CHROME: &str = "com.android.chrome";
const CHROME_ENDS: Duration = Duration::from_secs(4);
/// The console's answer when an app that draws with Vulkan is still there.
const SAVE_SKIPPED: &str = "Snapshot save is skipped";

/// How long a healthy disk may take, on a slow PC too.
const DISK: Duration = Duration::from_secs(10);

/// TB-60: Android's app starter (`zygote64`) hangs in the kernel after some saved states were
/// loaded: every new app is ended after 10 s (`start timeout`), while the screen draws as usual.
/// `ps` lines (`STAT NAME`) with such processes (`D`; `T`: stopped, which starts no apps either).
fn stuck_starters(ps: &str) -> usize {
    ps.lines()
        .filter_map(|l| l.trim().split_once(char::is_whitespace))
        .filter(|(stat, name)| stat.starts_with(['D', 'T']) && name.trim().starts_with("zygote"))
        .count()
}

/// Copies of the app starter that have not become an app yet: Android is starting apps now.
fn starting_apps(ps: &str) -> bool {
    let named = |n: &str| ps.lines().filter(|l| l.trim().ends_with(n)).count();
    named(" zygote64") > 1 || named(" zygote") > 1
}

/// TB-60: a state saved while Android starts apps (right after a boot it starts dozens) can come
/// back with a starter that hangs. Waits until none was being started for two seconds, at most
/// 20 s.
fn wait_for_calm(adb_port: u16, serial: &str) {
    let start = Instant::now();
    let mut calm = 0;
    while calm < 4 && start.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(500));
        let busy = adb::shell(adb_port, serial, "ps -A -o STAT,NAME")
            .map_or(true, |ps| starting_apps(&ps));
        calm = if busy { 0 } else { calm + 1 };
    }
}

/// Whether the emulator starts no apps ([`stuck_starters`]); a process may be there for a moment
/// on a healthy one, so it has to stay for some seconds. TB-69: no answer is a bad sign too: with
/// such a process `ps` itself often hangs, while the shell answers and the screen draws.
pub(crate) fn starts_no_apps(adb_port: u16, serial: &str) -> bool {
    let mut silent = 0;
    for i in 0..6 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let ps = adb::shell_bytes(
            adb_port,
            serial,
            "ps -A -o STAT,NAME",
            Duration::from_secs(5),
        );
        match ps.map(|b| stuck_starters(&String::from_utf8_lossy(&b))) {
            Ok(0) => return false,
            Ok(_) => {}
            Err(_) => silent += 1,
        }
        if silent == 3 {
            return true;
        }
    }
    true
}

/// The apps somebody installed (not the system image's own).
fn own_apps(adb_port: u16, serial: &str) -> Result<Vec<String>, String> {
    adb::shell(adb_port, serial, "pm list packages -3")
        .map(|t| packages(&t))
        .map_err(|e| e.to_string())
}

/// Ends these apps with their services. `stop-app` (Android 12 and newer) keeps their alarms and
/// planned work, `force-stop` is for older ones.
fn stop_apps(apps: &[String]) -> String {
    format!(
        "for p in {}; do am stop-app $p >/dev/null 2>&1 || am force-stop $p; done",
        apps.join(" ")
    )
}

fn packages(listed: &str) -> Vec<String> {
    let mut v: Vec<String> = listed
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(str::to_string)
        .collect();
    v.sort();
    v
}

fn read_apps(avd_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(avd_dir.join(APPS_FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

fn write_apps(avd_dir: &Path, apps: &[String]) {
    if let Ok(t) = serde_json::to_string_pretty(apps) {
        let _ = std::fs::write(avd_dir.join(APPS_FILE), t);
    }
}

/// TB-28: an app was put on this emulator; when it is gone at the next start, TUMR says so.
pub fn note_app(avd_dir: &Path, package: &str) {
    let mut apps = read_apps(avd_dir);
    if avd_dir.is_dir() && !apps.iter().any(|a| a == package) {
        apps.push(package.to_string());
        write_apps(avd_dir, &apps);
    }
}

/// The noted apps that are not on the started emulator; the note then says what is there.
fn check_apps(avd_dir: &Path, adb_port: u16, serial: &str) -> Vec<String> {
    let noted = read_apps(avd_dir);
    if noted.is_empty() {
        return noted;
    }
    // without an answer nothing is claimed, and the note stays for the next start
    let Ok(all) = adb::shell(adb_port, serial, "pm list packages") else {
        return Vec::new();
    };
    let all = packages(&all);
    if all.is_empty() {
        return Vec::new();
    }
    let (here, gone): (Vec<String>, Vec<String>) = noted
        .into_iter()
        .partition(|a| all.binary_search(a).is_ok());
    if !gone.is_empty() {
        write_apps(avd_dir, &here);
    }
    gone
}

fn log_tail(path: &Path, lines: usize) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

fn known_serials(adb_port: u16) -> Vec<String> {
    adb::devices(adb_port)
        .map(|d| d.into_iter().map(|x| x.serial).collect())
        .unwrap_or_default()
}

/// One frame for the health check: gRPC RGBA (~0.1 s) when available, else a raw adb
/// `screencap` (~1 s for 10 MB).
fn grab(adb_port: u16, serial: &str, grpc: Option<&crate::grpc::Emulator>) -> Health {
    if let Some(g) = grpc {
        if let Ok((px, w, h)) = g.screenshot_rgba() {
            return health::assess_pixels(w, h, &px);
        }
    }
    match adb::shell_bytes(adb_port, serial, "screencap", Duration::from_secs(20)) {
        Ok(raw) => health::assess(&raw),
        Err(e) => Health {
            problem: Some(format!("screencap failed: {e}")),
            ..Health::default()
        },
    }
}

/// What [`check_render`] says about an Android that no longer answers at all.
const SILENT: &str = "Android no longer answers";

/// Whether Android's shell answers; a busy one gets two tries.
fn echoes(adb_port: u16, serial: &str) -> bool {
    (0..2).any(|_| {
        adb::shell_bytes(adb_port, serial, "echo here", Duration::from_secs(6))
            .is_ok_and(|o| o.trim_ascii() == b"here")
    })
}

/// Waits (up to 12 s) for a healthy launcher screen; returns the last assessment.
fn check_render(adb_port: u16, serial: &str, grpc: Option<&crate::grpc::Emulator>) -> Health {
    // PRV-013: the emulator's virtual UWB chip fails soon after boot, and the system image's own
    // UWB diagnostics then file a full bug report ("Screenshot taken with bug report" on the
    // screen). Apps almost never need UWB on an emulator; the setting persists in the AVD.
    let silent = || Health {
        problem: Some(SILENT.into()),
        ..Health::default()
    };
    if !echoes(adb_port, serial) {
        return silent();
    }
    let _ = adb::shell(adb_port, serial, "cmd uwb disable-uwb");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_WAKEUP");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_HOME");
    let start = Instant::now();
    let mut last = Health::default();
    while start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(400));
        // TB-115: a picture is waited for up to 50 s, which is pointless without an answer
        if !echoes(adb_port, serial) {
            return silent();
        }
        last = grab(adb_port, serial, grpc);
        if last.ok {
            break;
        }
    }
    last
}

fn secs(d: Duration) -> f64 {
    (d.as_secs_f64() * 10.0).round() / 10.0
}

/// TB-69: a good state answers within a second after it was loaded; a bad one never does, however
/// long one waits (the emulator 37.2.13 saves some states with processor clocks that do not agree
/// or with dead connections). Measured from the end of the loading, so a slow disk does not count.
const ANSWER_AFTER_LOAD: Duration = Duration::from_secs(7);
/// TB-115: the same once adb sees the device: it says that it has started, or the state is bad. Of
/// 250 good starts one took longer than half a minute in all.
const STARTED_AFTER_LOAD: Duration = Duration::from_secs(20);
/// TB-115: a loading that hangs uses no processor time; a slow disk makes the emulator wait, but
/// not for whole [`Idle::LOOK`]s without any work.
const LOAD_HANGS_AFTER: Duration = Duration::from_secs(15);

/// Whether the emulator has finished loading and runs: its console answers only then.
fn runs(console: u16) -> bool {
    Console::connect(console, Duration::from_secs(1))
        .and_then(|mut c| c.command("avd status"))
        .is_ok_and(|r| r.contains("running"))
}

/// Starts the emulator from the saved `state`, or cold.
#[allow(clippy::too_many_lines)] // the start in order: ports, process, waiting, first look
/// TB-99: a cold start with this text did nothing any more; a second one usually works.
const HUNG: &str = "the emulator hung during its start";
/// A cold start takes about 30 s, on a slow PC a few minutes, but it always works at something.
/// TB-115: 90 s before; a frozen start then took four minutes until Android was there.
const HANG_AFTER: Duration = Duration::from_secs(30);

/// Whether a process and its children do nothing for a while. A running Android always does
/// something: an idle one uses 3 % of a processor or more.
#[derive(Debug, Default)]
pub struct Idle {
    since: Option<(Instant, Duration)>,
}

impl Idle {
    const LOOK: Duration = Duration::from_secs(20);
    /// TB-115: the emulator's network helper always uses about 1 % of a processor, also beside a
    /// frozen emulator, which then looked busy.
    const HELPERS: &[&str] = &["netsim"];

    /// True when it used less than 0.5 % of a processor in the last 20 s; ask again and again.
    pub fn hangs(&mut self, pid: u32) -> bool {
        self.see(
            Instant::now(),
            tumr_platform::process::tree_cpu_time(pid, Self::HELPERS),
        )
    }

    fn see(&mut self, now: Instant, used: Duration) -> bool {
        let Some((at, before)) = self.since else {
            self.since = Some((now, used));
            return false;
        };
        if now.duration_since(at) < Self::LOOK {
            return false;
        }
        self.since = Some((now, used));
        used.saturating_sub(before) < now.duration_since(at) / 200
    }
}

/// The log of a failed start; the next start writes the usual one anew.
fn kept_log(log: &Path) -> PathBuf {
    log.with_extension("failed.log")
}

fn keep_log(log: &Path) {
    let _ = std::fs::copy(log, kept_log(log));
}

#[allow(clippy::too_many_lines)] // one start in order: process, waiting, address, picture
fn launch(opts: &BootOptions, state: Option<&str>) -> Result<Instance, String> {
    let warm = state.is_some();
    let owner = process_name(&opts.avd);
    let in_use = console_ports_in_use(&known_serials(opts.adb_port));
    let console_lease = opts.ports.lease(&owner, PortRange::EMULATOR, &in_use)?;
    let grpc_lease = opts.ports.lease(&owner, PortRange::GRPC, &[])?;
    let (console, grpc) = (console_lease.port, grpc_lease.port);
    let log = opts.log_dir.join(format!("emulator-{}.log", opts.avd));
    let mut spec =
        ProcessSpec::new(&owner, &opts.emulator_exe, &log).args(opts.args(console, grpc, state));
    spec.env.clone_from(&opts.env);
    spec.env_remove.clone_from(&opts.env_remove);
    // SNAP-005: the emulator packs the memory in a saved state (measured: a half to a third of
    // the size, starts as fast). Whoever set the variable for TUMR keeps their choice.
    if std::env::var_os(COMPRESS_STATE).is_none() {
        spec.env.insert(COMPRESS_STATE.into(), "1".into());
    }
    spec.restart = RestartPolicy::Never;
    let start = Instant::now();
    opts.supervisor
        .start(spec)
        .map_err(|e| format!("cannot start the emulator: {e}"))?;
    let serial = format!("emulator-{console}");
    let mut inst = Instance {
        supervisor: opts.supervisor.clone(),
        name: owner.clone(),
        _leases: vec![console_lease, grpc_lease],
        keep: None,
        used: false,
        report: BootReport {
            avd: opts.avd.clone(),
            serial: serial.clone(),
            console_port: console,
            grpc_port: Some(grpc),
            grpc_token: None,
            gpu: opts.gpu.clone(),
            mode: if warm { BootMode::Warm } else { BootMode::Cold },
            cold_reason: None,
            seconds: 0.0,
            boot_completed_seconds: 0.0,
            health: Health::default(),
            snapshot_saved: false,
            apps_gone: Vec::new(),
            attempts: 1,
            log: log.display().to_string(),
        },
    };
    let timeout = if warm {
        opts.warm_timeout
    } else {
        opts.cold_timeout
    };
    let mut idle = Idle::default();
    // TB-69: since when the emulator runs the loaded state while adb gets no answer
    let mut silent: Option<Instant> = None;
    // TB-115: since when adb sees the device that does not say it has started
    let mut seen: Option<Instant> = None;
    loop {
        if !inst.is_running() {
            let code = opts
                .supervisor
                .status(&owner)
                .and_then(|s| s.exit_code)
                .map_or_else(|| "no exit code".to_string(), |c| format!("exit code {c}"));
            opts.supervisor.remove(&owner);
            return Err(format!(
                "the emulator stopped during boot ({code}); last log lines:\n{}",
                log_tail(&log, 15)
            ));
        }
        // TB-99: a cold start that hangs uses no processor time; a slow PC uses all it has
        if !warm && start.elapsed() > HANG_AFTER && inst.pid().is_some_and(|p| idle.hangs(p)) {
            inst.kill();
            keep_log(&log);
            return Err(format!("{HUNG}; log: {}", kept_log(&log).display()));
        }
        if start.elapsed() > timeout {
            inst.stop();
            keep_log(&log);
            return Err(format!(
                "the emulator did not finish booting within {} s; log: {}",
                timeout.as_secs(),
                kept_log(&log).display()
            ));
        }
        let online = adb::devices(opts.adb_port)
            .is_ok_and(|d| d.iter().any(|x| x.serial == serial && x.is_ready()));
        if online
            && adb::shell_bytes(
                opts.adb_port,
                &serial,
                "getprop sys.boot_completed",
                Duration::from_secs(5),
            )
            .is_ok_and(|v| v.trim_ascii() == b"1")
        {
            break;
        }
        if warm {
            if online {
                seen.get_or_insert_with(Instant::now);
            } else if silent.is_none() && runs(console) {
                silent = Some(Instant::now());
            }
            let bad = seen.is_some_and(|t| t.elapsed() > STARTED_AFTER_LOAD)
                || (!online && silent.is_some_and(|t| t.elapsed() > ANSWER_AFTER_LOAD));
            let hangs = silent.is_none()
                && seen.is_none()
                && start.elapsed() > LOAD_HANGS_AFTER
                && inst.pid().is_some_and(|p| idle.hangs(p));
            if bad || hangs {
                inst.kill();
                keep_log(&log);
                return Err(if hangs {
                    "the emulator hung while it loaded its state".into()
                } else {
                    "Android did not answer after its state was loaded".into()
                });
            }
        }
        std::thread::sleep(Duration::from_millis(if online { 500 } else { 1000 }));
    }
    inst.report.boot_completed_seconds = secs(start.elapsed());
    if let Some(d) = find_discovery(&opts.discovery_dirs, console) {
        inst.report.grpc_port = d
            .get("grpc.port")
            .and_then(|p| p.parse().ok())
            .or(Some(grpc));
        inst.report.grpc_token = d.get("grpc.token").cloned();
    }
    let grpc = inst
        .report
        .grpc_port
        .map(|p| crate::grpc::Emulator::new(p, inst.report.grpc_token.clone()));
    inst.report.health = check_render(opts.adb_port, &serial, grpc.as_ref());
    inst.report.seconds = secs(start.elapsed());
    // TB-115: frozen just after its start: no use to ask it to quit, and a new start may work
    if inst.report.health.problem.as_deref() == Some(SILENT) {
        inst.kill();
        keep_log(&log);
        return Err(if warm {
            "Android stopped answering after its state was loaded".into()
        } else {
            format!("{HUNG}; log: {}", kept_log(&log).display())
        });
    }
    Ok(inst)
}

/// The emulator logs this when `-snapshot <name>` could not be restored; it then cold-boots.
#[must_use]
pub fn snapshot_load_failed(log: &str) -> bool {
    [SNAPSHOT, SPARE]
        .iter()
        .any(|state| log.contains(&format!("Failed to load snapshot '{state}'")))
}

/// The emulator's own quick-boot snapshot. The product never loads it (it boots from
/// [`SNAPSHOT`] or cold), yet the emulator writes it during a cold boot: a copy of the whole guest
/// memory, 4 GB per phone (SNAP-001).
pub const QUICKBOOT: &str = "default_boot";

/// SNAP-005: the emulator's own switch (37.2) for packing the memory in a saved state.
const COMPRESS_STATE: &str = "ANDROID_SNAPSHOT_COMPRESS";

/// Removes the unused quick-boot snapshot of an AVD; returns the bytes freed. Never touches
/// [`SNAPSHOT`]. Called before a launch and after the warm snapshot is saved.
#[must_use = "the bytes freed"]
pub fn prune_quickboot(avd_dir: &Path) -> u64 {
    let dir = avd_dir.join("snapshots").join(QUICKBOOT);
    let size = dir_size(&dir);
    if std::fs::remove_dir_all(&dir).is_ok() {
        size
    } else {
        0
    }
}

/// SNAP-004: a saved quick-start state nobody used for this long is not worth its gigabytes.
pub const STATE_UNUSED_DAYS: u64 = 14;

/// The quick-start state of one emulator on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedState {
    /// The emulator (`tumr_fold_api36`).
    pub avd: String,
    pub bytes: u64,
    /// OPT-126: the part of `bytes` that TUMR never loads ([`QUICKBOOT`]).
    pub leftover_bytes: u64,
    /// Whole days since the emulator was last started.
    pub unused_days: u64,
}

/// The quick-start states of the emulators in `avd_home`, largest first.
#[must_use]
pub fn saved_states(avd_home: &Path, now: SystemTime) -> Vec<SavedState> {
    let mut v: Vec<SavedState> = std::fs::read_dir(avd_home)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let avd = name.strip_suffix(".avd")?.to_string();
            let dir = e.path();
            let leftover_bytes = dir_size(&dir.join("snapshots").join(QUICKBOOT));
            let bytes = dir_size(&dir.join("snapshots").join(SNAPSHOT))
                + dir_size(&dir.join("snapshots").join(SPARE))
                + leftover_bytes;
            if !avd.starts_with("tumr_") || bytes == 0 {
                return None;
            }
            Some(SavedState {
                avd,
                bytes,
                leftover_bytes,
                unused_days: now
                    .duration_since(last_start(&dir)?)
                    .map_or(0, |d| d.as_secs())
                    / 86_400,
            })
        })
        .collect();
    v.sort_by_key(|s| std::cmp::Reverse(s.bytes));
    v
}

/// When the emulator was last started: it writes `hardware-qemu.ini` at every start, and the
/// record of the saved state is written at a stop.
fn last_start(avd_dir: &Path) -> Option<SystemTime> {
    ["hardware-qemu.ini", RECORD_FILE]
        .iter()
        .filter_map(|f| avd_dir.join(f).metadata().ok()?.modified().ok())
        .max()
}

/// SNAP-004: deletes the quick-start state of a stopped emulator; returns the bytes freed. The
/// emulator, its apps and their data stay (they are on its disk); its next start is a cold one.
#[must_use = "the bytes freed"]
pub fn drop_state(avd_dir: &Path) -> u64 {
    forget_record(avd_dir);
    let mut freed = 0;
    for state in [SNAPSHOT, SPARE] {
        let dir = avd_dir.join("snapshots").join(state);
        let size = dir_size(&dir);
        if std::fs::remove_dir_all(&dir).is_ok() {
            freed += size;
        }
    }
    freed + prune_quickboot(avd_dir)
}

fn dir_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .flatten()
            .map(|e| match e.metadata() {
                Ok(m) if m.is_dir() => dir_size(&e.path()),
                Ok(m) => m.len(),
                Err(_) => 0,
            })
            .sum()
    })
}

/// Saves the warm snapshot of a healthy emulator and records how it was taken.
fn save_snapshot(keep: &Keep, report: &mut BootReport) -> Result<(), String> {
    wait_for_calm(keep.adb_port, &report.serial);
    let mut c = Console::connect(report.console_port, Duration::from_secs(5))?;
    c.set_timeout(Duration::from_secs(180));
    // TB-69: directly before the save, so that no disk write is under way in it
    if !disk_settles(keep.adb_port, &report.serial, DISK) {
        return Err("its disk did not come to rest".into());
    }
    c.command(&format!("avd snapshot save {SNAPSHOT}"))?;
    let _ = prune_quickboot(&keep.avd_dir);
    write_record(
        &keep.avd_dir,
        &SnapshotRecord {
            name: SNAPSHOT.into(),
            gpu: report.gpu.clone(),
            emulator: keep.emulator.clone(),
            saved_unix: now_unix(),
            gpu_driver: keep.gpu_driver.clone(),
            ram_mb: ram_of(&keep.avd_dir),
            spare: false,
            memory_mb: None,
        },
    )
    .map_err(|e| e.to_string())?;
    report.snapshot_saved = true;
    Ok(())
}

/// TB-69: saves the same moment again as [`SPARE`]; without it the first state simply stands alone.
fn save_spare(keep: &Keep, report: &BootReport) {
    let saved = disk_settles(keep.adb_port, &report.serial, DISK)
        && Console::connect(report.console_port, Duration::from_secs(5))
            .and_then(|mut c| {
                c.set_timeout(Duration::from_secs(60));
                c.command(&format!("avd snapshot save {SPARE}"))
            })
            .is_ok();
    if let Some(r) = read_record(&keep.avd_dir).filter(|_| saved) {
        let _ = write_record(&keep.avd_dir, &SnapshotRecord { spare: true, ..r });
    }
}

/// TB-69: starts from the saved state, and from its spare when the first one is bad. The error of
/// the last one when none works.
fn launch_saved(opts: &BootOptions, spare: bool) -> Result<Instance, String> {
    let mut last = String::new();
    for state in [Some(SNAPSHOT), spare.then_some(SPARE)]
        .into_iter()
        .flatten()
    {
        let begun = Instant::now();
        let launched = launch(opts, Some(state));
        let up = secs(begun.elapsed());
        let note = |why: &str| {
            tracing::warn!(avd = %opts.avd, state, up, seconds = secs(begun.elapsed()), why, "the saved state is bad");
        };
        match launched {
            Ok(inst) if inst.report.health.ok && !works(opts.adb_port, &inst.report.serial) => {
                last = "the saved state did not work".into();
                note(&last);
                inst.kill();
            }
            // the spare is of the same moment: it would be as black
            Ok(inst) if inst.report.health.ok && !draws_apps(opts.adb_port, &inst.report) => {
                let why = "Android did not open an app after its state was loaded";
                note(why);
                inst.kill();
                return Err(why.into());
            }
            Ok(mut inst) => {
                // the first state is bad: the next stop writes a new one in any case
                inst.used = state == SPARE;
                return Ok(inst);
            }
            Err(e) => {
                note(&e);
                last = format!("loading the snapshot failed: {e}");
            }
        }
    }
    Err(last)
}

/// Whether a started emulator is of use: its disk finishes writes, and Android starts apps.
fn works(adb_port: u16, serial: &str) -> bool {
    disk_settles(adb_port, serial, DISK) && !starts_no_apps(adb_port, serial)
}

/// TB-84: some states come back with a broken picture: Android's home screen still draws, and with
/// the first app that opens everything is black until a cold boot. So one of Android's own pages is
/// opened and looked at (about a second); what cannot be looked at counts as drawn.
fn draws_apps(adb_port: u16, report: &BootReport) -> bool {
    let shell = |c: &str| adb::shell(adb_port, &report.serial, c);
    // TB-96: "no answer" and "timeout" are what a state that hangs says, and a busy Android too
    let opened = shell("am start -W -n com.android.settings/.Settings");
    if opened
        .as_ref()
        .map_or(true, |o| o.contains("Status: timeout"))
    {
        return app_came(adb_port, &report.serial) && answers(adb_port, &report.serial);
    }
    let grpc = report
        .grpc_port
        .map(|p| crate::grpc::Emulator::new(p, report.grpc_token.clone()));
    // the home screen slides away first, and that one draws
    std::thread::sleep(Duration::from_millis(800));
    let mut drawn = false;
    // an app may need a moment to appear; the broken picture stays black, or of one colour
    for _ in 0..20 {
        let seen = grab(adb_port, &report.serial, grpc.as_ref());
        drawn = seen.width == 0 || seen.ok;
        if drawn {
            break;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    let _ = shell("am force-stop com.android.settings; input keyevent KEYCODE_HOME");
    drawn && crate::anr::system_anr(adb_port, &report.serial).is_none()
}

/// TB-115: a state may come back in which Android answers every question, but starts no program: the
/// page asked for never gets a process. A busy Android starts it, only late.
fn app_came(adb_port: u16, serial: &str) -> bool {
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(15) {
        let pid = adb::shell_bytes(
            adb_port,
            serial,
            "pidof com.android.settings",
            Duration::from_secs(4),
        );
        if pid.is_ok_and(|p| is_user(&String::from_utf8_lossy(&p))) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    false
}

/// TB-96: whether Android itself answers: none of its own parts is reported as hanging, and one
/// cheap question comes back within 20 s. A state saved from an Android that hung stays like that
/// for minutes; a cold start takes half a minute.
fn answers(adb_port: u16, serial: &str) -> bool {
    let user = adb::shell_bytes(
        adb_port,
        serial,
        "am get-current-user",
        Duration::from_secs(20),
    );
    user.is_ok_and(|o| is_user(&String::from_utf8_lossy(&o)))
        && crate::anr::system_anr(adb_port, serial).is_none()
}

fn is_user(out: &str) -> bool {
    out.trim().parse::<u32>().is_ok()
}

/// Boots the AVD: warm when the recorded snapshot matches, cold otherwise; always health-checked.
pub fn boot(opts: &BootOptions) -> Result<Instance, String> {
    let mut inst = boot_checked(opts)?;
    inst.report.apps_gone = check_apps(&opts.avd_dir, opts.adb_port, &inst.report.serial);
    Ok(inst)
}

fn boot_checked(opts: &BootOptions) -> Result<Instance, String> {
    let emu_dir = opts
        .emulator_exe
        .parent()
        .ok_or("emulator path has no folder")?;
    let version = emulator_version(emu_dir).unwrap_or_else(|| "unknown".into());
    let keep = Keep {
        avd_dir: opts.avd_dir.clone(),
        adb_port: opts.adb_port,
        gpu_driver: opts.gpu_driver.clone(),
        emulator: version.clone(),
    };
    // SNAP-001: an earlier boot (or an older version of the product) may have left one
    let _ = prune_quickboot(&opts.avd_dir);
    let warm = if opts.force_cold {
        Err("cold boot requested".to_string())
    } else {
        warm_usable(
            &opts.avd_dir,
            &opts.gpu,
            &version,
            opts.gpu_driver.as_deref(),
        )
    };
    let mut cold_reason = warm.as_ref().err().cloned();
    let mut attempts = 1;
    if let Ok(record) = &warm {
        match launch_saved(opts, record.spare) {
            Ok(mut inst) if inst.report.health.ok => {
                inst.report.attempts = attempts;
                inst.keep = opts.save_snapshot.then(|| keep.clone());
                let log = std::fs::read_to_string(&inst.report.log).unwrap_or_default();
                if !snapshot_load_failed(&log) {
                    return Ok(inst);
                }
                // The emulator rejected the snapshot itself (it stores the GPU configuration)
                // and booted cold: report it as such and replace the snapshot.
                inst.report.mode = BootMode::Cold;
                inst.report.cold_reason =
                    Some("the emulator could not load the snapshot and booted cold".into());
                forget_record(&opts.avd_dir);
                return Ok(inst);
            }
            Ok(inst) => {
                cold_reason = Some(format!(
                    "the screen was black after loading the snapshot ({}); booted cold instead",
                    inst.report.health.problem.clone().unwrap_or_default()
                ));
                inst.stop();
            }
            Err(e) => cold_reason = Some(format!("{e}; booted cold instead")),
        }
        forget_record(&opts.avd_dir);
        attempts += 1;
    }
    let mut inst = match launch(opts, None) {
        Err(e) if e.starts_with(HUNG) => {
            attempts += 1;
            cold_reason = Some(format!("{e}; started again"));
            launch(opts, None)?
        }
        other => other?,
    };
    inst.report.cold_reason = cold_reason;
    inst.report.attempts = attempts;
    if !inst.report.health.ok {
        let problem = inst.report.health.problem.clone().unwrap_or_default();
        inst.stop();
        return Err(format!("{RENDER_FAILED}: {problem}"));
    }
    if opts.save_snapshot {
        // OPT-101: the first stop saves the state; here the user would wait about 10 s for it
        inst.keep = Some(keep.clone());
    }
    Ok(inst)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TB-116: a volume that somebody chose stays.
    #[test]
    fn only_an_untouched_volume_is_raised() {
        for untouched in ["null\n", "5\n", ""] {
            assert!(never_set(untouched), "{untouched:?}");
        }
        for chosen in ["0\n", "3\n", "12\n", "15\n"] {
            assert!(!never_set(chosen), "{chosen:?}");
        }
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-emu-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn every_installed_app_is_stopped_before_a_save() {
        let c = stop_apps(&["com.tumr.mate".into(), "com.x.app".into()]);
        assert!(
            c.starts_with("for p in com.tumr.mate com.x.app; do am stop-app $p"),
            "{c}"
        );
    }

    /// SNAP-004: what counts as unused, and that only the saved state goes.
    #[test]
    fn unused_quick_start_states() {
        let home = std::env::temp_dir().join(format!("tumr-states-{}", std::process::id()));
        for avd in ["tumr_fold_api36", "tumr_flip_api36", "Pixel_7"] {
            let dir = home.join(format!("{avd}.avd"));
            std::fs::create_dir_all(dir.join("snapshots").join(SNAPSHOT)).unwrap();
            std::fs::write(
                dir.join("snapshots").join(SNAPSHOT).join("ram.bin"),
                [0; 100],
            )
            .unwrap();
            std::fs::write(dir.join("userdata-qemu.img.qcow2"), "apps").unwrap();
            std::fs::write(dir.join("hardware-qemu.ini"), "x").unwrap();
            std::fs::write(dir.join(RECORD_FILE), "{}").unwrap();
        }
        let fold = home.join("tumr_fold_api36.avd");
        std::fs::create_dir_all(fold.join("snapshots").join(QUICKBOOT)).unwrap();
        std::fs::write(
            fold.join("snapshots").join(QUICKBOOT).join("ram.img"),
            [0; 50],
        )
        .unwrap();
        let later = SystemTime::now() + Duration::from_secs(15 * 86_400);
        let states = saved_states(&home, later);
        // the user's own emulator (Android Studio) is never listed
        assert_eq!(states.len(), 2);
        assert!(states[0].avd == "tumr_fold_api36" && states[0].bytes == 150);
        assert!(states.iter().all(|s| s.unused_days >= STATE_UNUSED_DAYS));
        assert_eq!(saved_states(&home, SystemTime::now())[0].unused_days, 0);
        std::fs::create_dir_all(fold.join("snapshots").join(SPARE)).unwrap();
        std::fs::write(fold.join("snapshots").join(SPARE).join("ram.bin"), [0; 25]).unwrap();
        assert_eq!(drop_state(&fold), 175);
        assert!(fold.join("userdata-qemu.img.qcow2").is_file(), "apps stay");
        assert!(read_record(&fold).is_none() && !fold.join("snapshots").join(SNAPSHOT).exists());
        assert_eq!(saved_states(&home, later).len(), 1);
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn warm_snapshot_only_when_gpu_and_version_match() {
        let d = tmp("warm");
        assert!(warm_usable(&d, "host", "37.2.13", None)
            .unwrap_err()
            .contains("no warm snapshot"));
        let r = SnapshotRecord {
            name: SNAPSHOT.into(),
            gpu: "host".into(),
            emulator: "37.2.13".into(),
            saved_unix: 1,
            gpu_driver: None,
            ram_mb: None,
            spare: false,
            memory_mb: None,
        };
        write_record(&d, &r).unwrap();
        assert!(warm_usable(&d, "host", "37.2.13", None)
            .unwrap_err()
            .contains("missing"));
        std::fs::create_dir_all(d.join("snapshots").join(SNAPSHOT)).unwrap();
        assert_eq!(warm_usable(&d, "host", "37.2.13", None).unwrap(), r);
        assert!(warm_usable(&d, "swiftshader", "37.2.13", None)
            .unwrap_err()
            .contains("GPU mode 'host'"));
        assert!(warm_usable(&d, "host", "38.0.1", None)
            .unwrap_err()
            .contains("emulator 37.2.13"));
        // HW-07: an older record without a driver is trusted
        assert!(warm_usable(&d, "host", "37.2.13", Some("32.0.101.8860")).is_ok());
        let with = SnapshotRecord {
            gpu_driver: Some("32.0.101.8860".into()),
            ..r.clone()
        };
        write_record(&d, &with).unwrap();
        assert!(warm_usable(&d, "host", "37.2.13", Some("32.0.101.8860")).is_ok());
        assert!(warm_usable(&d, "host", "37.2.13", Some("32.0.101.9000"))
            .unwrap_err()
            .contains("graphics driver changed"));
        // software graphics keeps no driver state
        let soft = SnapshotRecord {
            gpu: "swiftshader".into(),
            ..with
        };
        write_record(&d, &soft).unwrap();
        assert!(warm_usable(&d, "swiftshader", "37.2.13", Some("32.0.101.9000")).is_ok());
        forget_record(&d);
        assert!(read_record(&d).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_emulator_that_has_grown_gets_a_full_start() {
        let record = |memory_mb| SnapshotRecord {
            name: SNAPSHOT.into(),
            gpu: "host".into(),
            emulator: "37.2.13".into(),
            saved_unix: 1,
            gpu_driver: None,
            ram_mb: None,
            spare: false,
            memory_mb,
        };
        let plenty = 20_000;
        assert_eq!(outgrown(&record(None), 0), None, "an older record");
        assert_eq!(outgrown(&record(Some((6100, 7100))), plenty), None);
        let why = outgrown(&record(Some((6144, 7936))), plenty).unwrap();
        assert!(why.contains("from 6.0 to 7.7 GB"), "{why}");
        // 8 GB free: not enough for it and the rest of the PC
        assert!(outgrown(&record(Some((6100, 7000))), 8000).is_some());
        assert_eq!(outgrown(&record(Some((6100, 6600))), 8000), None);
        // smaller than at first is no reason
        assert_eq!(outgrown(&record(Some((6100, 5900))), 0), None);
    }

    /// TB-99, TB-98: no processor time for 20 s is a hang; a little is not.
    #[test]
    fn an_emulator_that_does_nothing_hangs() {
        let at = |s: u64| Instant::now() + Duration::from_secs(s);
        let cpu = Duration::from_millis;
        let mut i = Idle::default();
        assert!(!i.see(at(0), cpu(5_000)), "the first look only begins");
        assert!(!i.see(at(10), cpu(5_000)), "too early");
        assert!(i.see(at(21), cpu(5_010)));
        assert!(
            !i.see(at(42), cpu(5_700)),
            "3 % of a processor: idle, not hanging"
        );
        assert!(!Idle::default().hangs(std::process::id()));
        assert!("netsimd.exe".starts_with(Idle::HELPERS[0]));
    }

    /// TB-96
    #[test]
    fn android_that_answers_names_its_user() {
        assert!(is_user("0\n"));
        assert!(
            !is_user("\n"),
            "TB-115: `pidof` of a program that never started"
        );
        assert!(!is_user(""));
        assert!(!is_user(
            "cmd: Failure calling service activity: Broken pipe (32)"
        ));
    }

    #[test]
    fn gpu_mode_names() {
        assert_eq!(canonical_gpu_mode("host"), Some("host"));
        assert_eq!(canonical_gpu_mode("SwiftShader"), Some("swiftshader"));
        assert_eq!(
            canonical_gpu_mode("swiftshader_indirect"),
            Some("swiftshader")
        );
        assert_eq!(canonical_gpu_mode("angle_indirect"), Some("swiftshader"));
        assert_eq!(
            canonical_gpu_mode("auto"),
            None,
            "headless auto is software: never used"
        );
        assert_eq!(canonical_gpu_mode("vulkan"), None);
        let log = "INFO | Graphics backend: gfxstream\nINFO | emuglConfig_init: vulkan_mode_selected:lavapipe gles_mode_selected:swiftshader\n";
        assert_eq!(renderer_in_log(log).as_deref(), Some("swiftshader"));
        assert_eq!(renderer_in_log("nothing here"), None);
    }

    /// TB-60: `ps` of the emulator of 2026-12-23 that started no apps, and of a healthy one.
    #[test]
    fn an_emulator_that_starts_no_apps() {
        let sick = "STAT NAME\nS    zygote64\nS    zygote\nD    zygote64\nD<   zygote64\nS    com.android.systemui\nD    kworker/0:1\n";
        assert_eq!(stuck_starters(sick), 2);
        let well = "STAT NAME\nS    zygote64\nS    zygote\nR    com.x.app\nD    kworker/0:1\n";
        assert_eq!(stuck_starters(well), 0);
        assert_eq!(stuck_starters(""), 0);
        assert!(starting_apps(sick) && !starting_apps(well));
    }

    #[test]
    fn the_note_of_the_developers_apps() {
        // TB-28
        let d = tmp("apps");
        assert_eq!(read_apps(&d), Vec::<String>::new());
        note_app(&d, "com.x.b");
        note_app(&d, "com.x.a");
        note_app(&d, "com.x.b");
        assert_eq!(read_apps(&d), ["com.x.b", "com.x.a"]);
        note_app(&d.join("no-such-avd"), "com.x.c");
        assert!(!d.join("no-such-avd").exists());
        assert_eq!(
            packages("package:com.z\r\npackage:com.a\nError: x\n"),
            ["com.a", "com.z"]
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn detects_a_rejected_snapshot_in_the_log() {
        let failed = "INFO | Loading snapshot 'tumr_warm'...\nWARNING | Error -1 from the snapshot callback\nWARNING | Failed to load snapshot 'tumr_warm'\n";
        assert!(snapshot_load_failed(failed));
        assert!(!snapshot_load_failed(
            "INFO | Loading snapshot 'tumr_warm'...\nINFO | Boot completed\n"
        ));
    }

    #[test]
    fn arguments_for_cold_and_warm_boots() {
        let o = BootOptions::new(
            Path::new("emulator.exe"),
            "tumr_standard_api36",
            Path::new("x"),
            5137,
        );
        let cold = o.args(5556, 8554, None).join(" ");
        assert!(cold.contains("-avd tumr_standard_api36 -gpu host"));
        assert!(cold.contains("-port 5556 -grpc 8554 -grpc-use-token"));
        assert!(cold.contains("-no-window") && cold.ends_with("-no-snapshot-load"));
        assert!(cold.contains("-no-snapshot-save"));
        let warm = o.args(5554, 8554, Some(SNAPSHOT)).join(" ");
        assert!(warm.ends_with("-snapshot tumr_warm"));
    }

    #[test]
    fn version_and_discovery_files() {
        let d = tmp("disc");
        std::fs::write(
            d.join("source.properties"),
            "Pkg.UserSrc=false\nPkg.Revision=37.2.13\n",
        )
        .unwrap();
        assert_eq!(emulator_version(&d).as_deref(), Some("37.2.13"));
        std::fs::write(
            d.join("pid_100.ini"),
            "port.serial=5554\nport.adb=5555\ngrpc.port=8554\ngrpc.token=abc\n",
        )
        .unwrap();
        std::fs::write(
            d.join("pid_200.ini"),
            "port.serial=5556\ngrpc.port=8555\ngrpc.token=def\n",
        )
        .unwrap();
        let m = find_discovery(std::slice::from_ref(&d), 5556).unwrap();
        assert_eq!(m["grpc.token"], "def");
        assert!(find_discovery(std::slice::from_ref(&d), 5600).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn console_ports_known_to_adb() {
        let s = [
            "emulator-5554".to_string(),
            "R58M123".into(),
            "emulator-5560".into(),
        ];
        assert_eq!(console_ports_in_use(&s), [5554, 5560]);
    }

    #[test]
    fn only_the_unused_quick_boot_snapshot_is_removed() {
        let d = tmp("quickboot");
        let quick = d.join("snapshots").join(QUICKBOOT);
        let warm = d.join("snapshots").join(SNAPSHOT);
        std::fs::create_dir_all(quick.join("textures")).unwrap();
        std::fs::create_dir_all(&warm).unwrap();
        std::fs::write(quick.join("ram.bin"), vec![0u8; 3000]).unwrap();
        std::fs::write(quick.join("textures").join("t.bin"), vec![0u8; 500]).unwrap();
        std::fs::write(warm.join("ram.bin"), vec![0u8; 100]).unwrap();
        assert_eq!(prune_quickboot(&d), 3500);
        assert!(!quick.exists());
        assert!(warm.join("ram.bin").exists(), "the warm snapshot stays");
        assert_eq!(prune_quickboot(&d), 0, "nothing left to remove");
        let _ = std::fs::remove_dir_all(&d);
    }
}
