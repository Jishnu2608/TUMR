//! React Native / Expo adapter (Phase 3 step 3.4: ADP-004, ADP-005, ADP-007).
//!
//! Two modes, chosen from the project:
//!
//! | Mode | When | Run |
//! |---|---|---|
//! | Expo Go (fast path) | Expo project without an `android` folder | Metro via `expo start --go --android`: Expo CLI installs Expo Go if needed and opens the project — no native build |
//! | Native | bare React Native, or Expo with `android` (dev build / prebuild) | Metro (`react-native start` / `expo start --dev-client`) + Gradle build of `android` (Gradle adapter) + install + launch |
//!
//! ADP-007 (POC-006 findings 7 and 8): Metro listens on `localhost` only (never the LAN) and the
//! device reaches it through `adb reverse tcp:<port>`; `CI` is never set, because it turns off
//! Metro's file watching (no Fast Refresh).
//!
//! Capabilities: Fast Refresh (hot reload) is Metro's own — it applies saved files by itself, so
//! a `hot` reload only confirms it; `restart` reloads the JS bundle (`R R` on the device); `full`
//! restarts Metro (Expo Go) or rebuilds and reinstalls the native app.
//!
//! TMW-03: `preview` opens the project inside TUMR Mate instead; nothing is compiled.

pub mod bundler;
pub mod logged;
pub mod parked;
pub mod places;
mod preview;
pub use preview::{demo, CLOSED_EARLY};
mod saved;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tumr_adapter::problems::{parse_line, LogFollower};
use tumr_adapter::{
    Adapter, AdapterContext, AdapterError, Capabilities, Event, Framework, Issue, Phase,
    PreviewHost, Problem, ReloadKind, RunningApp, Severity, Sink,
};
use tumr_supervisor::{ProcessSpec, RunState};

/// Longest project path for native React Native builds: `CMake` keeps object paths under 250
/// characters, and React Native's codegen nests ~170 characters below the project.
pub const MAX_NATIVE_PATH: usize = 80;

/// Package of the Expo Go app.
pub const EXPO_GO: &str = "host.exp.exponent";
/// Longest wait for dependencies, Metro's first bundle, or a native build.
pub const SLOW: Duration = Duration::from_secs(30 * 60);
/// EXPO-011: how long the app may run without Metro doing anything (no bundling, no output)
/// before the wait gives up: the app is not loading from Metro (for example a dev build that
/// shows its launcher).
pub const LOAD_IDLE: Duration = Duration::from_secs(3 * 60);
/// TB-50: how long a started app may have no process before the wait gives up.
const GONE: Duration = Duration::from_secs(8);
/// TB-103: an app in front asks Metro for its code within a few seconds.
const LOST_SCREEN: Duration = Duration::from_secs(25);

#[derive(Debug, Default, Clone, Copy)]
pub struct ReactNative;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    ExpoGo,
    Native,
}

/// Package manager from the lockfile (npm when there is none).
#[must_use]
pub fn package_manager(root: &Path) -> &'static str {
    if root.join("pnpm-lock.yaml").is_file() {
        "pnpm"
    } else if root.join("yarn.lock").is_file() {
        "yarn"
    } else if root.join("bun.lockb").is_file() || root.join("bun.lock").is_file() {
        "bun"
    } else {
        "npm"
    }
}

/// Dependencies are fully installed: the package manager's completion marker exists (a folder
/// with only some packages, e.g. after an interrupted install, does not count).
#[must_use]
pub fn dependencies_installed(root: &Path) -> bool {
    let nm = root.join("node_modules");
    if !nm.is_dir() {
        return false;
    }
    match package_manager(root) {
        "pnpm" => nm.join(".modules.yaml").is_file(),
        "yarn" => nm.join(".yarn-state.yml").is_file() || nm.join(".yarn-integrity").is_file(),
        "npm" => nm.join(".package-lock.json").is_file(),
        _ => true,
    }
}

fn package_json(root: &Path) -> serde_json::Value {
    std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(serde_json::Value::Null)
}

/// Whether `expo` is a dependency.
#[must_use]
pub fn uses_expo(root: &Path) -> bool {
    let p = package_json(root);
    ["dependencies", "devDependencies"]
        .iter()
        .any(|k| p[k].get("expo").is_some())
}

#[must_use]
pub fn mode(root: &Path) -> Mode {
    if uses_expo(root) && !root.join("android").is_dir() {
        Mode::ExpoGo
    } else {
        Mode::Native
    }
}

/// `expo start` / `react-native start` arguments (ADP-007: localhost only).
#[must_use]
/// `install_expo_go`: Expo Go is missing, so Expo CLI (`--android`) downloads and installs it.
/// Otherwise the product opens the project itself, without Expo CLI's online Expo Go check.
pub fn metro_args(root: &Path, mode: Mode, port: u16, install_expo_go: bool) -> Vec<String> {
    let port = port.to_string();
    let mut a: Vec<String> = if uses_expo(root) {
        let mut v = vec!["npx", "expo", "start", "--localhost", "--port", &port];
        match mode {
            Mode::ExpoGo if install_expo_go => v.extend(["--go", "--android"]),
            Mode::ExpoGo => v.push("--go"),
            Mode::Native => v.push("--dev-client"),
        }
        v.into_iter().map(String::from).collect()
    } else {
        [
            "npx",
            "react-native",
            "start",
            "--host",
            "127.0.0.1",
            "--port",
            &port,
        ]
        .into_iter()
        .map(String::from)
        .collect()
    };
    a.insert(0, "/c".into());
    a.insert(0, "/d".into());
    a
}

/// Something accepts connections on localhost:`port`.
fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// Metro answers `packager-status:running` on `/status`: the check the app itself makes before
/// it asks for the bundle.
fn metro_ready(port: u16) -> bool {
    use std::io::{Read as _, Write as _};
    let Ok(mut s) = std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    ) else {
        return false;
    };
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    if s.write_all(b"GET /status HTTP/1.0\r\nHost: localhost\r\n\r\n")
        .is_err()
    {
        return false;
    }
    let mut body = String::new();
    let _ = s.read_to_string(&mut body);
    body.contains("packager-status:running")
}

/// Longest wait for Metro before the app is launched anyway.
const METRO_START: Duration = Duration::from_secs(180);

/// Waits until Metro is ready (or stopped, or [`METRO_START`] passed). Without it a reused APK
/// was launched about 2 s after Metro started, before it listened, and the app showed "Unable to
/// load script" and never asked for the bundle (live test 2026-11-19).
fn wait_for_metro(ctx: &AdapterContext, port: u16, sink: &Sink) {
    if metro_ready(port) {
        return;
    }
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!("waiting for Metro on localhost:{port}"),
    });
    let name = format!("metro:{}", ctx.group);
    let start = Instant::now();
    let since = tumr_device::cancel::since_now();
    while !metro_ready(port) {
        if !ctx.supervisor.is_running(&name) || start.elapsed() > METRO_START || since.cancelled() {
            return; // wait_ready reports why
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// First free port from 8081 (React Native's default, which native builds expect).
fn metro_port(from: u16) -> Result<u16, AdapterError> {
    (from..=8180)
        .find(|&p| tumr_supervisor::ports::bindable(p))
        .ok_or_else(|| AdapterError::Failed("no free port for Metro in 8081..8180".into()))
}

/// The device reaches Metro on its own localhost through adb.
fn forward(ctx: &AdapterContext, port: u16) -> Result<(), AdapterError> {
    let p = format!("tcp:{port}");
    adb(ctx, &["reverse", &p, &p])
}

/// The device itself uses this port already. MATE-163: a phone on the cable that is also here over
/// the network holds it for that connection.
fn taken_there(e: &AdapterError) -> bool {
    e.to_string().contains("Address already in use")
}

/// A port that is free on this PC and on the device, forwarded.
fn forwarded_port(ctx: &AdapterContext) -> Result<u16, AdapterError> {
    let mut port = metro_port(8081)?;
    loop {
        match forward(ctx, port) {
            Ok(()) => return Ok(port),
            Err(e) if taken_there(&e) && port < 8180 => port = metro_port(port + 1)?,
            Err(e) => return Err(e),
        }
    }
}

/// Expo / Metro output that marks a finished bundle.
#[must_use]
pub fn bundled(line: &str) -> bool {
    let l = line.trim();
    // progress of a bundle that is still being made: `BUNDLE  ./index.js ░░░ 0% (0/1)`
    if l.contains("% (") && !l.contains("100") {
        return false;
    }
    (l.contains("Bundled") && !l.contains("Bundling failed")) || l.starts_with("BUNDLE ")
}

fn bundling_failed(line: &str) -> bool {
    line.contains("Bundling failed") || line.contains("Unable to resolve module")
}

fn env_for(ctx: &AdapterContext) -> std::collections::HashMap<String, String> {
    let mut env = ctx.env.clone();
    env.remove("CI"); // ADP-007: CI turns off Metro's watcher
    env.insert("ANDROID_HOME".into(), ctx.sdk.display().to_string());
    env.insert("ANDROID_SDK_ROOT".into(), ctx.sdk.display().to_string());
    env.insert("EXPO_NO_TELEMETRY".into(), "1".into());
    if let Some(j) = &ctx.jdk_home {
        env.insert("JAVA_HOME".into(), j.display().to_string());
    }
    env
}

/// MATE-126: makes the `android` folder of an Expo project with Expo's own tool. Only after a
/// person's yes: it writes into the project.
///
/// # Errors
/// The packages could not be installed, or Expo's tool failed.
pub fn prebuild(ctx: &AdapterContext, sink: &Sink) -> Result<(), AdapterError> {
    if !dependencies_installed(&ctx.project) {
        let pm = package_manager(&ctx.project);
        run_tool(ctx, pm, &[pm, "install"], sink)?;
    }
    let mut quiet = ctx.clone();
    // it would ask about changes that are not committed yet; the person has been asked here
    quiet.env.insert("EXPO_NO_GIT_STATUS".into(), "1".into());
    run_tool(
        &quiet,
        "prebuild",
        &[
            "npx",
            "expo",
            "prebuild",
            "--platform",
            "android",
            "--no-install",
        ],
        sink,
    )?;
    if ctx.project.join("android").join("gradlew.bat").is_file() {
        Ok(())
    } else {
        Err(AdapterError::Failed(
            "Expo's tool ended without an android folder".into(),
        ))
    }
}

fn adb(ctx: &AdapterContext, args: &[&str]) -> Result<(), AdapterError> {
    let out = std::process::Command::new(&ctx.device.adb.adb_exe)
        .args([
            "-P",
            &ctx.device.adb.port.to_string(),
            "-s",
            &ctx.device.serial,
        ])
        .args(args)
        .envs(&ctx.device.adb.env)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| AdapterError::Failed(format!("adb: {e}")))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(AdapterError::Failed(format!(
            "adb {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// Runs a one-shot tool (dependency install) in the run's group; waits for it.
///
/// # Errors
/// It did not start, failed, was stopped or did not finish.
pub fn run_tool(
    ctx: &AdapterContext,
    name: &str,
    args: &[&str],
    sink: &Sink,
) -> Result<(), AdapterError> {
    let pname = format!("{name}:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("{name}-{}.log", ctx.group.replace(':', "-")));
    let mut spec = ProcessSpec::new(&pname, "cmd.exe", &log)
        .args(["/d", "/c"].iter().chain(args.iter()).copied());
    spec.env = env_for(ctx);
    spec.cwd = Some(ctx.project.clone());
    spec.group = Some(ctx.group.clone());
    sink(Event::Phase {
        phase: Phase::Building,
        message: args.join(" "),
    });
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start {name}: {e}")))?;
    let start = Instant::now();
    loop {
        let st = ctx.supervisor.status(&pname);
        if !matches!(st.as_ref().map(|s| s.state), Some(RunState::Running)) {
            if tumr_adapter::was_stopped(st.as_ref()) {
                return Err(AdapterError::Stopped);
            }
            let code = st.and_then(|s| s.exit_code);
            if code == Some(0) {
                return Ok(());
            }
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            let tail: Vec<&str> = text.lines().rev().take(8).collect();
            return Err(AdapterError::BuildFailed {
                summary: format!(
                    "`{}` failed ({code:?}): {}",
                    args.join(" "),
                    tail.into_iter().rev().collect::<Vec<_>>().join(" | ")
                ),
                problems: Vec::new(),
            });
        }
        if start.elapsed() > SLOW {
            ctx.supervisor.stop(&pname);
            return Err(AdapterError::Failed(format!(
                "`{}` did not finish",
                args.join(" ")
            )));
        }
        let _ = ctx.supervisor.wait_exit(&pname, Duration::from_millis(300));
    }
}

/// Metro started for this run.
#[derive(Debug)]
struct Metro {
    name: String,
    log: PathBuf,
    follower: LogFollower,
    port: u16,
}

/// Ends Metro and its link to the device.
fn end_metro(ctx: &AdapterContext, m: &Metro) {
    ctx.supervisor.stop(&m.name);
    let _ = ctx.supervisor.wait_exit(&m.name, Duration::from_secs(5));
    let _ = adb(ctx, &["reverse", "--remove", &format!("tcp:{}", m.port)]);
}

/// TB-11: Metro alone, linked to the device; no app is built, installed or opened.
struct MetroServed {
    ctx: AdapterContext,
    name: String,
    port: u16,
}

impl tumr_adapter::Served for MetroServed {
    fn port(&self) -> u16 {
        self.port
    }

    fn alive(&self) -> bool {
        self.ctx.supervisor.is_running(&self.name)
    }

    fn link(&self) -> Result<(), AdapterError> {
        let p = format!("tcp:{}", self.port);
        adb(&self.ctx, &["reverse", &p, &p])
    }

    fn stop(self: Box<Self>) {
        self.ctx.supervisor.stop(&self.name);
        let _ = self
            .ctx
            .supervisor
            .wait_exit(&self.name, Duration::from_secs(5));
        let _ = adb(
            &self.ctx,
            &["reverse", "--remove", &format!("tcp:{}", self.port)],
        );
    }
}

/// Starts Metro and links it to the device. `open`: also open (or install) Expo Go for an Expo
/// Go project, as a run does; `tumr serve` leaves the device's screen alone.
fn start_metro(
    ctx: &AdapterContext,
    mode: Mode,
    open: bool,
    sink: &Sink,
) -> Result<Metro, AdapterError> {
    // MATE-119: its port and its memory
    parked::end();
    let name = format!("metro:{}", ctx.group);
    // MATE-163: one that an earlier start of this session left behind blocked every later one
    if ctx.supervisor.is_running(&name) {
        ctx.supervisor.stop(&name);
        let _ = ctx.supervisor.wait_exit(&name, Duration::from_secs(5));
    }
    // ADP-007: the device reaches Metro on localhost through adb
    let port = forwarded_port(ctx)?;
    let log = ctx
        .log_dir
        .join(format!("metro-{}.log", ctx.group.replace(':', "-")));
    let _ = std::fs::write(&log, b"");
    let follower = LogFollower::from_end(&log);
    let (aport, serial) = (ctx.device.adb.port, ctx.device.serial.clone());
    let have_go =
        open && mode == Mode::ExpoGo && tumr_device::app::is_installed(aport, &serial, EXPO_GO);
    let env = env_for(ctx);
    let mut args = metro_args(
        &ctx.project,
        mode,
        port,
        open && mode == Mode::ExpoGo && !have_go,
    );
    // TB-45: Metro keeps its cache in the temporary folder
    let cache = env
        .get("TEMP")
        .map(|t| bundler::CacheCheck::new(&ctx.project, Path::new(t)));
    let reset = cache.as_ref().is_some_and(|c| c.reset);
    if reset {
        let flag = if uses_expo(&ctx.project) {
            "--clear"
        } else {
            "--reset-cache"
        };
        args.push(flag.into());
    }
    let mut spec = ProcessSpec::new(&name, "cmd.exe", &log).args(args);
    spec.env = env;
    if mode == Mode::Native && !uses_expo(&ctx.project) {
        spec.env.insert("RCT_METRO_PORT".into(), port.to_string());
    }
    spec.cwd = Some(ctx.project.clone());
    // EXPO-010: Metro gets a job of its own, not the run's shared group job: stopping it then
    // ends the whole tree (cmd → npx → node). In the group job, which outlives its members so
    // the Gradle daemon stays warm, `npx` and `node` kept running and kept the port.
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!(
            "Metro on localhost:{port}{}",
            if reset {
                ", with an empty cache because the Babel or Metro configuration changed"
            } else {
                ""
            }
        ),
    });
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start Metro: {e}")))?;
    if let Some(c) = &cache {
        c.started();
    }
    if have_go {
        // open the project once Metro listens
        let start = Instant::now();
        while !port_open(port) {
            if !ctx.supervisor.is_running(&name) || start.elapsed() > Duration::from_secs(180) {
                break; // wait_ready reports why
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = tumr_device::app::force_stop(aport, &serial, EXPO_GO);
        tumr_device::adb::shell(aport, &serial, &open_expo_go(port))
            .map_err(|e| AdapterError::LaunchFailed(e.to_string()))?;
    }
    Ok(Metro {
        name,
        log,
        follower,
        port,
    })
}

/// Reads Metro output: events, problems; returns `Some(true)` on a finished bundle,
/// `Some(false)` on a failed one.
fn pump(m: &mut Metro, root: &Path, sink: &Sink, problems: &mut Vec<Problem>) -> Option<bool> {
    let mut outcome = None;
    for line in m.follower.new_lines() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(p) = parse_line(&line, root) {
            if !problems.contains(&p) {
                sink(Event::Problem(p.clone()));
                problems.push(p);
            }
        }
        if bundled(&line) {
            sink(Event::Phase {
                phase: Phase::Launching,
                message: line.trim().to_string(),
            });
            outcome = Some(true);
        } else if bundling_failed(&line) {
            outcome = Some(false);
        }
        sink(Event::Log { line });
    }
    outcome
}

/// `am start` that opens the project in Expo Go from Metro on localhost.
#[must_use]
pub fn open_expo_go(port: u16) -> String {
    format!("am start -a android.intent.action.VIEW -d exp://127.0.0.1:{port} {EXPO_GO}")
}

/// TB-91: why Metro ended. Node.js prints the reason first and a stack of its own files after it, and
/// Expo wraps its sentence over several lines.
fn why_ended(log: &str) -> String {
    let lines: Vec<&str> = log
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let noise = |l: &str| {
        l.starts_with("at ")
            || l.starts_with("- ")
            || l.starts_with("Require stack")
            || l.starts_with("Node.js v")
    };
    let reason = lines.iter().position(|l| {
        let l = l.trim_start_matches("Uncaught ");
        [
            "Error:",
            "CommandError:",
            "TypeError:",
            "SyntaxError:",
            "ReferenceError:",
        ]
        .iter()
        .any(|e| l.starts_with(e))
    });
    let chosen: Vec<&str> = if let Some(at) = reason {
        let from = lines[at..].iter().copied();
        from.take_while(|l| !noise(l)).take(5).collect()
    } else {
        let last = lines.iter().rev().copied();
        let mut end: Vec<&str> = last.filter(|l| !noise(l)).take(3).collect();
        end.reverse();
        end
    };
    chosen.join(" ")
}

/// Opens the project's own app; a dev build (EXPO-001) from Metro's present port.
fn open_app(ctx: &AdapterContext, package: &str, metro: u16) -> Result<(), AdapterError> {
    let (port, serial) = (ctx.device.adb.port, &ctx.device.serial);
    match dev_client_scheme(&ctx.project) {
        Some(scheme) => {
            tumr_device::adb::shell(port, serial, &open_dev_client_cmd(&scheme, metro, package))
                .map(|_| ())
                .map_err(|e| AdapterError::LaunchFailed(e.to_string()))
        }
        None => tumr_device::app::launch(port, serial, package, None)
            .map(|_| ())
            .map_err(AdapterError::LaunchFailed),
    }
}

/// Waits for Metro's bundle and the app process.
fn wait_ready(
    ctx: &AdapterContext,
    m: &mut Metro,
    package: &str,
    started: bool,
    sink: &Sink,
) -> Result<(), AdapterError> {
    let start = Instant::now();
    let mut gone: Option<Instant> = None;
    let mut problems = Vec::new();
    let mut bundled_ok = false;
    // EXPO-011: Metro's log growing (bundling progress, any output) counts as activity
    let log_len = |p: &Path| std::fs::metadata(p).map_or(0, |md| md.len());
    let mut last_len = log_len(&m.log);
    let mut active_at = Instant::now();
    let mut again = false;
    loop {
        let len = log_len(&m.log);
        if len != last_len {
            last_len = len;
            active_at = Instant::now();
        }
        match pump(m, &ctx.project, sink, &mut problems) {
            Some(true) => bundled_ok = true,
            Some(false) => {
                // the reason comes in the lines after "Bundling failed"
                std::thread::sleep(Duration::from_millis(300));
                pump(m, &ctx.project, sink, &mut problems);
                return Err(AdapterError::BuildFailed {
                    summary: "Metro could not bundle the app".into(),
                    problems,
                });
            }
            None => {}
        }
        if !ctx.supervisor.is_running(&m.name) {
            let text = std::fs::read_to_string(&m.log).unwrap_or_default();
            return Err(AdapterError::Failed(format!(
                "Metro stopped: {}",
                why_ended(&text)
            )));
        }
        let runs = tumr_device::app::runs(ctx.device.adb.port, &ctx.device.serial, package);
        let running = runs == Some(true);
        if bundled_ok && running {
            return Ok(());
        }
        // TB-50: started, but its process is gone and stays away: nothing will ever load
        if started && runs == Some(false) {
            if gone.get_or_insert_with(Instant::now).elapsed() > GONE {
                return Err(not_running(ctx, package));
            }
        } else {
            gone = None;
        }
        // TB-103: an app that lost the screen before it loaded never asks Metro again
        if started && running && !bundled_ok && !again && active_at.elapsed() > LOST_SCREEN {
            again = true;
            let (port, serial) = (ctx.device.adb.port, &ctx.device.serial);
            if !tumr_device::app::in_front(port, serial, package) {
                sink(Event::Phase {
                    phase: Phase::Launching,
                    message: "another app came in front before yours had loaded; starting yours again. Keep it in front until it shows".into(),
                });
                let _ = tumr_device::adb::shell(port, serial, &format!("am force-stop {package}"));
                open_app(ctx, package, m.port)?;
                active_at = Instant::now();
            }
        }
        if running && !bundled_ok && idle_too_long(active_at.elapsed()) {
            return Err(AdapterError::Failed(format!(
                "the app is running but has not asked Metro (port {}) for its bundle for {} minutes; \
                 it is not loading from Metro (a dev build showing its launcher, or Metro unreachable). \
                 Reload, or run the project again",
                m.port,
                LOAD_IDLE.as_secs() / 60
            )));
        }
        if start.elapsed() > SLOW {
            return Err(AdapterError::Failed(
                "the app did not load its bundle in time".into(),
            ));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// TB-50: the app was started and is gone, with the reason the device gives.
fn not_running(ctx: &AdapterContext, package: &str) -> AdapterError {
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    let why = tumr_device::app::why_gone(port, serial, package)
        .unwrap_or_else(|| "the device log gives no reason".into());
    // seen on an emulator whose saved state was damaged: no new process started any more
    let hint = if serial.starts_with("emulator-") && why.contains("start timeout") {
        " (the emulator starts no new apps: stop it with `tumr device stop`, then start it fresh with `tumr device use standard --cold`)"
    } else {
        ""
    };
    AdapterError::LaunchFailed(format!(
        "{package} closed right after its start; {why}{hint}"
    ))
}

/// EXPO-011: has Metro been quiet for too long while the app runs?
#[must_use]
pub fn idle_too_long(quiet_for: Duration) -> bool {
    quiet_for > LOAD_IDLE
}

/// C-14: a path Gradle reported relative to `android/` → `android/…` from the project root
/// (bare React Native, the user's code), or the full path (Expo, generated by `expo prebuild`).
/// Absolute paths and URLs stay as they are.
#[must_use]
pub fn rebase_android_path(file: &str, android: &Path, expo: bool) -> String {
    let f = file.replace('\\', "/");
    let absolute =
        f.starts_with('/') || (f.len() > 1 && f.as_bytes()[1] == b':') || f.contains("://");
    if absolute {
        file.to_string()
    } else if expo {
        android
            .join(f.replace('/', std::path::MAIN_SEPARATOR_STR))
            .display()
            .to_string()
    } else {
        format!("android/{f}")
    }
}

/// The Gradle side of a React Native project: its `android` folder, and a sink that gives the
/// problems found there the paths the developer knows. The last value: an Expo project.
fn android_side(ctx: &AdapterContext, sink: &Sink) -> (AdapterContext, Sink, bool) {
    let mut g = ctx.clone();
    g.project = ctx.project.join("android");
    g.env = env_for(ctx);
    // UX-AUDIT-01 C-14: Gradle reports paths relative to `android/`. In a bare React Native app
    // that folder is the user's code: give the path from the project root. In an Expo app it is
    // generated by `expo prebuild`: give the full path, so the problem is not "your code" and
    // "open file:line" still finds the file.
    let expo = uses_expo(&ctx.project);
    let android = g.project.clone();
    let outer = sink.clone();
    let sink: Sink = std::sync::Arc::new(move |e: Event| {
        let e = match e {
            Event::Problem(mut p) => {
                p.file = p.file.map(|f| rebase_android_path(&f, &android, expo));
                Event::Problem(p)
            }
            other => other,
        };
        outer(e);
    });
    (g, sink, expo)
}

/// Native app: Gradle build of `android/`, install, launch.
fn native_build(ctx: &AdapterContext, port: u16, sink: &Sink) -> Result<String, AdapterError> {
    let (mut g, sink, expo) = android_side(ctx, sink);
    let sink = &sink;
    g.env.insert("RCT_METRO_PORT".into(), port.to_string());
    // TB-02: the chosen module, else `app` (React Native has one app module)
    let module = tumr_adapter_gradle::choose_module(&g)?.0;
    // only the device's ABI: React Native compiles C++ per ABI (4x the work for all of them)
    let abi = tumr_device::adb::shell(
        ctx.device.adb.port,
        &ctx.device.serial,
        "getprop ro.product.cpu.abi",
    )
    .ok()
    .filter(|a| {
        !a.is_empty()
            && a.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    })
    .unwrap_or_else(|| "x86_64".into());
    // AUD-P1-45: JavaScript comes from Metro; the APK only changes with the native side
    let extra: Vec<PathBuf> = [
        "package.json",
        "package-lock.json",
        "yarn.lock",
        "pnpm-lock.yaml",
        "app.json",
    ]
    .iter()
    .map(|f| ctx.project.join(f))
    .collect();
    // USB-201: an APK built for another CPU (the emulator's x86_64) is rebuilt for this device
    let fits = |apk: &PathBuf| {
        tumr_device::target_check::apk_abis(apk).is_ok_and(|a| a.is_empty() || a.contains(&abi))
    };
    tumr_adapter_gradle::apk_of_cpu(&g.project, &module, &abi, |a| fits(&a.to_path_buf()));
    let apk = match tumr_adapter_gradle::up_to_date_apk(
        &g.project,
        &module,
        &extra,
        tumr_adapter::signing::build_choice(&g.env).as_deref(),
    )
    .filter(fits)
    {
        Some(apk) => {
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!(
                    "reusing {} (no native change since it was built)",
                    apk.display()
                ),
            });
            apk
        }
        None => tumr_adapter_gradle::build_with(
            &g,
            &module,
            &[format!("-PreactNativeArchitectures={abi}")],
            sink,
        )
        .map_err(|e| match e {
            // C-14: the problems of a failed build carry Gradle's paths too
            AdapterError::BuildFailed { summary, problems } => AdapterError::BuildFailed {
                summary,
                problems: problems
                    .into_iter()
                    .map(|mut p| {
                        p.file = p.file.map(|f| rebase_android_path(&f, &g.project, expo));
                        p
                    })
                    .collect(),
            },
            other => other,
        })?,
    };
    let package = tumr_adapter_gradle::install(&g, &apk, sink)?;
    // the app checks Metro once at start; launched before Metro listens, it never loads
    wait_for_metro(ctx, port, sink);
    if let Some(scheme) = dev_client_scheme(&ctx.project) {
        open_dev_client(ctx, &scheme, port, &package, sink)?;
    } else {
        // TB-42: on TUMR's emulator a bare React Native app asks `10.0.2.2` for Metro, which
        // goes through the emulator's proxy; `localhost` goes through `adb reverse` instead
        if ctx.device.serial.starts_with("emulator-") {
            point_at_localhost(ctx, &package, port, sink);
        }
        tumr_adapter_gradle::launch(&g, &package, sink)?;
    }
    Ok(package)
}

/// TB-42: React Native's "debug server host" setting (`debug_http_host`) in the app's default
/// shared preferences, the same one its developer menu writes. Merged into that file: the app's
/// other settings stay. Only for a debuggable app (`run-as`); a failure only leaves the default.
fn point_at_localhost(ctx: &AdapterContext, package: &str, port: u16, sink: &Sink) {
    let (adb_port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    let file = format!("shared_prefs/{package}_preferences.xml");
    let old = tumr_device::adb::shell(adb_port, serial, &format!("run-as {package} cat {file}"))
        .unwrap_or_default();
    let new = with_debug_host(&old, &format!("localhost:{port}"));
    let b64 = base64_encode(new.as_bytes());
    let cmd = format!(
        "run-as {package} sh -c 'mkdir -p shared_prefs && echo {b64} | base64 -d > {file}'"
    );
    match tumr_device::adb::shell(adb_port, serial, &cmd) {
        Ok(out) if out.trim().is_empty() => sink(Event::Log {
            line: format!(
                "{package}: asks Metro at localhost:{port} (adb reverse) on the emulator"
            ),
        }),
        _ => {}
    }
}

/// TB-42: the preferences XML with `debug_http_host` set to `host`, other entries kept.
fn with_debug_host(xml: &str, host: &str) -> String {
    let entry = format!("<string name=\"debug_http_host\">{host}</string>");
    if let (Some(a), Some(close)) = (
        xml.find("<string name=\"debug_http_host\">"),
        xml.find("</map>"),
    ) {
        if let Some(end) = xml[a..].find("</string>") {
            let end = a + end + "</string>".len();
            if end <= close {
                return format!("{}{entry}{}", &xml[..a], &xml[end..]);
            }
        }
    }
    match xml.find("</map>") {
        Some(close) if xml.contains("<map") => {
            format!("{}    {entry}\n{}", &xml[..close], &xml[close..])
        }
        _ => format!("<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map>\n    {entry}\n</map>\n"),
    }
}

fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16)
            | (u32::from(*c.get(1).unwrap_or(&0)) << 8)
            | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// EXPO-001: the `exp+<slug>` URL scheme an Expo dev build (`expo-dev-client`) registers in the
/// manifest `expo prebuild` wrote; `None` for bare React Native or an Expo app without it.
#[must_use]
pub fn dev_client_scheme(root: &Path) -> Option<String> {
    if !uses_expo(root) {
        return None;
    }
    let manifest =
        std::fs::read_to_string(root.join("android/app/src/main/AndroidManifest.xml")).ok()?;
    manifest
        .split("android:scheme=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next())
        .find(|scheme| {
            scheme.starts_with("exp+")
                && scheme.len() <= 120
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
        })
        .map(String::from)
}

/// The `am start` that opens a dev build straight into the app from Metro on localhost (EXPO-001)
/// without the dev menu's first-run sheet (EXPO-002, `disableOnboarding=1`).
/// TB-56: since SDK 58 the whole menu opens on an app's first start and covers it; Expo's own
/// extra (made for Appetize) leaves it closed. A shake or `m` in Metro still opens it.
#[must_use]
pub fn open_dev_client_cmd(scheme: &str, port: u16, package: &str) -> String {
    format!(
        "am start -a android.intent.action.VIEW -d '{scheme}://expo-development-client/?url=http%3A%2F%2F127.0.0.1%3A{port}&disableOnboarding=1' --ez EXDevMenuDisableAutoLaunch true {package}"
    )
}

/// Opens the dev build with its development link and reports it started.
fn open_dev_client(
    ctx: &AdapterContext,
    scheme: &str,
    port: u16,
    package: &str,
    sink: &Sink,
) -> Result<(), AdapterError> {
    sink(Event::Phase {
        phase: Phase::Launching,
        message: format!("{package} (Expo dev build, Metro on port {port})"),
    });
    let (aport, serial) = (ctx.device.adb.port, ctx.device.serial.clone());
    // USB-204: a fresh start, not an old process brought back (see the gradle adapter's launch)
    let _ = tumr_device::app::force_stop(aport, &serial, package);
    let out = tumr_device::adb::shell(aport, &serial, &open_dev_client_cmd(scheme, port, package))
        .map_err(|e| AdapterError::LaunchFailed(e.to_string()))?;
    if out.contains("Error") {
        return Err(AdapterError::LaunchFailed(out));
    }
    // the process appears a moment after `am start` returns
    let mut pid = None;
    for _ in 0..20 {
        pid = tumr_device::app::pid(aport, &serial, package);
        if pid.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    sink(Event::AppStarted {
        package: package.to_string(),
        pid,
    });
    Ok(())
}

impl ReactNative {
    /// What every way to run the project needs: its `package.json` and Node.js.
    #[allow(clippy::unused_self)]
    fn needs_node(self, ctx: &AdapterContext) -> Vec<Issue> {
        let mut v = Vec::new();
        if !ctx.project.join("package.json").is_file() {
            v.push(Issue {
                message: "no package.json in the project folder".into(),
                fix: "open the app's root folder".into(),
            });
        }
        let path = ctx
            .env
            .get("PATH")
            .or_else(|| ctx.env.get("Path"))
            .cloned()
            .unwrap_or_default();
        if !path
            .split(';')
            .any(|d| Path::new(d).join("node.exe").is_file())
        {
            v.push(Issue {
                message: "Node.js is not available".into(),
                fix: "run `tumr install` for this project".into(),
            });
        }
        v
    }
}

impl Adapter for ReactNative {
    fn id(&self) -> &'static str {
        "react-native"
    }
    fn display_name(&self) -> &'static str {
        "React Native / Expo"
    }
    fn frameworks(&self) -> &'static [Framework] {
        &[Framework::ReactNative, Framework::Expo]
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            hot_reload: true,
            hot_restart: true,
            incremental_build: true,
            structured_build_events: false,
        }
    }

    fn validate(&self, ctx: &AdapterContext) -> Vec<Issue> {
        let root = &ctx.project;
        let mut v = self.needs_node(ctx);
        if mode(root) == Mode::Native {
            // TB-33: a folder deeper than MAX_NATIVE_PATH no longer stops the run: the Gradle
            // adapter builds such a project through a short link to the same folder
            if !root.join("android").join("gradlew.bat").is_file() {
                v.push(Issue {
                    message: "android/gradlew.bat is missing".into(),
                    fix: if uses_expo(root) {
                        "run `npx expo prebuild --platform android` once, or remove the android folder to use Expo Go".into()
                    } else {
                        "restore the android folder of the React Native project".into()
                    },
                });
            }
            if !ctx
                .jdk_home
                .as_ref()
                .is_some_and(|j| j.join("bin").join("java.exe").is_file())
            {
                v.push(Issue {
                    message: "no JDK selected for the native build".into(),
                    fix: "run `tumr install` for this project".into(),
                });
            }
        }
        v
    }

    /// JS / TS: nothing — Metro's Fast Refresh applies it. Dependencies, Metro / Babel / app
    /// configuration and native code: full (Metro restart, native rebuild).
    fn change_kind(&self, rel: &str) -> Option<ReloadKind> {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let config = matches!(
            name,
            "package.json"
                | "app.json"
                | "app.config.js"
                | "app.config.ts"
                | "package-lock.json"
                | "yarn.lock"
                | "pnpm-lock.yaml"
        ) || bundler::CONFIG.contains(&name);
        let config = config && !rel.contains('/');
        (config || rel.starts_with("android/")).then_some(ReloadKind::Full)
    }

    /// Nothing is compiled for a preview: no JDK, no `android` folder.
    fn validate_preview(&self, ctx: &AdapterContext) -> Vec<Issue> {
        self.needs_node(ctx)
    }

    fn preview(
        &self,
        ctx: &AdapterContext,
        host: Arc<dyn PreviewHost>,
        sink: Sink,
    ) -> Result<Box<dyn RunningApp>, AdapterError> {
        preview::start(*self, ctx, host, &sink)
    }

    fn serve(
        &self,
        ctx: &AdapterContext,
        sink: Sink,
    ) -> Result<Box<dyn tumr_adapter::Served>, AdapterError> {
        let root = &ctx.project;
        if !dependencies_installed(root) {
            let pm = package_manager(root);
            run_tool(ctx, pm, &[pm, "install"], &sink)?;
        }
        let m = start_metro(ctx, mode(root), false, &sink)?;
        let served = Box::new(MetroServed {
            ctx: ctx.clone(),
            name: m.name,
            port: m.port,
        });
        wait_for_metro(ctx, m.port, &sink);
        if !metro_ready(m.port) {
            let text = std::fs::read_to_string(&m.log).unwrap_or_default();
            tumr_adapter::Served::stop(served);
            return Err(AdapterError::Failed(format!(
                "Metro did not start: {}",
                why_ended(&text)
            )));
        }
        Ok(served)
    }

    fn build_release(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<Vec<PathBuf>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let root = &ctx.project;
        if !root.join("android").is_dir() {
            return Err(AdapterError::Missing(
                "the project has no android folder (fix: run `npx expo prebuild --platform android` once; TUMR never runs prebuild by itself)".into(),
            ));
        }
        if !dependencies_installed(root) {
            let pm = package_manager(root);
            run_tool(ctx, pm, &[pm, "install"], sink)?;
        }
        let (g, sink, _) = android_side(ctx, sink);
        let module = tumr_adapter_gradle::choose_module(&g)?.0;
        tumr_adapter_gradle::build_release(&g, &module, &sink)
    }

    fn test(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<tumr_adapter::testing::Tested, AdapterError> {
        let pm = package_manager(&ctx.project);
        if !dependencies_installed(&ctx.project) {
            run_tool(ctx, pm, &[pm, "install"], sink)?;
        }
        tumr_adapter::testing::run_script(ctx, env_for(ctx), pm, sink)
    }

    fn start(&self, ctx: &AdapterContext, sink: Sink) -> Result<Box<dyn RunningApp>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let root = &ctx.project;
        if !dependencies_installed(root) {
            let pm = package_manager(root);
            run_tool(ctx, pm, &[pm, "install"], &sink)?;
        }
        let mode = mode(root);
        if mode == Mode::ExpoGo {
            expo_go_checks(ctx, &sink)?;
        }
        // TB-44: once per run, with the fix; the project itself stays as it is
        if !uses_expo(root) {
            if let Some(p) = bundler::state_lost_at_save(root) {
                sink(Event::Problem(p));
            }
        }
        let mut metro = start_metro(ctx, mode, true, &sink)?;
        // a failed build or start ends Metro and its adb reverse, so the next run can start
        // them again (USB-204: seen as "metro:… is already running" after a failed build)
        let package = match mode {
            // Expo CLI opens Expo Go itself (`--android`); it is installed only with consent
            Mode::ExpoGo => EXPO_GO.to_string(),
            Mode::Native => match native_build(ctx, metro.port, &sink) {
                Ok(p) => p,
                Err(e) => {
                    end_metro(ctx, &metro);
                    return Err(e);
                }
            },
        };
        if let Err(e) = wait_ready(ctx, &mut metro, &package, mode == Mode::Native, &sink) {
            end_metro(ctx, &metro);
            return Err(e);
        }
        if mode == Mode::ExpoGo {
            sink(Event::AppStarted {
                package: package.clone(),
                pid: tumr_device::app::pid(ctx.device.adb.port, &ctx.device.serial, &package),
            });
        }
        Ok(Box::new(RnApp {
            ctx: ctx.clone(),
            mode,
            package,
            metro: Some(metro),
        }))
    }
}

/// USB-205: Expo Go on a phone. TUMR installs Expo Go only on its own emulators; on a phone the
/// owner installs it (Google Play), so nothing lands on a phone without the owner's consent. A
/// project that needs a dev build (`expo-dev-client`) is told why and how; TUMR never runs
/// `expo prebuild` by itself.
fn expo_go_checks(ctx: &AdapterContext, sink: &Sink) -> Result<(), AdapterError> {
    let p = package_json(&ctx.project);
    let deps: Vec<String> = ["dependencies", "devDependencies"]
        .iter()
        .filter_map(|k| p[k].as_object())
        .flat_map(|o| o.keys().cloned())
        .collect();
    if deps.iter().any(|d| d == "expo-dev-client") {
        return Err(AdapterError::Missing(
            "this project uses expo-dev-client, so it needs a dev build, not Expo Go (fix: run `npx expo prebuild --platform android` once to create the android folder, then run again; TUMR never runs prebuild by itself)".into(),
        ));
    }
    // native modules Expo Go does not contain make the app fail when it loads
    let unknown: Vec<&String> = deps
        .iter()
        .filter(|d| {
            (d.starts_with("react-native-") || d.starts_with("@react-native-"))
                && !EXPO_GO_MODULES.contains(&d.as_str())
        })
        .collect();
    if !unknown.is_empty() {
        sink(Event::Log {
            line: format!(
                "note: {} may contain native code that Expo Go does not have; if the app shows \"Native module … not found\", the project needs a dev build (`npx expo prebuild --platform android`)",
                unknown.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ),
        });
    }
    let phone = tumr_device::device_model::kind_of(&ctx.device.serial, None)
        != tumr_device::device_model::DeviceKind::Emulator;
    if phone && !tumr_device::app::is_installed(ctx.device.adb.port, &ctx.device.serial, EXPO_GO) {
        return Err(AdapterError::Missing(
            "Expo Go is not installed on the phone (fix: install \"Expo Go\" from Google Play on the phone, then run again; TUMR does not install apps on your phone by itself)".into(),
        ));
    }
    Ok(())
}

/// Native modules that Expo Go contains (the common ones; others need a dev build).
const EXPO_GO_MODULES: &[&str] = &[
    "react-native-reanimated",
    "react-native-gesture-handler",
    "react-native-screens",
    "react-native-safe-area-context",
    "react-native-svg",
    "react-native-webview",
    "react-native-maps",
    "react-native-pager-view",
    "react-native-worklets",
    "@react-native-async-storage/async-storage",
    "@react-native-community/datetimepicker",
    "@react-native-community/slider",
    "@react-native-community/netinfo",
    "@react-native-picker/picker",
    "@react-native-masked-view/masked-view",
    "react-native-web",
];

#[derive(Debug)]
struct RnApp {
    ctx: AdapterContext,
    mode: Mode,
    package: String,
    metro: Option<Metro>,
}

impl RnApp {
    fn metro_running(&self) -> bool {
        self.metro
            .as_ref()
            .is_some_and(|m| self.ctx.supervisor.is_running(&m.name))
    }

    fn stop_metro(&mut self) {
        if let Some(m) = self.metro.take() {
            end_metro(&self.ctx, &m);
        }
    }
}

impl RunningApp for RnApp {
    fn package(&self) -> &str {
        &self.package
    }

    /// USB-204: `adb reverse` lives in the device's adb connection and is gone after an unplug,
    /// reboot or adb restart: set it again so the app reaches Metro.
    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        let Some(port) = self.metro.as_ref().map(|m| m.port) else {
            return Ok(());
        };
        adb(
            &self.ctx,
            &["reverse", &format!("tcp:{port}"), &format!("tcp:{port}")],
        )?;
        sink(Event::Log {
            line: format!("the device is back: adb reverse tcp:{port} restored (Metro)"),
        });
        // the app's connection to Metro (Fast Refresh) does not come back by itself after a
        // drop (seen on a phone): restart the JavaScript so it connects again
        self.reload(ReloadKind::Restart, sink).map(|_| ())
    }

    fn bundler_port(&self) -> Option<u16> {
        self.metro.as_ref().map(|m| m.port)
    }

    fn check_saved(&mut self, files: &[String], sink: &Sink) {
        let Some(port) = self.metro.as_ref().map(|m| m.port) else {
            return;
        };
        let mut good = true;
        for f in files {
            if let Some(p) = saved::error_in(port, f, &self.ctx.project) {
                sink(Event::Problem(p));
                good = false;
            }
        }
        if good {
            logged::clear_late_screen(&self.ctx, port, &self.package, files, sink);
        }
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        match kind {
            ReloadKind::Hot => {
                // Fast Refresh: Metro already applied saved files; report what it did since
                let mut seen = None;
                if let Some(m) = self.metro.as_mut() {
                    let mut problems = Vec::new();
                    seen = pump(m, &self.ctx.project, sink, &mut problems);
                    if seen == Some(false) {
                        return Err(AdapterError::BuildFailed {
                            summary: "Metro could not bundle the change".into(),
                            problems,
                        });
                    }
                }
                if !self.metro_running() {
                    return Err(AdapterError::Failed("Metro is not running".into()));
                }
                // UX-AUDIT-01 C-20: say what Metro showed, not a bare "reloaded in 0 ms" (a phase,
                // so `tumr reload` prints it)
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: if seen == Some(true) {
                        "Fast Refresh: Metro bundled the saved change and sent it to the app".into()
                    } else {
                        "Fast Refresh: Metro reported no new bundle since the last check. If the screen did not change, run `tumr reload restart` (reloads the JavaScript) or `tumr reload full`".into()
                    },
                });
            }
            ReloadKind::Restart => {
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: "reload the JS bundle".into(),
                });
                // restart the app: it loads a fresh bundle from Metro (`R R` key presses are
                // not reliable: Expo Go ignores them)
                let (port, serial) = (self.ctx.device.adb.port, self.ctx.device.serial.clone());
                let _ = tumr_device::app::force_stop(port, &serial, &self.package);
                let mport = self.metro.as_ref().map_or(8081, |m| m.port);
                match self.mode {
                    Mode::ExpoGo => {
                        tumr_device::adb::shell(port, &serial, &open_expo_go(mport))
                            .map_err(|e| AdapterError::Failed(e.to_string()))?;
                    }
                    Mode::Native => open_app(&self.ctx, &self.package, mport)?,
                }
                let pkg = self.package.clone();
                let mut m = self
                    .metro
                    .take()
                    .ok_or_else(|| AdapterError::Failed("Metro is not running".into()))?;
                let r = wait_ready(&self.ctx, &mut m, &pkg, self.mode == Mode::Native, sink);
                self.metro = Some(m);
                r?;
            }
            ReloadKind::Full => {
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: "restart Metro and the app".into(),
                });
                let _ = tumr_device::app::force_stop(
                    self.ctx.device.adb.port,
                    &self.ctx.device.serial,
                    &self.package,
                );
                self.stop_metro();
                let mut m = start_metro(&self.ctx, self.mode, true, sink)?;
                if self.mode == Mode::Native {
                    // UX-AUDIT-01 C-18: keep the Metro just started when the build fails, so the
                    // next reload stops and restarts it instead of failing with "already running"
                    // (which then replaced the build error in Problems)
                    match native_build(&self.ctx, m.port, sink) {
                        Ok(p) => self.package = p,
                        Err(e) => {
                            self.metro = Some(m);
                            return Err(e);
                        }
                    }
                }
                let pkg = self.package.clone();
                let ready = wait_ready(&self.ctx, &mut m, &pkg, self.mode == Mode::Native, sink);
                self.metro = Some(m);
                ready?;
            }
        }
        let took = start.elapsed();
        sink(Event::Reloaded {
            kind,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn is_alive(&mut self) -> bool {
        self.metro_running()
            && tumr_device::app::pid(
                self.ctx.device.adb.port,
                &self.ctx.device.serial,
                &self.package,
            )
            .is_some()
    }

    fn stop(mut self: Box<Self>) {
        let _ = tumr_device::app::force_stop(
            self.ctx.device.adb.port,
            &self.ctx.device.serial,
            &self.package,
        );
        self.stop_metro();
    }
}

/// A runtime problem without a location still counts as a problem.
#[must_use]
pub fn runtime_problem(message: &str) -> Problem {
    Problem {
        severity: Severity::Error,
        message: message.to_string(),
        file: None,
        line: None,
        column: None,
        source: "react-native".into(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_port_the_phone_uses_itself_is_told_from_other_errors() {
        // as adb said it for a phone on the cable and on the network at once (MATE-163)
        let said = "adb reverse tcp:8081 tcp:8081: adb.exe: error: cannot bind listener: Address already in use";
        assert!(taken_there(&AdapterError::Failed(said.into())));
        let gone = "adb reverse tcp:8081 tcp:8081: adb.exe: device offline";
        assert!(!taken_there(&AdapterError::Failed(gone.into())));
    }

    #[test]
    fn a_bundle_in_progress_is_not_done() {
        assert!(!bundled(" BUNDLE  ./index.js ░░░░░░░░░░░░░░░░ 0% (0/1)"));
        assert!(!bundled(
            " BUNDLE  ./index.js ▓▓▓▓▓▓▓░░░░░░░░░ 43.1% (420/873)"
        ));
        assert!(bundled(
            " BUNDLE  ./index.js ▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓▓ 100.0% (873/873)"
        ));
        assert!(bundled(" BUNDLE  ./index.js "));
        assert!(bundled("Android Bundled 45ms index.ts (1 module)"));
    }

    #[test]
    fn the_debug_host_is_merged_into_the_apps_preferences() {
        // TB-42: other settings of the app stay; an old value is replaced
        let fresh = super::with_debug_host("", "localhost:8081");
        assert!(fresh.contains("<string name=\"debug_http_host\">localhost:8081</string>"));
        assert!(fresh.contains("<map>") && fresh.contains("</map>"));
        let mine = "<?xml version='1.0' encoding='utf-8' standalone='yes' ?>\n<map>\n    <boolean name=\"dark\" value=\"true\" />\n</map>\n";
        let merged = super::with_debug_host(mine, "localhost:8081");
        assert!(
            merged.contains("<boolean name=\"dark\" value=\"true\" />"),
            "{merged}"
        );
        assert!(merged.contains("localhost:8081"));
        let again = super::with_debug_host(&merged, "localhost:8090");
        assert_eq!(again.matches("debug_http_host").count(), 1, "{again}");
        assert!(again.contains("localhost:8090") && !again.contains("localhost:8081"));
        assert_eq!(super::base64_encode(b"hello!?"), "aGVsbG8hPw==");
    }

    use super::*;

    fn expo_dev_build(tag: &str, manifest: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("tumr-rn-devclient-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("android/app/src/main")).unwrap();
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"expo":"~58.1.0","expo-dev-client":"~58.0.22"}}"#,
        )
        .unwrap();
        std::fs::write(d.join("android/app/src/main/AndroidManifest.xml"), manifest).unwrap();
        d
    }

    #[test]
    fn the_reason_metro_ended_is_found() {
        let node = "Starting project at D:\\p\nError: Cannot find module 'react-native-svg-transformer/expo'\nRequire stack:\n- D:\\p\\metro.config.js\n    at wrapModuleLoad (node:internal/modules/cjs/loader:255:19)\n";
        assert_eq!(
            why_ended(node),
            "Error: Cannot find module 'react-native-svg-transformer/expo'"
        );
        let expo = "Starting Metro Bundler\nCommandError: It looks like you're using TypeScript but don't have the required\ndependencies installed.\n\nInstall @types/react by running:\n\nnpx expo install @types/react\n\nIf not, remove the files from your\nproject\n";
        assert!(why_ended(expo).contains("npx expo install @types/react"));
        assert_eq!(why_ended("one\ntwo\n"), "one two");
    }

    #[test]
    fn a_quiet_metro_gives_up_after_three_minutes() {
        // EXPO-011: the wait for an app that never asks Metro for its bundle has an end
        assert!(!idle_too_long(Duration::from_secs(60)));
        assert!(!idle_too_long(LOAD_IDLE));
        assert!(idle_too_long(LOAD_IDLE + Duration::from_secs(1)));
        assert!(LOAD_IDLE < SLOW);
    }

    #[test]
    fn expo_dev_build_opens_with_its_development_link() {
        let d = expo_dev_build(
            "ok",
            r#"<intent-filter><data android:scheme="https"/><data android:scheme="exp+sample-calculator-expo"/></intent-filter>"#,
        );
        let scheme = dev_client_scheme(&d).unwrap();
        assert_eq!(scheme, "exp+sample-calculator-expo");
        assert_eq!(
            open_dev_client_cmd(&scheme, 8083, "com.tumr.calculator.expo"),
            "am start -a android.intent.action.VIEW -d 'exp+sample-calculator-expo://expo-development-client/?url=http%3A%2F%2F127.0.0.1%3A8083&disableOnboarding=1' --ez EXDevMenuDisableAutoLaunch true com.tumr.calculator.expo"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn no_dev_client_link_for_bare_react_native_or_odd_schemes() {
        // a scheme with characters a shell could misread is not used
        let d = expo_dev_build("odd", r#"<data android:scheme="exp+a'b;rm"/>"#);
        assert_eq!(dev_client_scheme(&d), None);
        let _ = std::fs::remove_dir_all(&d);
        // bare React Native: no expo dependency, plain launch
        let d = expo_dev_build("bare", r#"<data android:scheme="exp+x"/>"#);
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"react-native":"0.88.1"}}"#,
        )
        .unwrap();
        assert_eq!(dev_client_scheme(&d), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn metro_is_ready_only_when_it_says_so() {
        use std::io::{Read as _, Write as _};
        let serve = |reply: &'static str| {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = l.local_addr().unwrap().port();
            std::thread::spawn(move || {
                if let Ok((mut s, _)) = l.accept() {
                    let mut buf = [0u8; 256];
                    let _ = s.read(&mut buf);
                    let _ = s.write_all(reply.as_bytes());
                }
            });
            port
        };
        assert!(metro_ready(serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 23\r\n\r\npackager-status:running"
        )));
        assert!(!metro_ready(serve("HTTP/1.1 404 Not Found\r\n\r\nnope")));
        let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = closed.local_addr().unwrap().port();
        drop(closed);
        assert!(!metro_ready(port), "nothing listens");
    }

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("tumr-rn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn modes_and_package_managers() {
        let d = tmp("mode");
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"expo":"~58.0.25","react-native":"0.88.1"}}"#,
        )
        .unwrap();
        assert_eq!(mode(&d), Mode::ExpoGo);
        assert_eq!(package_manager(&d), "npm");
        std::fs::write(d.join("yarn.lock"), "").unwrap();
        assert_eq!(package_manager(&d), "yarn");
        std::fs::create_dir_all(d.join("android")).unwrap();
        assert_eq!(mode(&d), Mode::Native, "Expo with android = dev build");
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"react-native":"0.88.1"}}"#,
        )
        .unwrap();
        assert!(!uses_expo(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn partial_node_modules_is_not_installed() {
        let d = tmp("deps");
        std::fs::write(d.join("package.json"), "{}").unwrap();
        assert!(!dependencies_installed(&d));
        std::fs::create_dir_all(d.join("node_modules").join("react-native")).unwrap();
        assert!(!dependencies_installed(&d), "interrupted npm install");
        std::fs::write(d.join("node_modules").join(".package-lock.json"), "{}").unwrap();
        assert!(dependencies_installed(&d));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn metro_is_localhost_only() {
        let d = tmp("args");
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"expo":"~58.0.25"}}"#,
        )
        .unwrap();
        let go = metro_args(&d, Mode::ExpoGo, 8081, true).join(" ");
        assert_eq!(
            go,
            "/d /c npx expo start --localhost --port 8081 --go --android"
        );
        let dev = metro_args(&d, Mode::Native, 8082, false).join(" ");
        assert!(dev.ends_with("--localhost --port 8082 --dev-client"));
        std::fs::write(
            d.join("package.json"),
            r#"{"dependencies":{"react-native":"0.88.1"}}"#,
        )
        .unwrap();
        let bare = metro_args(&d, Mode::Native, 8081, false).join(" ");
        assert!(bare.contains("react-native start --host 127.0.0.1 --port 8081"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn change_kinds() {
        let r = ReactNative;
        assert_eq!(r.change_kind("App.js"), None, "Fast Refresh");
        assert_eq!(r.change_kind("src/screens/Home.tsx"), None);
        assert_eq!(r.change_kind("package.json"), Some(ReloadKind::Full));
        assert_eq!(r.change_kind("babel.config.cjs"), Some(ReloadKind::Full));
        assert_eq!(r.change_kind("src/metro.config.js"), None);
        assert_eq!(
            r.change_kind("android/app/src/main/AndroidManifest.xml"),
            Some(ReloadKind::Full)
        );
        assert_eq!(r.change_kind("node_modules/x/package.json"), None);
    }

    #[test]
    fn expo_go_intent() {
        assert_eq!(
            open_expo_go(8081),
            "am start -a android.intent.action.VIEW -d exp://127.0.0.1:8081 host.exp.exponent"
        );
    }

    #[test]
    fn bundle_lines() {
        assert!(bundled("Android Bundled 812ms index.js (650 modules)"));
        assert!(bundled("BUNDLE  ./index.js"));
        assert!(!bundled(
            "Android Bundling failed 120ms index.js (1 module)"
        ));
        assert!(bundling_failed(
            "Android Bundling failed 120ms index.js (1 module)"
        ));
    }

    #[test]
    fn static_contract() {
        assert_eq!(
            tumr_adapter::contract::check_static(&ReactNative),
            Vec::<String>::new()
        );
        assert_eq!(runtime_problem("x").source, "react-native");
    }
}

#[cfg(test)]
mod c14_tests {
    use super::rebase_android_path;
    use std::path::Path;

    #[test]
    fn gradle_paths_are_rebased_from_android() {
        let a = Path::new(r"C:\p\android");
        let f = "app/src/main/java/com/x/MainActivity.kt";
        assert_eq!(
            rebase_android_path(f, a, false),
            "android/app/src/main/java/com/x/MainActivity.kt"
        );
        let expo = rebase_android_path(f, a, true);
        assert!(expo.starts_with(r"C:\p\android"), "{expo}");
        assert_eq!(rebase_android_path(r"C:\q\x.kt", a, false), r"C:\q\x.kt");
    }
}
