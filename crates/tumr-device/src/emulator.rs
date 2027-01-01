//! DEV-003 / DEV-009: headless emulator boot.
//!
//! * Start `emulator -avd <name> -no-window -gpu host -port <console> -grpc <port>
//!   -grpc-use-token` with the isolated environment through the Supervisor (DEV-004): ports
//!   from the port allocator, process tree in a kill-on-close Job Object (no orphaned `qemu`
//!   processes if the Core dies), restart policy `Never` (a crash is a device error).
//! * Wait until the device is online on the product's adb server and `sys.boot_completed=1`.
//! * Render health check ([`crate::health`]): a black launcher means a broken GPU session.
//! * Warm boot: when an emulator ends, it writes its state ([`STATE`]) beside a record of the GPU mode
//!   and the emulator version, and the state is tried out. The next boot loads it only when both still
//!   match and it was good; otherwise (or when the check after the boot fails) it boots cold.
//!   POC-006 finding 1, TB-161.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tumr_supervisor::{Lease, PortAllocator, PortRange, ProcessSpec, RestartPolicy, Supervisor};

use crate::adb;
use crate::console::Console;
use crate::health::{self, Health};

/// The state TUMR starts from: the emulator's own quick-boot one. TB-161: Android's memory is a file that
/// the emulator works in (`ram.img`), so a stop writes 0.1 to 0.4 GB instead of 1.6 to 2.4, and a start
/// reads only what is needed. While the emulator runs, the file is no state: [`SnapshotRecord::in_use`].
pub const STATE: &str = "default_boot";
/// What TUMR up to 0.1.40 saved instead (packed, twice). Never loaded any more; `tumr clean` frees them.
pub const OLD_STATES: [&str; 2] = ["tumr_warm", "tumr_warm2"];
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

/// TB-141: no picture came at all. That is a busy PC, not the graphics card.
pub const NO_PICTURE: &str = "Android started, but no picture of its screen came. The PC is probably too busy at the moment: start it again when the build or scan beside it is done";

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
    /// TB-145: Android was calm when it was saved. States from before that are left behind once: more
    /// of them are damaged, and each state passes its damage on to the next.
    #[serde(default)]
    pub calm: bool,
    /// TB-161: an emulator was started from it and has not written it again: it runs, or it was cut off.
    /// Its memory file has changed since, so it is never loaded like that.
    #[serde(default)]
    pub in_use: bool,
    /// TB-161: it was tried out after it was saved ([`try_out`]). States from before that field always
    /// were.
    #[serde(default = "yes")]
    pub proven: bool,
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
    if !r.calm {
        return Err(
            "the snapshot was saved by an older TUMR; from now on they are saved in a safer way"
                .into(),
        );
    }
    if r.name != STATE {
        return Err(
            "the snapshot was saved by an older TUMR; from now on they take less memory".into(),
        );
    }
    if r.in_use {
        return Err("the emulator was cut off the last time; apps and data stay".into());
    }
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

    /// Command-line arguments for one launch. The emulator writes its state when it ends, except after a
    /// trial and where none is kept.
    ///
    /// TB-116: with sound, so that apps can be heard on this PC. Its microphone stays out: only
    /// `-allow-host-audio` would let it in.
    #[must_use]
    pub fn args(&self, console: u16, grpc: u16, from: From) -> Vec<String> {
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
        if from == From::Trial || !self.save_snapshot {
            a.push("-no-snapshot-save".into());
        }
        if from == From::Nothing {
            a.push("-no-snapshot-load".into());
        }
        a
    }
}

/// What an emulator starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// A full start.
    Nothing,
    /// [`STATE`]; it writes it again when it ends.
    Saved,
    /// [`STATE`], only to see whether it is good: nothing of this start is kept, and the state stays as
    /// it is, also when the trial is cut off.
    Trial,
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
    /// Android started in full in it, so its memory has not grown yet (TB-114).
    fresh: bool,
    pub report: BootReport,
}

/// What [`Instance::stop_keeping`] needs to save the emulator's state.
#[derive(Debug, Clone)]
struct Keep {
    avd_dir: PathBuf,
    adb_port: u16,
    gpu_driver: Option<String>,
    emulator: String,
    /// How it was started, for the trial of its state.
    boot: BootOptions,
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

    /// TB-28: saves the emulator's state and stops it. A start from a state puts the whole disk back to
    /// that moment, so a state is used only when it is the newest. None is written when the screen does
    /// not draw.
    ///
    /// # Errors
    /// The state was not saved, and why; the emulator is stopped all the same.
    pub fn stop_keeping(mut self) -> Result<(), String> {
        match self.make_ready(CALM_WHEN_AWAITED, &|| true) {
            Ok(()) => self.end_saved(&|| true),
            Err(e) => {
                self.stop_broken();
                Err(e)
            }
        }
    }

    /// TB-160: the part of [`Self::stop_keeping`] that takes long, for a stop that nobody waits for:
    /// afterwards Android rests, and the emulator can sleep, end ([`Self::end_saved`]) or go on. `go_on`
    /// is asked meanwhile; false ends it with [`NOT_ASKED_ANY_MORE`].
    ///
    /// # Errors
    /// Its state is not worth saving, and why.
    pub fn ready_in_peace(&mut self, go_on: &dyn Fn() -> bool) -> Result<(), String> {
        self.make_ready(CALM_AT_LAST, go_on)
    }

    /// TB-160: somebody wants it again before it ended. `ready`: it shows the home screen, like one that
    /// was just started from its state. `seconds`: how long that took.
    pub fn given_back(&mut self, ready: bool, seconds: f64) {
        if ready {
            self.report.mode = BootMode::Warm;
            self.report.cold_reason = None;
        }
        self.report.seconds = seconds;
        self.report.boot_completed_seconds = seconds;
        self.report.attempts = 1;
    }

    /// TB-161: everything stands still, nothing is lost: no processor time, only its memory stays.
    ///
    /// # Errors
    /// Its console did not do it.
    pub fn sleep(&self) -> Result<(), String> {
        let mut c = Console::connect(self.report.console_port, Duration::from_secs(5))?;
        c.command("avd stop").map(|_| ())
    }

    /// Ends [`Self::sleep`], and sets Android's clock: it stood still too, and with a wrong one secure
    /// connections fail. Whether it answers again.
    #[must_use = "whether it is of use"]
    pub fn wake(&self) -> bool {
        let woken = Console::connect(self.report.console_port, Duration::from_secs(5))
            .and_then(|mut c| c.command("avd start"));
        let (Ok(_), Some(keep)) = (woken, &self.keep) else {
            return false;
        };
        let serial = &self.report.serial;
        if !echoes_within(keep.adb_port, serial, Duration::from_secs(2)) {
            let _ = adb::reconnect(keep.adb_port, serial);
            if !echoes_within(keep.adb_port, serial, Duration::from_secs(4)) {
                return false;
            }
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let set = format!("cmd alarm set-time {now}");
        if let Err(e) = adb::shell(keep.adb_port, serial, &set) {
            tracing::warn!(error = %e, "setting the clock of a woken emulator");
        }
        true
    }

    fn make_ready(&mut self, calm: Duration, go_on: &dyn Fn() -> bool) -> Result<(), String> {
        let Some(keep) = self.keep.clone() else {
            return Err("this emulator keeps no state".into());
        };
        if !self.is_running() || !self.report.health.ok {
            return Err("it had stopped or did not draw".into());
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
        if !go_on() {
            return Err(NOT_ASKED_ANY_MORE.into());
        }
        let apps = own_apps(keep.adb_port, &serial)?;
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
        let grpc = self
            .report
            .grpc_port
            .map(|p| crate::grpc::Emulator::new(p, self.report.grpc_token.clone()));
        // TB-46: a frozen screen still shows its last picture; saved, it would come back frozen
        let slack = crate::pc::slack(self.pid());
        let drawn = crate::focus::ensure(keep.adb_port, &serial)
            && check_render(keep.adb_port, &serial, grpc.as_ref(), slack, false).ok
            && !health::session_broken(Path::new(&self.report.log));
        if !drawn {
            // TB-139: the state it was loaded from may be the reason: kept, every start is black
            forget_record(&keep.avd_dir);
            return Err("its screen did not draw; the next start is a full one".into());
        }
        // TB-60: such a state is not saved, and the one it came from is not used again
        if starts_no_apps_within(keep.adb_port, &serial, slack) {
            forget_record(&keep.avd_dir);
            return Err("it started no new apps; the next start is a fresh one".into());
        }
        rest(&keep, &serial, calm, go_on)?;
        write_apps(&keep.avd_dir, &apps);
        Ok(())
    }

    /// Ends an emulator that is ready ([`Self::ready_in_peace`]), also one that sleeps: it writes its state
    /// while it ends. Then the state is tried out, unless `go_on` says that somebody waits: the next start
    /// looks more closely then.
    ///
    /// # Errors
    /// There is no good state; the next start is a full one, and the apps stay.
    pub fn end_saved(self, go_on: &dyn Fn() -> bool) -> Result<(), String> {
        let Some(keep) = self.keep.clone() else {
            self.stop();
            return Err("this emulator keeps no state".into());
        };
        let before = read_record(&keep.avd_dir);
        let memory = self.memory(before.as_ref(), ram_of(&keep.avd_dir).unwrap_or(4096));
        let gpu = self.report.gpu.clone();
        let (begun, asked) = (SystemTime::now(), Instant::now());
        let ended = self.is_running()
            && Console::connect(self.report.console_port, Duration::from_secs(5)).is_ok_and(
                |mut c| {
                    // it may close the connection before it answers
                    let _ = c.command("kill");
                    true
                },
            )
            && self.supervisor.wait_exit(&self.name, WRITES);
        let written = ended && written_since(&keep.avd_dir, begun);
        self.end();
        tracing::info!(avd = %self.report.avd, written, seconds = secs(asked.elapsed()), "the emulator ended and wrote its state");
        if !written {
            forget_record(&keep.avd_dir);
            return Err(
                "the emulator did not write its state; the next start is a full one, and the apps stay"
                    .into(),
            );
        }
        let record = SnapshotRecord {
            name: STATE.into(),
            gpu,
            emulator: keep.emulator.clone(),
            saved_unix: now_unix(),
            gpu_driver: keep.gpu_driver.clone(),
            ram_mb: ram_of(&keep.avd_dir),
            calm: true,
            in_use: false,
            proven: false,
            memory_mb: memory,
        };
        write_record(&keep.avd_dir, &record).map_err(|e| e.to_string())?;
        drop(self); // its ports
        try_out(&keep.boot, record, go_on)
    }

    /// TB-114: what the emulator took after its last full start, and now, in MB. Android's own memory is
    /// a file of the emulator and not among what Windows counts for it, so that comes on top.
    fn memory(&self, before: Option<&SnapshotRecord>, ram: u32) -> Option<(u64, u64)> {
        let bytes: u64 = self
            .supervisor
            .pids(&self.name)
            .into_iter()
            .filter_map(|pid| tumr_platform::process::committed_bytes(pid).ok())
            .sum();
        if bytes == 0 {
            return before.and_then(|b| b.memory_mb);
        }
        let now = (bytes >> 20) + u64::from(ram);
        let first = before
            .filter(|_| !self.fresh)
            .and_then(|b| b.memory_mb)
            .map_or(now, |(first, _)| first);
        tracing::info!(first, now, "the emulator's memory in MB at this save");
        Some((first, now))
    }

    /// Stops an emulator that no longer draws. TB-139: the state it came from is not used again.
    pub fn stop_broken(self) {
        if let Some(keep) = &self.keep {
            forget_record(&keep.avd_dir);
            // what the apps wrote last stays; one that hangs does not answer in this time
            if self.is_running() {
                let _ = disk_settles(keep.adb_port, &self.report.serial, Duration::from_secs(5));
            }
        }
        self.stop();
    }

    /// Ends an emulator that hangs, without asking it first.
    fn kill(self) {
        self.end();
    }

    /// Ends the process tree and waits until it is gone. TB-142: the emulator refuses a second start
    /// of the same phone while the first one still lets go of its files, which takes long on a busy PC.
    fn end(&self) {
        const GONE: Duration = Duration::from_secs(30);
        let pids = self.supervisor.pids(&self.name);
        // ends qemu and any other member of the job, then forgets the process
        self.supervisor.remove(&self.name);
        let begun = Instant::now();
        let left = |p: &&u32| tumr_platform::process::is_running(**p).unwrap_or(false);
        while pids.iter().any(|p| left(&p)) {
            if begun.elapsed() > GONE {
                tracing::warn!(name = %self.name, "the emulator's process is still there");
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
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
        self.end();
        // SNAP-004: it held its 4 GB memory file open while it ran, so it can only go now; Windows may
        // need a moment to let go of it
        let Some(keep) = &self.keep else { return };
        for _ in 0..10 {
            if read_record(&keep.avd_dir).is_some_and(|r| !r.in_use)
                || !keep.avd_dir.join("snapshots").join(STATE).exists()
            {
                break;
            }
            let _ = prune_state(&keep.avd_dir);
            std::thread::sleep(Duration::from_millis(300));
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
/// How long the emulator may take to end and write its state: mostly 3 s, now and then 21.
const WRITES: Duration = Duration::from_secs(60);
/// How long a stop waits for Android to have nothing left to do. It has a lot in its first one or two
/// minutes only. TB-160: nobody waits for this one, so it may take as long as Android needs.
const CALM_AT_LAST: Duration = Duration::from_secs(90);
/// The same when somebody does wait, as at the end of TUMR: 40 s were often for nothing.
const CALM_WHEN_AWAITED: Duration = Duration::from_secs(20);
fn yes() -> bool {
    true
}

/// Why [`Instance::ready_in_peace`] came to nothing when its caller ended it.
pub const NOT_ASKED_ANY_MORE: &str = "the emulator is wanted again, or has to end now";
const BUSY_ANDROID: &str = "Android was still busy after its start";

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
fn wait_for_calm(adb_port: u16, serial: &str, go_on: &dyn Fn() -> bool) {
    let start = Instant::now();
    let mut calm = 0;
    while calm < 4 && go_on() && start.elapsed() < Duration::from_secs(20) {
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
    starts_no_apps_within(adb_port, serial, 1.0)
}

/// `slack`: by how much its limits grow on a busy PC ([`crate::pc::slack`]).
fn starts_no_apps_within(adb_port: u16, serial: &str, slack: f64) -> bool {
    let mut silent = 0;
    for i in 0..6 {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(1500));
        }
        let ps = adb::shell_bytes(
            adb_port,
            serial,
            "ps -A -o STAT,NAME",
            Duration::from_secs(5).mul_f64(slack),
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
    echoes_within(adb_port, serial, Duration::from_secs(6))
}

/// TB-140: a connection that is refused comes back at once, so it is the time that counts, not the
/// number of tries: a good state was given up within a second.
fn echoes_within(adb_port: u16, serial: &str, limit: Duration) -> bool {
    let begun = Instant::now();
    loop {
        let said = adb::shell_bytes(adb_port, serial, "echo here", limit);
        if said.is_ok_and(|o| o.trim_ascii() == b"here") {
            return true;
        }
        if begun.elapsed() > limit * 2 {
            return false;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// Waits (up to 12 s, on a busy PC by `slack` longer) for a healthy launcher screen; returns the
/// last assessment. TB-141: a picture that does not come says nothing about the graphics card, so
/// it is waited for five times as long.
fn check_render(
    adb_port: u16,
    serial: &str,
    grpc: Option<&crate::grpc::Emulator>,
    slack: f64,
    warm: bool,
) -> Health {
    let answer = Duration::from_secs(6).mul_f64(slack);
    // TB-161: a saved state was saved awake, at the home screen: mostly its picture is there at once
    if warm {
        for _ in 0..6 {
            let seen = grab(adb_port, serial, grpc);
            if seen.ok {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    // PRV-013: the emulator's virtual UWB chip fails soon after boot, and the system image's own
    // UWB diagnostics then file a full bug report ("Screenshot taken with bug report" on the
    // screen). Apps almost never need UWB on an emulator; the setting persists in the AVD.
    let silent = || Health {
        problem: Some(SILENT.into()),
        ..Health::default()
    };
    if !echoes_within(adb_port, serial, answer) {
        return silent();
    }
    let _ = adb::shell(adb_port, serial, "cmd uwb disable-uwb");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_WAKEUP");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_HOME");
    let start = Instant::now();
    let mut last = Health::default();
    let limit = Duration::from_secs(12).mul_f64(slack);
    while start.elapsed() < limit || (last.width == 0 && start.elapsed() < limit * 5) {
        std::thread::sleep(Duration::from_millis(400));
        // TB-115: a picture is waited for up to 50 s, which is pointless without an answer
        if !echoes_within(adb_port, serial, answer) {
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
fn launch(opts: &BootOptions, from: From) -> Result<Instance, String> {
    let warm = from != From::Nothing;
    let owner = process_name(&opts.avd);
    let in_use = console_ports_in_use(&known_serials(opts.adb_port));
    let console_lease = opts.ports.lease(&owner, PortRange::EMULATOR, &in_use)?;
    let grpc_lease = opts.ports.lease(&owner, PortRange::GRPC, &[])?;
    let (console, grpc) = (console_lease.port, grpc_lease.port);
    // the log of what the user did stays
    let what = if from == From::Trial { ".trial" } else { "" };
    let log = opts
        .log_dir
        .join(format!("emulator-{}{what}.log", opts.avd));
    let mut spec =
        ProcessSpec::new(&owner, &opts.emulator_exe, &log).args(opts.args(console, grpc, from));
    spec.env.clone_from(&opts.env);
    spec.env_remove.clone_from(&opts.env_remove);
    // packing (SNAP-005) and a memory file exclude each other
    spec.env.remove(COMPRESS_STATE);
    spec.env_remove.push(COMPRESS_STATE.into());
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
        fresh: !warm,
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
    // TB-140: a late answer on a busy PC is no broken state, so the limits count fair time
    let mut clock = crate::pc::Fair::default();
    // TB-69: since when the emulator runs the loaded state while adb gets no answer
    let mut silent: Option<Duration> = None;
    // TB-115: since when adb sees the device that does not say it has started
    let mut seen: Option<Duration> = None;
    loop {
        let now = clock.tick(inst.pid());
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
        if now > timeout || start.elapsed() > timeout * 3 {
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
                seen.get_or_insert(now);
            } else if silent.is_none() && runs(console) {
                silent = Some(now);
            }
            let since = |t: Duration| now.saturating_sub(t);
            let bad = seen.is_some_and(|t| since(t) > STARTED_AFTER_LOAD)
                || (!online && silent.is_some_and(|t| since(t) > ANSWER_AFTER_LOAD));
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
        // a saved state is there within seconds: asked more often
        let pause = match (warm, online) {
            (true, true) => 200,
            (true, false) => 400,
            (false, true) => 500,
            (false, false) => 1000,
        };
        std::thread::sleep(Duration::from_millis(pause));
    }
    inst.report.boot_completed_seconds = secs(start.elapsed());
    // the emulator writes its log late, so Android's own word counts
    if warm && started_anew(opts.adb_port, &serial, start.elapsed()) {
        inst.fresh = true;
        inst.report.mode = BootMode::Cold;
    }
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
    let slack = crate::pc::slack(inst.pid());
    inst.report.health = check_render(opts.adb_port, &serial, grpc.as_ref(), slack, warm);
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

/// The emulator logs this when its state could not be restored; it then starts in full.
#[must_use]
pub fn snapshot_load_failed(log: &str) -> bool {
    log.contains(&format!("Failed to load snapshot '{STATE}'"))
}

/// Whether Android has run no longer than its emulator: then no state was loaded.
fn started_anew(adb_port: u16, serial: &str, since: Duration) -> bool {
    adb::shell(adb_port, serial, "cat /proc/uptime")
        .ok()
        .and_then(|t| uptime(&t))
        .is_some_and(|up| up < since.as_secs_f64())
}

fn uptime(proc_uptime: &str) -> Option<f64> {
    proc_uptime.split_whitespace().next()?.parse().ok()
}

/// Whether the emulator finished writing [`STATE`] after `begun`. While the memory file is newer than
/// the state beside it, the emulator marks it (`ram.img.dirty`).
fn written_since(avd_dir: &Path, begun: SystemTime) -> bool {
    let dir = avd_dir.join("snapshots").join(STATE);
    let at = dir
        .join("snapshot.pb")
        .metadata()
        .and_then(|m| m.modified());
    !dir.join("ram.img.dirty").exists() && at.is_ok_and(|t| t + Duration::from_secs(2) >= begun)
}

/// SNAP-005: the emulator's own switch (37.2) for packing the memory in a saved state.
const COMPRESS_STATE: &str = "ANDROID_SNAPSHOT_COMPRESS";

/// Removes [`STATE`] of an AVD; returns the bytes freed. Only for one that is of no use: before a full
/// start, and after an end that wrote none.
#[must_use = "the bytes freed"]
pub fn prune_state(avd_dir: &Path) -> u64 {
    remove_states(avd_dir, &[STATE])
}

/// OPT-126: removes what older versions saved ([`OLD_STATES`]); returns the bytes freed. Only when
/// somebody asks for it.
#[must_use = "the bytes freed"]
pub fn prune_old(avd_dir: &Path) -> u64 {
    remove_states(avd_dir, &OLD_STATES)
}

fn remove_states(avd_dir: &Path, states: &[&str]) -> u64 {
    let gone = |state: &&str| {
        let dir = avd_dir.join("snapshots").join(state);
        let size = dir_size(&dir);
        std::fs::remove_dir_all(&dir).map_or(0, |()| size)
    };
    states.iter().map(gone).sum()
}

/// SNAP-004: a saved quick-start state nobody used for this long is not worth its gigabytes.
pub const STATE_UNUSED_DAYS: u64 = 14;

/// The quick-start state of one emulator on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SavedState {
    /// The emulator (`tumr_fold_api36`).
    pub avd: String,
    pub bytes: u64,
    /// OPT-126: the part of `bytes` that TUMR never loads ([`OLD_STATES`]).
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
            let size = |state: &str| dir_size(&dir.join("snapshots").join(state));
            let leftover_bytes = OLD_STATES.iter().map(|s| size(s)).sum();
            let bytes = size(STATE) + leftover_bytes;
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
    prune_state(avd_dir) + prune_old(avd_dir)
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

/// Waits until Android has nothing left to do and its disk has finished writing: that is the moment to
/// save.
///
/// TB-145: only from a calm Android. Measured with new states each time (2026-12-31, emulator 37.2.13):
/// soon after a start 6 of 16 never came back to life, later 2 of 16; standing still during the save
/// changed nothing. A busy one is not saved at all: the next start is a full one, apps and data stay.
fn rest(keep: &Keep, serial: &str, calm: Duration, go_on: &dyn Fn() -> bool) -> Result<(), String> {
    wait_for_calm(keep.adb_port, serial, go_on);
    let rests = go_on() && crate::load::rests(keep.adb_port, serial, calm, go_on);
    if !go_on() {
        return Err(NOT_ASKED_ANY_MORE.into());
    }
    if !rests {
        forget_record(&keep.avd_dir);
        return Err(format!(
            "{BUSY_ANDROID}; the next start is a full one, and the apps stay"
        ));
    }
    // TB-69: directly before the save, so that no disk write is under way in it
    if !disk_settles(keep.adb_port, serial, DISK) {
        return Err("its disk did not come to rest".into());
    }
    Ok(())
}

/// TB-145, TB-161: tries out the state that was just written, in an emulator of its own that changes
/// nothing of it: Android has to answer, start three programs and draw them. Some states are dead, at
/// random and for good (the emulator's own fault). 20 states on 2027-01-01: one was dead and was found,
/// none was missed, none was wrongly given up. So a dead one is hardly ever met at a start.
fn try_out(
    boot: &BootOptions,
    record: SnapshotRecord,
    go_on: &dyn Fn() -> bool,
) -> Result<(), String> {
    // it stays noted as not tried out then, and the next start looks more closely
    let later = || !go_on() || boot.supervisor.is_closed();
    if later() {
        return Ok(());
    }
    let begun = Instant::now();
    let why = match launch(boot, From::Trial) {
        Ok(inst) => {
            let found = if later() {
                None
            } else if inst.report.mode == BootMode::Cold {
                Some(Checked::Bad("the emulator did not load it"))
            } else if !inst.report.health.ok {
                Some(Checked::Bad("the screen was black"))
            } else {
                let slack = crate::pc::slack(inst.pid());
                Some(checked(boot.adb_port, &inst.report, slack, 3))
            };
            inst.end();
            match found {
                None => return Ok(()),
                Some(Checked::Good) => None,
                Some(Checked::Bad(why)) => Some(why.to_string()),
                Some(Checked::Hangs) => Some("Android hung".into()),
            }
        }
        Err(_) if later() => return Ok(()),
        Err(e) => Some(e),
    };
    tracing::info!(avd = %boot.avd, good = why.is_none(), why, seconds = secs(begun.elapsed()), "the saved state was tried out");
    if why.is_none() {
        let r = SnapshotRecord {
            proven: true,
            ..record
        };
        return write_record(&boot.avd_dir, &r).map_err(|e| e.to_string());
    }
    forget_record(&boot.avd_dir);
    let _ = prune_state(&boot.avd_dir);
    Err("the saved state did not come back to life; the next start is a full one, and the apps stay".into())
}

/// Starts from the state that was tried out at the stop ([`try_out`]). When it is bad after all, a full
/// start comes next.
fn launch_saved(opts: &BootOptions, record: &SnapshotRecord) -> Result<Instance, String> {
    // from here on the emulator works in it
    let used = SnapshotRecord {
        in_use: true,
        ..record.clone()
    };
    write_record(&opts.avd_dir, &used).map_err(|e| format!("its record cannot be written: {e}"))?;
    let begun = Instant::now();
    let launched = launch(opts, From::Saved);
    let up = secs(begun.elapsed());
    let bad = |why: String| {
        tracing::warn!(avd = %opts.avd, up, seconds = secs(begun.elapsed()), why, "the saved state is bad");
        Err(why)
    };
    let inst = match launched {
        Ok(inst) => inst,
        Err(e) => return bad(format!("loading the snapshot failed: {e}")),
    };
    if !inst.report.health.ok || inst.report.mode == BootMode::Cold {
        return Ok(inst); // black, or started in full by itself: the caller looks at it
    }
    let slack = crate::pc::slack(inst.pid());
    // the PC was switched off before the state was tried out: looked at more closely
    let programs = u32::from(!record.proven);
    let why = match checked(opts.adb_port, &inst.report, slack, programs) {
        Checked::Good => return Ok(inst),
        Checked::Bad(why) => why,
        Checked::Hangs => "Android hung after its state was loaded",
    };
    inst.kill();
    bad(why.into())
}

/// What a look at an emulator with a loaded state found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Checked {
    Good,
    Bad(&'static str),
    /// No result in time: some question got no answer.
    Hangs,
}

/// TB-155: all checks of a loaded state together get this long, on a busy PC half as long again. A
/// good one needs 6 to 9 s, also beside 6 of 8 busy processors. Each check has a limit of its own, but
/// a state that hung at the wrong moment went through one after the other: 72 s.
const CHECKS: Duration = Duration::from_secs(20);
/// For each program more than one; it takes about 4 s.
const ONE_MORE: Duration = Duration::from_secs(5);

/// Looks whether Android works after its state was loaded and draws `programs` new ones. 0: only the
/// short look of a start ([`draws_one`]).
fn checked(adb_port: u16, report: &BootReport, slack: f64, programs: u32) -> Checked {
    let report = report.clone();
    let limit = CHECKS + ONE_MORE * programs.saturating_sub(1);
    in_time(limit.mul_f64(slack.min(1.5)), move || {
        // it answers at once or not at all
        let answers = Duration::from_secs(5).mul_f64(slack.min(2.0));
        if !echoes_within(adb_port, &report.serial, answers)
            || !works(adb_port, &report.serial, slack)
        {
            Checked::Bad("the saved state did not work")
        } else if programs == 0 && draws_one(adb_port, &report, slack)
            || programs > 0 && draws_apps(adb_port, &report, slack, programs)
        {
            Checked::Good
        } else {
            Checked::Bad("Android did not open an app after its state was loaded")
        }
    })
    .unwrap_or(Checked::Hangs)
}

/// The result of `work`, or `None` after `limit`. What still waits then ends by its own limits, at the
/// latest when the emulator ends.
fn in_time<T: Send + 'static>(
    limit: Duration,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    let (tell, told) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tell.send(work());
    });
    told.recv_timeout(limit).ok()
}

/// Whether a started emulator is of use: its disk finishes writes, and Android starts apps.
fn works(adb_port: u16, serial: &str, slack: f64) -> bool {
    disk_settles(adb_port, serial, DISK.mul_f64(slack))
        && !starts_no_apps_within(adb_port, serial, slack)
}

/// TB-84: some states come back with a broken picture: Android's home screen still draws, and with
/// the first app that opens everything is black until a cold boot. So one of Android's own pages is
/// opened and looked at (about a second); what cannot be looked at counts as drawn while Android
/// still answers. TB-145: a state may also die here, seconds after it was loaded; no picture and no
/// dialog were taken for a good sign then, and a dead emulator was handed over.
///
/// TB-139: that page itself may still be drawn, and all is black from the next screen on, so the home
/// screen is looked at once more. The emulator also tells it in its log, but only later.
fn draws_apps(adb_port: u16, report: &BootReport, slack: f64, programs: u32) -> bool {
    // to test what a run does about a state that is bad all the same
    if std::env::var_os("TUMR_TRUST_STATE").is_some() {
        return true;
    }
    let shell = |c: &str| adb::shell(adb_port, &report.serial, c);
    let begun = Instant::now();
    // the emulator may have tried out a broken state before
    let errors = health::gl_errors(Path::new(&report.log));
    let step = |what: &str| {
        tracing::debug!(avd = %report.avd, slack, seconds = secs(begun.elapsed()), "loaded state: {what}");
    };
    let alive = || {
        let limit = Duration::from_secs(4).mul_f64(slack.min(2.0));
        echoes_within(adb_port, &report.serial, limit)
    };
    let grpc = report
        .grpc_port
        .map(|p| crate::grpc::Emulator::new(p, report.grpc_token.clone()));
    let first = grab(adb_port, &report.serial, grpc.as_ref());
    // TB-96: "no answer" and "timeout" are what a state that hangs says, and a busy Android too
    let opened = shell("am start -W -n com.android.settings/.Settings");
    tracing::debug!(?opened, "loaded state: the first page");
    if opened
        .as_ref()
        .map_or(true, |o| o.contains("Status: timeout"))
    {
        // a good state opens it within 1 to 3 s beside 6 of 8 busy processors; seen: 81 s for a dead one
        let slack = slack.min(1.5);
        return alive()
            && app_came(adb_port, &report.serial, slack)
            && answers(adb_port, &report.serial, slack);
    }
    step("a page opened");
    // the home screen slides away first, and that one draws
    std::thread::sleep(Duration::from_millis(800));
    // an app may need a moment to appear; the broken picture stays black, or of one colour. Beside 6
    // of 8 busy processors a good state draws within a second, a dead one not within 30 s either
    //
    // TB-137: the picture also has to change. Instead of going black, a dead state may leave the home
    // screen standing, which looked like a drawn program.
    let appears = |before: &Health| {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(8).mul_f64(slack.min(2.0)) {
            let seen = grab(adb_port, &report.serial, grpc.as_ref());
            if seen.width == 0 {
                return alive().then_some(seen);
            }
            if seen.ok && !seen.same_picture(before) {
                return Some(seen);
            }
            std::thread::sleep(Duration::from_millis(400));
        }
        None
    };
    let page = appears(&first);
    step("the page was looked at");
    let home = |before: &Health| {
        let _ = shell("am force-stop com.android.settings; input keyevent KEYCODE_HOME");
        // the home screen comes back
        std::thread::sleep(Duration::from_millis(800));
        appears(before)
    };
    let Some(mut at_home) = page.and_then(|p| home(&p)) else {
        tracing::info!(avd = %report.avd, "loaded state: the first page or the home screen does not appear");
        return false;
    };
    step("the home screen was looked at");
    // Up to here Android's settings may have been running already. Some states draw those, but start no
    // new program, or draw it black (2026-12-31, Tablet), and the home screen behind it looked like a
    // good picture. So: a new program, Android's word that it is there, and two looks at it.
    let opens = || {
        let said = shell("am start -S -W -n com.android.settings/.Settings");
        tracing::debug!(?said, "loaded state: a new program");
        said.is_ok_and(|o| o.contains("Status: ok"))
    };
    for nth in 1..=programs {
        if !(opens() || (alive() && opens())) {
            return false;
        }
        let mut shown = Health::default();
        for _ in 0..2 {
            std::thread::sleep(Duration::from_millis(1000));
            let Some(seen) = appears(&at_home) else {
                tracing::info!(avd = %report.avd, nth, "loaded state: a new program does not appear");
                return false;
            };
            shown = seen;
        }
        step("a new program was looked at");
        let Some(seen) = home(&shown) else {
            tracing::info!(avd = %report.avd, nth, "loaded state: the home screen does not come back");
            return false;
        };
        at_home = seen;
    }
    step("both once more");
    !health::broken_since(Path::new(&report.log), errors)
        && crate::anr::settle(adb_port, &report.serial)
        && alive()
}

/// TB-161: the look at a start. The state was tried out thoroughly when it was saved; of the 12 bad ones
/// that still came through on 2027-01-01 with the steps noted, 10 already failed with the first program.
/// So: one new program, its picture, the home screen again. About 2 s instead of 7. What is left shows
/// with the first app of the user, which the Core looks at.
fn draws_one(adb_port: u16, report: &BootReport, slack: f64) -> bool {
    if std::env::var_os("TUMR_TRUST_STATE").is_some() {
        return true;
    }
    let errors = health::gl_errors(Path::new(&report.log));
    let grpc = report
        .grpc_port
        .map(|p| crate::grpc::Emulator::new(p, report.grpc_token.clone()));
    let begun = Instant::now();
    let changes = |before: &Health| {
        let begun = Instant::now();
        while begun.elapsed() < Duration::from_secs(8).mul_f64(slack.min(2.0)) {
            let seen = grab(adb_port, &report.serial, grpc.as_ref());
            if seen.ok && !seen.same_picture(before) {
                return Some(seen);
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        None
    };
    let opens = || {
        let said = adb::shell(
            adb_port,
            &report.serial,
            "am start -S -W -n com.android.settings/.Settings",
        );
        said.is_ok_and(|o| o.contains("Status: ok"))
    };
    let step = |what: &str| {
        tracing::info!(avd = %report.avd, seconds = secs(begun.elapsed()), "loaded state, short look: {what}");
    };
    if !(opens() || opens()) {
        step("no program starts");
        return false;
    }
    let Some(page) = changes(&report.health) else {
        step("a new program does not appear");
        return false;
    };
    let _ = adb::shell(
        adb_port,
        &report.serial,
        "input keyevent KEYCODE_HOME; am force-stop com.android.settings",
    );
    if changes(&page).is_none() {
        step("the home screen does not come back");
        return false;
    }
    let good = !health::broken_since(Path::new(&report.log), errors)
        && crate::anr::settle(adb_port, &report.serial);
    step(if good { "fine" } else { "errors" });
    good
}

/// TB-115: a state may come back in which Android answers every question, but starts no program: the
/// page asked for never gets a process. A busy Android starts it, only late.
fn app_came(adb_port: u16, serial: &str, slack: f64) -> bool {
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(15).mul_f64(slack) {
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
fn answers(adb_port: u16, serial: &str, slack: f64) -> bool {
    let user = adb::shell_bytes(
        adb_port,
        serial,
        "am get-current-user",
        Duration::from_secs(20).mul_f64(slack),
    );
    user.is_ok_and(|o| is_user(&String::from_utf8_lossy(&o)))
        && crate::anr::settle(adb_port, serial)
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
        boot: opts.clone(),
    };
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
        match launch_saved(opts, record) {
            Ok(mut inst) if inst.report.health.ok => {
                inst.report.attempts = attempts;
                inst.keep = opts.save_snapshot.then(|| keep.clone());
                let log = std::fs::read_to_string(&inst.report.log).unwrap_or_default();
                if inst.report.mode == BootMode::Warm && !snapshot_load_failed(&log) {
                    return Ok(inst);
                }
                inst.fresh = true;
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
    // SNAP-001: 4 GB that nobody loads any more; the full start makes a new one
    forget_record(&opts.avd_dir);
    let _ = prune_state(&opts.avd_dir);
    let mut inst = match launch(opts, From::Nothing) {
        Err(e) if e.starts_with(HUNG) && !opts.supervisor.is_closed() => {
            attempts += 1;
            cold_reason = Some(format!("{e}; started again"));
            launch(opts, From::Nothing)?
        }
        other => other?,
    };
    inst.report.cold_reason = cold_reason;
    inst.report.attempts = attempts;
    // TB-141: on a busy PC a black screen may only be a late one: once more before the graphics
    // card is blamed
    if !inst.report.health.ok
        && inst.report.health.width > 0
        && crate::pc::slack(inst.pid()) >= crate::pc::BUSY
    {
        inst.stop();
        inst = launch(opts, From::Nothing)?;
        inst.report.cold_reason =
            Some("the screen stayed black while the PC was busy; started again".into());
        inst.report.attempts = attempts + 1;
    }
    if !inst.report.health.ok {
        let health = inst.report.health.clone();
        inst.stop();
        let problem = health.problem.unwrap_or_default();
        return Err(if health.width == 0 {
            format!("{NO_PICTURE} ({problem})")
        } else {
            format!("{RENDER_FAILED}: {problem}")
        });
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

    /// TB-155
    #[test]
    fn a_check_that_hangs_ends_in_time() {
        let begun = Instant::now();
        let slow = in_time(Duration::from_millis(100), || {
            std::thread::sleep(Duration::from_secs(3));
            1
        });
        assert_eq!(slow, None);
        assert!(begun.elapsed() < Duration::from_secs(2));
        assert_eq!(in_time(Duration::from_secs(5), || 2), Some(2));
    }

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
            std::fs::create_dir_all(dir.join("snapshots").join(STATE)).unwrap();
            std::fs::write(dir.join("snapshots").join(STATE).join("ram.bin"), [0; 100]).unwrap();
            std::fs::write(dir.join("userdata-qemu.img.qcow2"), "apps").unwrap();
            std::fs::write(dir.join("hardware-qemu.ini"), "x").unwrap();
            std::fs::write(dir.join(RECORD_FILE), "{}").unwrap();
        }
        let fold = home.join("tumr_fold_api36.avd");
        std::fs::create_dir_all(fold.join("snapshots").join(OLD_STATES[0])).unwrap();
        std::fs::write(
            fold.join("snapshots").join(OLD_STATES[0]).join("ram.img"),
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
        std::fs::create_dir_all(fold.join("snapshots").join(OLD_STATES[1])).unwrap();
        std::fs::write(
            fold.join("snapshots").join(OLD_STATES[1]).join("ram.bin"),
            [0; 25],
        )
        .unwrap();
        assert_eq!(drop_state(&fold), 175);
        assert!(fold.join("userdata-qemu.img.qcow2").is_file(), "apps stay");
        assert!(read_record(&fold).is_none() && !fold.join("snapshots").join(STATE).exists());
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
            name: STATE.into(),
            gpu: "host".into(),
            emulator: "37.2.13".into(),
            saved_unix: 1,
            gpu_driver: None,
            ram_mb: None,
            calm: true,
            in_use: false,
            proven: true,
            memory_mb: None,
        };
        write_record(&d, &r).unwrap();
        assert!(warm_usable(&d, "host", "37.2.13", None)
            .unwrap_err()
            .contains("missing"));
        std::fs::create_dir_all(d.join("snapshots").join(STATE)).unwrap();
        assert_eq!(warm_usable(&d, "host", "37.2.13", None).unwrap(), r);
        assert!(warm_usable(&d, "swiftshader", "37.2.13", None)
            .unwrap_err()
            .contains("GPU mode 'host'"));
        assert!(warm_usable(&d, "host", "38.0.1", None)
            .unwrap_err()
            .contains("emulator 37.2.13"));
        // TB-145: saved from a running phone
        let running = r#"{"name":"default_boot","gpu":"host","emulator":"37.2.13","saved_unix":1}"#;
        std::fs::write(d.join(RECORD_FILE), running).unwrap();
        assert!(warm_usable(&d, "host", "37.2.13", None)
            .unwrap_err()
            .contains("older TUMR"));
        write_record(&d, &r).unwrap();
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
            name: STATE.into(),
            gpu: "host".into(),
            emulator: "37.2.13".into(),
            saved_unix: 1,
            gpu_driver: None,
            ram_mb: None,
            calm: true,
            in_use: false,
            proven: true,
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
        let failed = "INFO | Loading snapshot 'default_boot'...\nWARNING | Error -1 from the snapshot callback\nWARNING | Failed to load snapshot 'default_boot'\n";
        assert!(snapshot_load_failed(failed));
        assert!(!snapshot_load_failed(
            "INFO | Loading snapshot 'default_boot'...\nINFO | Boot completed\n"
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
        let cold = o.args(5556, 8554, From::Nothing).join(" ");
        assert!(cold.contains("-avd tumr_standard_api36 -gpu host"));
        assert!(cold.contains("-port 5556 -grpc 8554 -grpc-use-token"));
        assert!(cold.contains("-no-window") && cold.ends_with("-no-snapshot-load"));
        // TB-161: it writes its state when it ends; only a trial never does
        assert!(!cold.contains("-no-snapshot-save"));
        let warm = o.args(5554, 8554, From::Saved).join(" ");
        assert!(!warm.contains("-no-snapshot"), "{warm}");
        let trial = o.args(5554, 8554, From::Trial).join(" ");
        assert!(trial.contains("-no-snapshot-save") && !trial.contains("-no-snapshot-load"));
        let none = BootOptions {
            save_snapshot: false,
            ..o
        };
        assert!(none
            .args(5554, 8554, From::Nothing)
            .join(" ")
            .contains("-no-snapshot-save -no-snapshot-load"));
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
    fn old_states_and_the_present_one_are_removed_apart() {
        let d = tmp("states");
        let put = |state: &str, bytes: usize| {
            let dir = d.join("snapshots").join(state);
            std::fs::create_dir_all(dir.join("textures")).unwrap();
            std::fs::write(dir.join("textures").join("t.bin"), vec![0u8; bytes]).unwrap();
        };
        put(STATE, 100);
        put(OLD_STATES[0], 3000);
        put(OLD_STATES[1], 500);
        assert_eq!(prune_old(&d), 3500);
        assert!(d.join("snapshots").join(STATE).exists());
        assert_eq!(prune_state(&d), 100);
        assert_eq!(prune_state(&d) + prune_old(&d), 0, "nothing left");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// TB-161: a state counts only when the emulator finished it, and never while it is worked in.
    #[test]
    fn a_state_that_was_cut_off_is_not_loaded() {
        let d = tmp("cut");
        let dir = d.join("snapshots").join(STATE);
        std::fs::create_dir_all(&dir).unwrap();
        let begun = SystemTime::now();
        assert!(!written_since(&d, begun), "nothing was written");
        std::fs::write(dir.join("snapshot.pb"), "x").unwrap();
        assert!(written_since(&d, begun));
        assert!(
            !written_since(&d, begun + Duration::from_secs(60)),
            "an old one"
        );
        std::fs::write(dir.join("ram.img.dirty"), "").unwrap();
        assert!(!written_since(&d, begun), "cut off");
        let r = SnapshotRecord {
            name: STATE.into(),
            gpu: "host".into(),
            emulator: "1".into(),
            saved_unix: 1,
            gpu_driver: None,
            ram_mb: None,
            calm: true,
            in_use: true,
            proven: true,
            memory_mb: None,
        };
        write_record(&d, &r).unwrap();
        assert!(warm_usable(&d, "host", "1", None)
            .unwrap_err()
            .contains("cut off"));
        let old = SnapshotRecord {
            name: OLD_STATES[0].into(),
            in_use: false,
            ..r
        };
        write_record(&d, &old).unwrap();
        assert!(warm_usable(&d, "host", "1", None)
            .unwrap_err()
            .contains("older TUMR"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn android_tells_how_long_it_runs() {
        assert_eq!(uptime("83.21 301.40\n"), Some(83.21));
        assert_eq!(uptime("cat: no"), None);
    }
}
