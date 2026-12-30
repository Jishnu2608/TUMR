//! Web app adapter (WEB-MOBILE-01): a web app shown in the device's Chrome, in the phone
//! preview, never a desktop browser.
//!
//! | Step | What happens |
//! |---|---|
//! | Serve | The project's `dev` / `start` script (Vite, Next.js, Create React App, any Node server) with the port set, or the built-in static server for a plain HTML folder; 127.0.0.1 only |
//! | Reach | `adb reverse tcp:<port>`: the device opens `http://localhost:<port>/` |
//! | Open | Chrome (`com.android.chrome`) opens the page in one reused tab |
//! | Watch | Chrome DevTools through adb's own transport (`localabstract:chrome_devtools_remote`, no local port): uncaught errors, `console.error` and failed requests become problems with file and line (source maps when the dev server serves them) |
//!
//! Reloads: frameworks with their own hot module replacement (Vite, Next.js, ...) apply saved
//! files themselves (`hot` only confirms it); otherwise a saved file reloads the page through
//! DevTools. `restart` reloads the page; `full` restarts the dev server. A changed
//! `package.json` restarts the dev server.
//!
//! Privacy: Chrome is the user's own browser. Only the run's tab is watched; screenshots and the
//! UI tree for agents need the run's tab to be the visible one ([`RunningApp::shows_run_content`]).
//!
//! The phone is not changed: no settings, no installs. On an emulator only, Chrome's
//! first-run screens are skipped with its command-line file (`/data/local/tmp/chrome-command-line`,
//! read by Chrome on emulator images), removed again when the run stops.
//!
//! TB-26: Chrome's own dialogs (for example "Chrome notifications make things easier") can
//! cover the page. On TUMR's emulator Chrome may post notifications, so it never asks; on any
//! device the run looks for a Chrome dialog after the page opens and names it. TUMR never
//! answers such a dialog on a phone.

#![allow(clippy::doc_markdown)] // "DevTools" is Chrome's name, not code

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use tumr_adapter::problems::{parse_line, LogFollower};
use tumr_adapter::{
    Adapter, AdapterContext, AdapterError, Capabilities, Event, Framework, Issue, Phase,
    PreviewHost, Problem, ReloadKind, RunningApp, Severity, Sink,
};
use tumr_supervisor::{ProcessSpec, RunState};

pub mod cdp;
mod preview;
pub use preview::demo;
pub mod server;
pub mod sourcemap;

/// Chrome's package.
pub const CHROME: &str = "com.android.chrome";
/// Chrome's command-line file (read on emulator images and other debuggable builds).
const CHROME_FLAGS_FILE: &str = "/data/local/tmp/chrome-command-line";
/// The emulator only: Chrome skips its first-run screens (the file is removed on stop) and
/// may post notifications, so it never asks over the page (TB-26).
fn prepare_emulator_chrome(dev: &AdbTarget) {
    // skip Chrome's first-run screens (emulator only; the file is removed on stop)
    let _ = dev.shell(&format!(
        "echo '_ --disable-fre --no-default-browser-check --no-first-run' > {CHROME_FLAGS_FILE}"
    ));
    // TB-26: Chrome may post notifications on TUMR's emulator, so it never asks over the page
    // tumr-guard: allow — emulator only (`dev.emulator()`); phones are never changed
    let _ = dev.shell(&format!(
        "pm grant {CHROME} android.permission.POST_NOTIFICATIONS"
    ));
    let _ = tumr_device::app::force_stop(dev.port, &dev.serial, CHROME);
}

/// TB-26: the view of every Chrome dialog (app-modal and tab-modal).
const CHROME_DIALOG_ID: &str = "com.android.chrome:id/modal_dialog_view";

/// TB-26: the title of a Chrome dialog over the page, if the screen shows one.
#[must_use]
pub fn chrome_dialog(nodes: &[tumr_device::ui::UiNode]) -> Option<String> {
    let at = nodes.iter().position(|n| n.id == CHROME_DIALOG_ID)?;
    Some(
        nodes[at..]
            .iter()
            .find(|n| n.package == CHROME && !n.text.trim().is_empty())
            .map_or_else(|| "a Chrome dialog".into(), |n| n.text.trim().to_string()),
    )
}

/// TB-26: the problem that names a Chrome dialog covering the page.
fn dialog_problem(title: &str, emulator: bool) -> Problem {
    let how = if emulator {
        "answer it in the preview"
    } else {
        "answer it on the phone (TUMR never answers Chrome's dialogs on a phone)"
    };
    Problem {
        severity: Severity::Warning,
        message: format!(
            "Chrome shows its own dialog over the page: \"{title}\". The app is behind it; {how}"
        ),
        file: None,
        line: None,
        column: None,
        source: "chrome".into(),
    }
}

/// TB-26: looks for a Chrome dialog right after the page opens, then every 3 seconds for 30
/// seconds, all in the background: a fresh Chrome asks about 15 seconds after it starts, and the
/// screen cannot be read while the page still loads (OPT-102: that first look took 5 to 8 seconds
/// of every run). Reported once, as a problem of the run.
fn watch_for_dialog(dev: &AdbTarget, sink: &Sink) {
    let look = |port: u16, serial: &str| {
        tumr_device::ui::dump(port, serial)
            .ok()
            .and_then(|n| chrome_dialog(&n))
    };
    let emulator = dev.emulator();
    let (port, serial, sink) = (dev.port, dev.serial.clone(), sink.clone());
    std::thread::spawn(move || {
        for i in 0..11 {
            if i > 0 {
                std::thread::sleep(Duration::from_secs(3));
            }
            if let Some(t) = look(port, &serial) {
                sink(Event::Problem(dialog_problem(&t, emulator)));
                return;
            }
        }
    });
}
/// Longest wait for a dependency install or a dev server's first start.
pub const SLOW: Duration = Duration::from_secs(20 * 60);

#[derive(Debug, Default, Clone, Copy)]
pub struct Web;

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

/// Dependencies are fully installed (the package manager's completion marker exists).
#[must_use]
pub fn dependencies_installed(root: &Path) -> bool {
    let nm = root.join("node_modules");
    nm.is_dir()
        && match package_manager(root) {
            "pnpm" => nm.join(".modules.yaml").is_file(),
            "yarn" => nm.join(".yarn-state.yml").is_file() || nm.join(".yarn-integrity").is_file(),
            "npm" => nm.join(".package-lock.json").is_file(),
            _ => true,
        }
}

/// Folders web tools write while they run; changes there are not the user's edits.
const OUTPUT_DIRS: &[&str] = &[
    ".next",
    "dist",
    ".vite",
    ".svelte-kit",
    ".astro",
    ".nuxt",
    ".output",
    ".angular",
    ".parcel-cache",
    ".turbo",
    "coverage",
    "out",
];

/// The `am start` that opens `url` in Chrome, reusing the run's tab.
#[must_use]
pub fn open_command(url: &str) -> String {
    format!(
        "am start -a android.intent.action.VIEW -d '{url}' --es com.android.browser.application_id tumr --ez create_new_tab false {CHROME}"
    )
}

fn env_for(ctx: &AdapterContext, port: u16) -> std::collections::HashMap<String, String> {
    let mut env = ctx.env.clone();
    env.remove("CI"); // watch mode and hot reload stay on
    env.insert("PORT".into(), port.to_string());
    env.insert("HOST".into(), "127.0.0.1".into());
    // never a desktop browser (Create React App and others open one by default)
    env.insert("BROWSER".into(), "none".into());
    env.insert("NEXT_TELEMETRY_DISABLED".into(), "1".into());
    env.insert("ASTRO_TELEMETRY_DISABLED".into(), "1".into());
    env.insert("NUXT_TELEMETRY_DISABLED".into(), "1".into());
    env
}

fn adb(ctx: &AdbTarget, args: &[&str]) -> Result<String, AdapterError> {
    let out = std::process::Command::new(&ctx.exe)
        .args(["-P", &ctx.port.to_string(), "-s", &ctx.serial])
        .args(args)
        .envs(&ctx.env)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| AdapterError::Failed(format!("adb: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(AdapterError::Failed(format!(
            "adb {} failed: {}",
            args.first().copied().unwrap_or(""),
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

/// What the run needs to reach the device again.
#[derive(Debug, Clone)]
struct AdbTarget {
    exe: std::path::PathBuf,
    port: u16,
    serial: String,
    env: std::collections::HashMap<String, String>,
}

impl AdbTarget {
    fn shell(&self, cmd: &str) -> Result<String, AdapterError> {
        tumr_device::adb::shell(self.port, &self.serial, cmd)
            .map_err(|e| AdapterError::Failed(e.to_string()))
    }

    fn emulator(&self) -> bool {
        self.serial.starts_with("emulator-")
    }
}

/// MATE-083: the project's port, the same at every start: for a browser another port is another
/// address, with empty storage. Kept in `file`; another one only while a program holds it.
fn own_port(file: &Path, root: &Path, sink: &Sink) -> Result<u16, AdapterError> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = TURN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut known: std::collections::BTreeMap<String, u16> = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    // Windows does not tell upper from lower case
    let key = root.display().to_string().to_lowercase();
    if let Some(p) = known.get(&key) {
        // the server of the run before may need a moment to end
        for _ in 0..10 {
            if tumr_supervisor::ports::bindable(*p) {
                return Ok(*p);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let other = free_port(PORTS, "web app")?;
        sink(Event::Log {
            line: format!(
                "port {p} of this project is in use by another program; port {other} this time, where the page finds its saved data (localStorage and the like) empty"
            ),
        });
        return Ok(other);
    }
    // first those that no project has
    let port = PORTS
        .filter(|p| !known.values().any(|k| k == p))
        .find(|p| tumr_supervisor::ports::bindable(*p))
        .map_or_else(|| free_port(PORTS, "web app"), Ok)?;
    known.insert(key, port);
    let _ = std::fs::write(
        file,
        serde_json::to_string_pretty(&known).unwrap_or_default(),
    );
    Ok(port)
}

const PORTS: std::ops::RangeInclusive<u16> = 8200..=8999;

fn free_port(range: std::ops::RangeInclusive<u16>, what: &str) -> Result<u16, AdapterError> {
    range
        .clone()
        .find(|&p| tumr_supervisor::ports::bindable(p))
        .ok_or_else(|| {
            AdapterError::Failed(format!(
                "no free port for the {what} in {}..{}",
                range.start(),
                range.end()
            ))
        })
}

fn port_open(port: u16) -> bool {
    std::net::TcpStream::connect_timeout(
        &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
        Duration::from_millis(300),
    )
    .is_ok()
}

/// Runs a one-shot tool (dependency install) in the run's group; waits for it.
fn run_tool(
    ctx: &AdapterContext,
    pm: &str,
    args: &[&str],
    sink: &Sink,
) -> Result<(), AdapterError> {
    let what = args.join("-");
    let shown = args.join(" ");
    let pname = format!("{pm}-{what}:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("{pm}-{what}-{}.log", ctx.group.replace(':', "-")));
    let mut spec = ProcessSpec::new(&pname, "cmd.exe", &log)
        .args(["/d", "/c", pm].iter().chain(args).copied());
    spec.env = env_for(ctx, 0);
    spec.cwd = Some(ctx.project.clone());
    spec.group = Some(ctx.group.clone());
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!("{pm} {shown}"),
    });
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start {pm} {shown}: {e}")))?;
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
            return Err(AdapterError::BuildFailed {
                summary: format!("`{pm} {shown}` failed ({code:?}): {}", tail(&log, 8)),
                problems: Vec::new(),
            });
        }
        if start.elapsed() > SLOW {
            ctx.supervisor.stop(&pname);
            return Err(AdapterError::Failed(format!(
                "`{pm} {shown}` did not finish"
            )));
        }
        let _ = ctx.supervisor.wait_exit(&pname, Duration::from_millis(300));
    }
}

fn tail(log: &Path, n: usize) -> String {
    let text = std::fs::read_to_string(log).unwrap_or_default();
    let lines: Vec<String> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(server::strip_ansi)
        .collect();
    lines[lines.len().saturating_sub(n)..].join(" | ")
}

/// The dev server process and the thread that turns its output into events.
#[derive(Debug)]
struct DevServer {
    name: String,
    stop: Arc<AtomicBool>,
    reader: Option<JoinHandle<()>>,
}

impl DevServer {
    fn stop(mut self, sup: &tumr_supervisor::Supervisor) {
        sup.stop(&self.name);
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.reader.take() {
            let _ = h.join();
        }
    }
}

#[derive(Debug)]
enum Serving {
    Static(server::StaticServer),
    Script(DevServer),
}

/// Installs missing dependencies and starts the project's server (its own dev server, or TUMR's
/// file server for a static folder); returns it, its port, and whether it updates the page itself.
fn start_serving(ctx: &AdapterContext, sink: &Sink) -> Result<(Serving, u16, bool), AdapterError> {
    let root = &ctx.project;
    if server::has_dependencies(root) && !dependencies_installed(root) {
        run_tool(ctx, package_manager(root), &["install"], sink)?;
    }
    let port = own_port(&ctx.log_dir.with_file_name("web-ports.json"), root, sink)?;
    let kind = server::kind(root, port);
    let (serving, listen) = match &kind {
        server::Kind::Static => {
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!("serving {} on localhost:{port}", root.display()),
            });
            let s = server::StaticServer::start(root, port)
                .map_err(|e| AdapterError::Failed(format!("cannot serve the folder: {e}")))?;
            (Serving::Static(s), port)
        }
        server::Kind::Script { .. } => {
            let (d, p) = start_dev_server(ctx, &kind, port, sink)?;
            (Serving::Script(d), p)
        }
    };
    let hmr = matches!(kind, server::Kind::Script { hmr: true, .. });
    Ok((serving, listen, hmr))
}

/// TB-11: the server alone, linked to the device; Chrome is not touched.
struct WebServed {
    dev: AdbTarget,
    port: u16,
    serving: Serving,
    supervisor: tumr_supervisor::Supervisor,
}

impl tumr_adapter::Served for WebServed {
    fn port(&self) -> u16 {
        self.port
    }

    fn alive(&self) -> bool {
        match &self.serving {
            Serving::Static(_) => true,
            Serving::Script(d) => self.supervisor.is_running(&d.name),
        }
    }

    fn link(&self) -> Result<(), AdapterError> {
        let p = format!("tcp:{}", self.port);
        adb(&self.dev, &["reverse", &p, &p]).map(|_| ())
    }

    fn stop(self: Box<Self>) {
        let this = *self;
        match this.serving {
            Serving::Script(d) => d.stop(&this.supervisor),
            Serving::Static(s) => drop(s),
        }
        let _ = adb(
            &this.dev,
            &["reverse", "--remove", &format!("tcp:{}", this.port)],
        );
    }
}

/// Starts the dev server on `port` and waits until it answers; returns the port it listens on.
fn start_dev_server(
    ctx: &AdapterContext,
    kind: &server::Kind,
    port: u16,
    sink: &Sink,
) -> Result<(DevServer, u16), AdapterError> {
    let server::Kind::Script { script, args, .. } = kind else {
        return Err(AdapterError::Failed("not a script project".into()));
    };
    let pm = package_manager(&ctx.project);
    let name = format!("web:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("web-{}.log", ctx.group.replace(':', "-")));
    let _ = std::fs::write(&log, b"");
    let mut spec =
        ProcessSpec::new(&name, "cmd.exe", &log).args(server::script_args(pm, script, args));
    spec.env = env_for(ctx, port);
    spec.cwd = Some(ctx.project.clone());
    // its own job (as Metro): stopping it ends the whole tree (cmd → npm → node)
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!("{pm} run {script} on localhost:{port}"),
    });
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start the dev server: {e}")))?;
    let stop = Arc::new(AtomicBool::new(false));
    let announced = Arc::new(std::sync::Mutex::new(None::<u16>));
    let reader = {
        let (st, ann, sink, root) = (
            stop.clone(),
            announced.clone(),
            sink.clone(),
            ctx.project.clone(),
        );
        let mut follower = LogFollower::from_end(&log);
        std::thread::spawn(move || {
            let mut seen = Vec::new();
            let mut server_error = None;
            while !st.load(Ordering::Relaxed) {
                for line in follower.new_lines() {
                    let clean = server::strip_ansi(&line);
                    if clean.trim().is_empty() {
                        continue;
                    }
                    if let Some(p) = server::announced_port(&clean) {
                        let mut a = ann
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        if a.is_none() {
                            *a = Some(p);
                        }
                    }
                    let from_server = server_error_line(&clean, &root, &mut server_error);
                    if let Some(p) = parse_line(&clean, &root).or(from_server) {
                        if !seen.contains(&p) {
                            sink(Event::Problem(p.clone()));
                            seen.push(p);
                            if seen.len() > 200 {
                                seen.remove(0);
                            }
                        }
                    }
                    sink(Event::Log { line: clean });
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        })
    };
    let dev = DevServer {
        name: name.clone(),
        stop,
        reader: Some(reader),
    };
    let start = Instant::now();
    loop {
        let listen = announced
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .unwrap_or(port);
        if port_open(listen) {
            return Ok((dev, listen));
        }
        if !ctx.supervisor.is_running(&name) {
            let why = tail(&log, 10);
            dev.stop(&ctx.supervisor);
            return Err(AdapterError::BuildFailed {
                summary: format!("the dev server stopped: {why}"),
                problems: Vec::new(),
            });
        }
        if start.elapsed() > SLOW {
            dev.stop(&ctx.supervisor);
            return Err(AdapterError::Failed(format!(
                "the dev server did not answer on localhost:{listen}; see {}",
                log.display()
            )));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// An error in code that runs on the dev server (Next.js): `⨯ ReferenceError: x is not defined`,
/// then its stack. `open`: the message until the first line of the stack in the project's own code.
fn server_error_line(line: &str, root: &Path, open: &mut Option<String>) -> Option<Problem> {
    // Next.js 16 also prints what the browser met, with the place in the project (TB-126)
    let line = line.trim_start();
    let line = line.strip_prefix("[browser] Uncaught ").map_or_else(
        || std::borrow::Cow::Borrowed(line),
        |m| std::borrow::Cow::Owned(format!("⨯ {m}")),
    );
    if let Some(m) = line.strip_prefix("⨯ ") {
        *open = m.contains("Error").then(|| m.trim().to_string());
        return None;
    }
    open.as_ref()?;
    let Some(at) = line.strip_prefix("at ") else {
        *open = None;
        return None;
    };
    let place = at
        .rsplit_once('(')
        .map_or(at, |(_, p)| p)
        .trim_end_matches(')');
    let mut parts = place.rsplitn(3, ':');
    let (column, row) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let file = parts.next()?.replace('\\', "/");
    let file = file.trim_start_matches("./");
    if file.contains("node_modules") || file.contains("..") || !root.join(file).is_file() {
        return None; // the next line may be the project's
    }
    Some(Problem {
        severity: Severity::Error,
        message: open.take()?,
        file: Some(file.to_string()),
        line: Some(row),
        column: Some(column),
        source: "web".into(),
    })
}

impl Adapter for Web {
    fn id(&self) -> &'static str {
        "web"
    }

    fn display_name(&self) -> &'static str {
        "Web app (Chrome on the device)"
    }

    fn frameworks(&self) -> &'static [Framework] {
        &[Framework::Web]
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            hot_reload: true,
            hot_restart: true,
            incremental_build: false,
            structured_build_events: false,
        }
    }

    fn validate(&self, ctx: &AdapterContext) -> Vec<Issue> {
        let root = &ctx.project;
        let mut v = Vec::new();
        let has_pj = root.join("package.json").is_file();
        if !has_pj && !root.join("index.html").is_file() {
            v.push(Issue {
                message: "no package.json and no index.html in the project folder".into(),
                fix: "open the web app's root folder".into(),
            });
        }
        if has_pj {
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
        }
        v
    }

    fn test(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<tumr_adapter::testing::Tested, AdapterError> {
        let pm = package_manager(&ctx.project);
        if server::has_dependencies(&ctx.project) && !dependencies_installed(&ctx.project) {
            run_tool(ctx, pm, &["install"], sink)?;
        }
        tumr_adapter::testing::run_script(ctx, env_for(ctx, 0), pm, sink)
    }

    fn start(&self, ctx: &AdapterContext, sink: Sink) -> Result<Box<dyn RunningApp>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let dev = AdbTarget {
            exe: ctx.device.adb.adb_exe.clone(),
            port: ctx.device.adb.port,
            serial: ctx.device.serial.clone(),
            env: ctx.device.adb.env.clone(),
        };
        let packages = dev.shell(&format!("pm list packages {CHROME}"))?;
        if !packages
            .lines()
            .any(|l| l.trim() == format!("package:{CHROME}"))
        {
            return Err(AdapterError::LaunchFailed(if dev.emulator() {
                "this emulator image has no Chrome app; web apps need an image with Chrome (Google APIs or Google Play)".into()
            } else {
                "Chrome is not installed on this phone; install it from Google Play, then run again"
                    .into()
            }));
        }
        let (serving, listen, hmr) = start_serving(ctx, &sink)?;
        let mut app = WebApp {
            dev,
            port: listen,
            serving: Some(serving),
            cdp: None,
            hmr,
            flags_written: false,
            supervisor: ctx.supervisor.clone(),
            project: ctx.project.clone(),
            ctx: ctx.clone(),
            sink: sink.clone(),
        };
        let url = app.url();
        sink(Event::Phase {
            phase: Phase::Launching,
            message: format!("opening {url} in Chrome"),
        });
        if let Err(e) = app.connect() {
            Box::new(app).stop();
            return Err(e);
        }
        if app.dev.emulator() {
            prepare_emulator_chrome(&app.dev);
            app.flags_written = true;
        }
        let opened = match app.dev.shell(&open_command(&url)) {
            Ok(said) => said,
            // TB-119: the dev server ran on, and no later run could start
            Err(e) => {
                Box::new(app).stop();
                return Err(e);
            }
        };
        if opened.contains("Error") {
            let why = opened
                .lines()
                .find(|l| l.contains("Error"))
                .unwrap_or("")
                .trim()
                .to_string();
            Box::new(app).stop();
            return Err(AdapterError::LaunchFailed(format!(
                "Chrome did not open the page: {why}"
            )));
        }
        app.cdp = Some(cdp::Cdp::start(
            &app.project,
            listen,
            cdp::DevTools {
                adb_port: app.dev.port,
                serial: app.dev.serial.clone(),
            },
            format!("http://localhost:{listen}"),
            sink.clone(),
        ));
        sink(Event::AppStarted {
            package: CHROME.into(),
            pid: tumr_device::app::pid(app.dev.port, &app.dev.serial, CHROME),
        });
        watch_for_dialog(&app.dev, &sink);
        Ok(Box::new(app))
    }

    fn serve(
        &self,
        ctx: &AdapterContext,
        sink: Sink,
    ) -> Result<Box<dyn tumr_adapter::Served>, AdapterError> {
        let (serving, port, _) = start_serving(ctx, &sink)?;
        let served = Box::new(WebServed {
            dev: AdbTarget {
                exe: ctx.device.adb.adb_exe.clone(),
                port: ctx.device.adb.port,
                serial: ctx.device.serial.clone(),
                env: ctx.device.adb.env.clone(),
            },
            port,
            serving,
            supervisor: ctx.supervisor.clone(),
        });
        if let Err(e) = tumr_adapter::Served::link(served.as_ref()) {
            tumr_adapter::Served::stop(served);
            return Err(e);
        }
        Ok(served)
    }

    /// The page opens in the host's own web view: no Chrome.
    fn preview(
        &self,
        ctx: &AdapterContext,
        host: Arc<dyn PreviewHost>,
        sink: Sink,
    ) -> Result<Box<dyn RunningApp>, AdapterError> {
        preview::start(*self, ctx, host, &sink)
    }

    fn change_kind(&self, rel: &str) -> Option<ReloadKind> {
        let rel = rel.replace('\\', "/");
        if rel.split('/').any(|s| OUTPUT_DIRS.contains(&s)) {
            return None;
        }
        let name = rel.rsplit('/').next().unwrap_or(&rel);
        if name == "package.json" {
            return Some(ReloadKind::Full);
        }
        if matches!(
            name,
            "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | "bun.lock" | "bun.lockb"
        ) {
            return None;
        }
        Some(ReloadKind::Hot)
    }
}

/// A web app running in the device's Chrome.
struct WebApp {
    dev: AdbTarget,
    port: u16,
    serving: Option<Serving>,
    cdp: Option<cdp::Cdp>,
    hmr: bool,
    flags_written: bool,
    supervisor: tumr_supervisor::Supervisor,
    project: std::path::PathBuf,
    ctx: AdapterContext,
    sink: Sink,
}

impl std::fmt::Debug for WebApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WebApp")
            .field("port", &self.port)
            .field("hmr", &self.hmr)
            .finish_non_exhaustive()
    }
}

impl WebApp {
    fn url(&self) -> String {
        format!("http://localhost:{}/", self.port)
    }

    /// `adb reverse` for the page (DevTools goes through adb's own transport, no port).
    fn connect(&mut self) -> Result<(), AdapterError> {
        let p = format!("tcp:{}", self.port);
        adb(&self.dev, &["reverse", &p, &p])?;
        Ok(())
    }

    fn reload_page(&self) -> Result<(), AdapterError> {
        match &self.cdp {
            Some(c) if c.connected() => {
                c.reload();
                Ok(())
            }
            _ => self.dev.shell(&open_command(&self.url())).map(|_| ()),
        }
    }
}

impl RunningApp for WebApp {
    fn package(&self) -> &str {
        CHROME
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        match kind {
            // the framework's hot module replacement applies saved files itself
            ReloadKind::Hot if self.hmr => {}
            ReloadKind::Hot | ReloadKind::Restart => self.reload_page()?,
            ReloadKind::Full => {
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: "restarting the dev server".into(),
                });
                if let Some(Serving::Script(d)) = self.serving.take() {
                    d.stop(&self.supervisor);
                    let kind = server::kind(&self.project, self.port);
                    let (d, p) = start_dev_server(&self.ctx, &kind, self.port, &self.sink)?;
                    self.serving = Some(Serving::Script(d));
                    if p != self.port {
                        self.port = p;
                        self.connect()?;
                    }
                }
                self.reload_page()?;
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
        let server = match &self.serving {
            Some(Serving::Static(_)) => true,
            Some(Serving::Script(d)) => self.supervisor.is_running(&d.name),
            None => false,
        };
        server && tumr_device::app::pid(self.dev.port, &self.dev.serial, CHROME).is_some()
    }

    fn device_back(&mut self, _sink: &Sink) -> Result<(), AdapterError> {
        self.connect()
    }

    fn page(&mut self) -> Option<tumr_adapter::Page> {
        self.cdp.as_ref()?.page()
    }

    fn shows_run_content(&mut self) -> Option<bool> {
        // Chrome holds the user's own tabs too: only the run's tab counts as the app
        Some(self.cdp.as_ref().is_some_and(cdp::Cdp::page_visible))
    }

    fn drawn(&mut self) -> Option<bool> {
        Some(self.cdp.as_ref().is_some_and(cdp::Cdp::page_drawn))
    }

    fn stop(mut self: Box<Self>) {
        if let Some(c) = self.cdp.take() {
            c.stop();
        }
        match self.serving.take() {
            Some(Serving::Script(d)) => d.stop(&self.supervisor),
            Some(Serving::Static(s)) => drop(s),
            None => {}
        }
        let _ = adb(
            &self.dev,
            &["reverse", "--remove", &format!("tcp:{}", self.port)],
        );
        if self.flags_written {
            let _ = self.dev.shell(&format!("rm -f {CHROME_FLAGS_FILE}"));
        }
        (self.sink)(Event::AppStopped {
            reason: "stopped".into(),
        });
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_project_keeps_its_port() {
        use std::path::Path;
        let file = std::env::temp_dir().join(format!("tumr-ports-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let quiet: super::Sink = std::sync::Arc::new(|_| {});
        let port = |p: &str| super::own_port(&file, Path::new(p), &quiet).unwrap();
        let (a, b) = (port("D:/work/a"), port("D:/work/b"));
        assert_ne!(a, b);
        assert_eq!((port("D:/work/A"), port("D:/work/b")), (a, b), "also later");
        // another program has it: a run goes on with another one, and the port stays the project's
        let held = std::net::TcpListener::bind(("127.0.0.1", a)).unwrap();
        assert_ne!(port("D:/work/a"), a);
        drop(held);
        assert_eq!(port("D:/work/a"), a);
        std::fs::write(&file, "{ damaged").unwrap();
        assert!(super::PORTS.contains(&port("D:/work/a")));
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn an_error_on_the_dev_server_is_placed_in_the_project() {
        let root = std::env::temp_dir().join(format!("tumr-next-{}", std::process::id()));
        std::fs::create_dir_all(root.join("app")).unwrap();
        std::fs::write(root.join("app/page.tsx"), "").unwrap();
        let mut open = None;
        let found: Vec<_> = [
            "✓ Compiled in 20ms",
            "    at Other (app\\page.tsx:1:1)",
            "⨯ ReferenceError: nothere is not defined",
            "    at next (node_modules\\next\\x.js:1:1)",
            "    at Home (app\\page.tsx:5:3)",
            "    at Again (app\\page.tsx:9:9)",
            "[browser] Uncaught ReferenceError: later is not defined",
            "    at Home (app\\page.tsx:7:2)",
        ]
        .iter()
        .filter_map(|l| super::server_error_line(l, &root, &mut open))
        .collect();
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].message, "ReferenceError: later is not defined");
        assert_eq!(found[1].line, Some(7));
        assert_eq!(found[0].message, "ReferenceError: nothere is not defined");
        assert_eq!(found[0].file.as_deref(), Some("app/page.tsx"));
        assert_eq!((found[0].line, found[0].column), (Some(5), Some(3)));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_chrome_dialog_over_the_page_is_named() {
        // TB-26: the dump of the emulator with Chrome's notification question (2026-12-17)
        let n = tumr_device::ui::parse_dump(include_str!("chrome-dialog.test.xml"));
        assert_eq!(
            super::chrome_dialog(&n).as_deref(),
            Some("Chrome notifications make things easier")
        );
        let p = super::dialog_problem("X", false);
        assert!(p.message.contains("\"X\"") && p.message.contains("never answers"));
        let page = n
            .into_iter()
            .filter(|x| x.id != "com.android.chrome:id/modal_dialog_view")
            .collect::<Vec<_>>();
        assert_eq!(super::chrome_dialog(&page), None);
    }

    use super::*;

    #[test]
    fn saved_files_and_their_reloads() {
        let w = Web;
        assert_eq!(w.change_kind("src/App.jsx"), Some(ReloadKind::Hot));
        assert_eq!(w.change_kind("index.html"), Some(ReloadKind::Hot));
        assert_eq!(w.change_kind("package.json"), Some(ReloadKind::Full));
        assert_eq!(w.change_kind("package-lock.json"), None);
        assert_eq!(w.change_kind(".next/server/app.js"), None);
        assert_eq!(w.change_kind("dist/index.html"), None);
    }

    #[test]
    fn chrome_is_opened_in_one_tab() {
        let c = open_command("http://localhost:8200/");
        assert!(
            c.contains("-d 'http://localhost:8200/'") && c.ends_with(CHROME),
            "{c}"
        );
        assert!(c.contains("application_id tumr"));
    }
}
