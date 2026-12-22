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
    if !avd_dir.join("snapshots").join(&r.name).is_dir() {
        return Err("the snapshot files are missing".into());
    }
    Ok(r)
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
    #[must_use]
    pub fn args(&self, console: u16, grpc: u16, warm: bool) -> Vec<String> {
        let mut a: Vec<String> = [
            "-avd",
            &self.avd,
            "-gpu",
            &self.gpu,
            "-no-audio",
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
        if warm {
            a.extend(["-snapshot".into(), SNAPSHOT.into()]);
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

    /// TB-28: saves the emulator's state, then stops it. A warm start puts the whole disk back to
    /// the saved state, so without this every app and its data since then would be gone. Nothing
    /// is saved when the screen does not draw, or when none of the developer's apps is (or was)
    /// on it. Returns whether the state was saved.
    #[allow(clippy::must_use_candidate)] // stopping is the point; the answer is for the log
    pub fn stop_keeping(mut self) -> bool {
        let saved = self.save_state().unwrap_or(false);
        self.stop();
        saved
    }

    fn save_state(&mut self) -> Result<bool, String> {
        let Some(keep) = self.keep.clone() else {
            return Ok(false);
        };
        if !self.is_running() || !self.report.health.ok {
            return Ok(false);
        }
        let serial = self.report.serial.clone();
        let apps = own_apps(keep.adb_port, &serial)?;
        if apps.is_empty() && read_apps(&keep.avd_dir).is_empty() {
            return Ok(false);
        }
        // a quiet state: no app in front or in the background, everything written to the disk
        let _ = adb::shell(keep.adb_port, &serial, "input keyevent KEYCODE_HOME");
        let _ = adb::shell(keep.adb_port, &serial, "am kill-all; sync");
        let grpc = self
            .report
            .grpc_port
            .map(|p| crate::grpc::Emulator::new(p, self.report.grpc_token.clone()));
        // TB-46: a frozen screen still shows its last picture; saved, it would come back frozen
        if !crate::focus::ensure(keep.adb_port, &serial)
            || !check_render(keep.adb_port, &serial, grpc.as_ref()).ok
        {
            return Ok(false);
        }
        save_snapshot(&keep, &mut self.report)?;
        write_apps(&keep.avd_dir, &apps);
        Ok(true)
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
    }
}

/// The apps somebody installed (not the system image's own).
fn own_apps(adb_port: u16, serial: &str) -> Result<Vec<String>, String> {
    adb::shell(adb_port, serial, "pm list packages -3")
        .map(|t| packages(&t))
        .map_err(|e| e.to_string())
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

/// Waits (up to 12 s) for a healthy launcher screen; returns the last assessment.
fn check_render(adb_port: u16, serial: &str, grpc: Option<&crate::grpc::Emulator>) -> Health {
    // PRV-013: the emulator's virtual UWB chip fails soon after boot, and the system image's own
    // UWB diagnostics then file a full bug report ("Screenshot taken with bug report" on the
    // screen). Apps almost never need UWB on an emulator; the setting persists in the AVD.
    let _ = adb::shell(adb_port, serial, "cmd uwb disable-uwb");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_WAKEUP");
    let _ = adb::shell(adb_port, serial, "input keyevent KEYCODE_HOME");
    let start = Instant::now();
    let mut last = Health::default();
    while start.elapsed() < Duration::from_secs(12) {
        std::thread::sleep(Duration::from_millis(400));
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

fn launch(opts: &BootOptions, warm: bool) -> Result<Instance, String> {
    let owner = process_name(&opts.avd);
    let in_use = console_ports_in_use(&known_serials(opts.adb_port));
    let console_lease = opts.ports.lease(&owner, PortRange::EMULATOR, &in_use)?;
    let grpc_lease = opts.ports.lease(&owner, PortRange::GRPC, &[])?;
    let (console, grpc) = (console_lease.port, grpc_lease.port);
    let log = opts.log_dir.join(format!("emulator-{}.log", opts.avd));
    let mut spec =
        ProcessSpec::new(&owner, &opts.emulator_exe, &log).args(opts.args(console, grpc, warm));
    spec.env.clone_from(&opts.env);
    spec.env_remove.clone_from(&opts.env_remove);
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
        if start.elapsed() > timeout {
            inst.stop();
            return Err(format!(
                "the emulator did not finish booting within {} s; log: {}",
                timeout.as_secs(),
                log.display()
            ));
        }
        let online = adb::devices(opts.adb_port)
            .is_ok_and(|d| d.iter().any(|x| x.serial == serial && x.is_ready()));
        if online
            && adb::shell(opts.adb_port, &serial, "getprop sys.boot_completed")
                .is_ok_and(|v| v == "1")
        {
            break;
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
    Ok(inst)
}

/// The emulator logs this when `-snapshot <name>` could not be restored; it then cold-boots.
#[must_use]
pub fn snapshot_load_failed(log: &str) -> bool {
    log.contains(&format!("Failed to load snapshot '{SNAPSHOT}'"))
}

/// The emulator's own quick-boot snapshot. The product never loads it (it boots from
/// [`SNAPSHOT`] or cold), yet the emulator writes it during a cold boot: a copy of the whole guest
/// memory, 4 GB per phone (SNAP-001).
pub const QUICKBOOT: &str = "default_boot";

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
    let mut c = Console::connect(report.console_port, Duration::from_secs(5))?;
    c.set_timeout(Duration::from_secs(180));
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
        },
    )
    .map_err(|e| e.to_string())?;
    report.snapshot_saved = true;
    Ok(())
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
    if warm.is_ok() {
        match launch(opts, true) {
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
                if opts.save_snapshot {
                    if let Err(e) = save_snapshot(&keep, &mut inst.report) {
                        inst.report.cold_reason = Some(format!(
                            "the emulator could not load the snapshot and booted cold; saving a new one failed: {e}"
                        ));
                    }
                }
                return Ok(inst);
            }
            Ok(inst) => {
                cold_reason = Some(format!(
                    "the screen was black after loading the snapshot ({}); booted cold instead",
                    inst.report.health.problem.clone().unwrap_or_default()
                ));
                inst.stop();
            }
            Err(e) => cold_reason = Some(format!("loading the snapshot failed: {e}")),
        }
        forget_record(&opts.avd_dir);
        attempts += 1;
    }
    let mut inst = launch(opts, false)?;
    inst.report.cold_reason = cold_reason;
    inst.report.attempts = attempts;
    if !inst.report.health.ok {
        let problem = inst.report.health.problem.clone().unwrap_or_default();
        inst.stop();
        return Err(format!("{RENDER_FAILED}: {problem}"));
    }
    if opts.save_snapshot {
        inst.keep = Some(keep.clone());
        if let Err(e) = save_snapshot(&keep, &mut inst.report) {
            inst.report.cold_reason = Some(format!(
                "{}; saving the warm snapshot failed: {e}",
                inst.report.cold_reason.clone().unwrap_or_default()
            ));
        }
    }
    Ok(inst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-emu-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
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
        let cold = o.args(5556, 8554, false).join(" ");
        assert!(cold.contains("-avd tumr_standard_api36 -gpu host"));
        assert!(cold.contains("-port 5556 -grpc 8554 -grpc-use-token"));
        assert!(cold.contains("-no-window") && cold.ends_with("-no-snapshot-load"));
        assert!(cold.contains("-no-snapshot-save"));
        let warm = o.args(5554, 8554, true).join(" ");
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
