//! TMW-03: a React Native or Expo project inside TUMR Mate. Nothing is compiled: Mate holds the
//! native parts, and the project's code comes from its own dev server, as in a run.

use std::io::{Read, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tumr_adapter::problems::LogFollower;
use tumr_adapter::{
    AdapterContext, AdapterError, Event, Phase, PreviewHost, PreviewProject, ReloadKind,
    RunningApp, Shared, Sink,
};

use crate::{
    adb, bundler, dependencies_installed, end_metro, idle_too_long, metro_ready, mode,
    package_json, package_manager, pump, run_tool, saved, start_metro, uses_expo, wait_for_metro,
    Metro, ReactNative, SLOW,
};

/// Expo's dev server answers for the entry named in `package.json` under this path.
const EXPO_ENTRY: &str = ".expo/.virtual-metro-entry";

/// The error of a start whose project went away before it could show anything.
pub const CLOSED_EARLY: &str = "the project closed in TUMR Mate before its code had loaded";

/// How long a project may start after its code has arrived (seen: 20 s on a slow emulator).
const SHOWN: Duration = Duration::from_secs(60);

pub(crate) fn start(
    adapter: ReactNative,
    ctx: &AdapterContext,
    host: Arc<dyn PreviewHost>,
    sink: &Sink,
) -> Result<Box<dyn RunningApp>, AdapterError> {
    use tumr_adapter::Adapter as _;
    if let Some(i) = adapter.validate_preview(ctx).into_iter().next() {
        return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
    }
    let root = &ctx.project;
    if !dependencies_installed(root) {
        let pm = package_manager(root);
        run_tool(ctx, pm, &[pm, "install"], sink)?;
    }
    if !uses_expo(root) {
        if let Some(p) = bundler::state_lost_at_save(root) {
            sink(Event::Problem(p));
        }
    }
    let mut app = RnPreview {
        ctx: ctx.clone(),
        host,
        metro: None,
        settings: Vec::new(),
    };
    match app.start(sink) {
        Ok(()) => Ok(Box::new(app)),
        Err(e) => {
            Box::new(app).stop();
            Err(e)
        }
    }
}

#[derive(Debug)]
struct RnPreview {
    ctx: AdapterContext,
    host: Arc<dyn PreviewHost>,
    metro: Option<Metro>,
    /// The project's settings as Metro has read them (MATE-119).
    settings: Vec<Option<std::time::SystemTime>>,
}

impl RnPreview {
    /// The dev server, then the project in the host, then its first bundle.
    fn start(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.host.wake();
        // MATE-119: the person closed the project a moment ago and wants it again
        let kept = crate::parked::take(&self.ctx).and_then(|m| {
            // MATE-163: never let go of one that runs
            let there = crate::forward(&self.ctx, m.port);
            there.map_err(|_| crate::end_metro(&self.ctx, &m)).ok()?;
            Some(m)
        });
        if let Some(mut m) = kept {
            // what it says from now on
            m.follower = LogFollower::from_end(&m.log);
            sink(Event::Phase {
                phase: Phase::Building,
                message: format!("Metro on localhost:{} is still ready", m.port),
            });
            self.settings = crate::parked::settings(&self.ctx.project);
            self.metro = Some(m);
            return self.open(sink);
        }
        let since = tumr_device::cancel::since_now();
        self.settings = crate::parked::settings(&self.ctx.project);
        let m = start_metro(&self.ctx, mode(&self.ctx.project), false, sink)?;
        let port = m.port;
        let log = m.log.clone();
        self.metro = Some(m);
        // MATE-056: the project's screen waits for Metro itself, so both start at once. An Expo
        // project's own config comes from the server, so that one has to be there first
        let early = !uses_expo(&self.ctx.project) && !self.host.is_open();
        if early {
            self.host.open(&describe(&self.ctx.project, port), sink)?;
        }
        wait_for_metro(&self.ctx, port, sink);
        if since.cancelled() {
            return Err(AdapterError::Stopped);
        }
        if !metro_ready(port) {
            let text = std::fs::read_to_string(&log).unwrap_or_default();
            return Err(AdapterError::Failed(format!(
                "Metro did not start: {}",
                crate::why_ended(&text)
            )));
        }
        if early {
            return self.show(sink);
        }
        self.open(sink)
    }

    fn open(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        let port = self.port()?;
        warm(&self.ctx.project, port, self.host.package());
        self.host.open(&describe(&self.ctx.project, port), sink)?;
        self.show(sink)
    }

    /// Until the open project shows something of its own.
    fn show(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.wait_bundle(sink)?;
        // MATE-113: "open" means that the project can be seen, not that its code was sent
        if !self.host.wait_shown(SHOWN) && self.host.is_open() {
            sink(Event::Log {
                line: "the project has its code but shows nothing of its own yet".into(),
            });
        }
        Ok(())
    }

    fn port(&self) -> Result<u16, AdapterError> {
        self.metro
            .as_ref()
            .map(|m| m.port)
            .ok_or_else(|| AdapterError::Failed("Metro is not running".into()))
    }

    /// Until Metro has sent the project's code; an error in it is the project's build error.
    fn wait_bundle(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        let begun = Instant::now();
        let since = tumr_device::cancel::since_now();
        let mut quiet = Instant::now();
        let mut problems = Vec::new();
        let ctx = self.ctx.clone();
        let m = self
            .metro
            .as_mut()
            .ok_or_else(|| AdapterError::Failed("Metro is not running".into()))?;
        let size = |m: &Metro| std::fs::metadata(&m.log).map_or(0, |d| d.len());
        let mut last = size(m);
        loop {
            match pump(m, &ctx.project, sink, &mut problems) {
                Some(true) => return Ok(()),
                Some(false) => {
                    return Err(AdapterError::BuildFailed {
                        summary: "Metro could not bundle the app".into(),
                        problems,
                    })
                }
                None => {}
            }
            if since.cancelled() {
                return Err(AdapterError::Stopped);
            }
            if !ctx.supervisor.is_running(&m.name) {
                return Err(AdapterError::Failed("Metro stopped".into()));
            }
            if !self.host.is_open() {
                return Err(AdapterError::LaunchFailed(CLOSED_EARLY.into()));
            }
            let now = size(m);
            if now != last {
                last = now;
                quiet = Instant::now();
            }
            if idle_too_long(quiet.elapsed()) || begun.elapsed() > SLOW {
                return Err(AdapterError::Failed(format!(
                    "the project is open in TUMR Mate but has not asked Metro (port {}) for its code",
                    m.port
                )));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    fn metro_running(&self) -> bool {
        self.metro
            .as_ref()
            .is_some_and(|m| self.ctx.supervisor.is_running(&m.name))
    }

    /// What Metro has printed since the last look; `Some(false)`: a bundle failed.
    fn news(&mut self, sink: &Sink) -> Result<Option<bool>, AdapterError> {
        let Some(m) = self.metro.as_mut() else {
            return Ok(None);
        };
        let mut problems = Vec::new();
        let seen = pump(m, &self.ctx.project, sink, &mut problems);
        if seen == Some(false) {
            return Err(AdapterError::BuildFailed {
                summary: "Metro could not bundle the change".into(),
                problems,
            });
        }
        Ok(seen)
    }
}

impl RunningApp for RnPreview {
    fn package(&self) -> &str {
        self.host.package()
    }

    fn bundler_port(&self) -> Option<u16> {
        self.metro.as_ref().map(|m| m.port)
    }

    fn shared(&self) -> Option<Shared> {
        let port = self.bundler_port()?;
        Some(Shared {
            port,
            project: describe(&self.ctx.project, port),
            refreshes: true,
            returns: true,
        })
    }

    /// The link to the dev server is gone after an unplug or a restart. An open project notices
    /// by itself and loads again (Mate, MATE-097); after a restart of the device it is opened.
    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        let p = format!("tcp:{}", self.port()?);
        adb(&self.ctx, &["reverse", &p, &p])?;
        sink(Event::Log {
            line: format!("the device is back: adb reverse {p} restored (Metro)"),
        });
        if self.host.still_open() {
            Ok(())
        } else {
            self.open(sink)
        }
    }

    fn check_saved(&mut self, files: &[String], sink: &Sink) {
        let Ok(port) = self.port() else {
            return;
        };
        let mut good = true;
        for f in files {
            if let Some(p) = saved::error_in(port, f, &self.ctx.project) {
                sink(Event::Problem(p));
                good = false;
            }
        }
        if good && self.host.is_open() {
            crate::logged::clear_late_screen(&self.ctx, port, self.host.package(), files, sink);
        }
        // the project crashed: Fast Refresh reaches nobody, the repaired code needs a new start
        if good && !self.host.is_open() {
            sink(Event::Phase {
                phase: Phase::Launching,
                message: "opening the project again with the saved change".into(),
            });
            if let Err(e) = self.open(sink) {
                sink(Event::Log {
                    line: format!("the project did not open again: {e}"),
                });
            }
        }
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        if kind != ReloadKind::Full && !self.metro_running() {
            return Err(AdapterError::Failed("Metro is not running".into()));
        }
        match kind {
            ReloadKind::Hot => {
                let seen = self.news(sink)?;
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: if seen == Some(true) {
                        "Fast Refresh: Metro bundled the saved change and sent it to the project"
                    } else {
                        "Fast Refresh: Metro reported no new bundle since the last check. If the screen did not change, run `tumr reload restart`"
                    }
                    .into(),
                });
            }
            ReloadKind::Restart => {
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: "load the project's code again".into(),
                });
                let _ = self.news(sink); // older lines must not count as the new bundle
                if self.host.is_open() {
                    sink(Event::Phase {
                        phase: Phase::Launching,
                        message: "the project starts again".into(),
                    });
                    self.host.reload()?;
                    self.wait_bundle(sink)?;
                } else {
                    self.open(sink)?;
                }
            }
            ReloadKind::Full => {
                sink(Event::Phase {
                    phase: Phase::Reloading,
                    message: "restart Metro and the project".into(),
                });
                if let Some(m) = self.metro.take() {
                    end_metro(&self.ctx, &m);
                }
                self.start(sink)?;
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
        self.metro_running() && self.host.is_open()
    }

    fn stop(mut self: Box<Self>) {
        // closed on the device, not by a command on the PC
        let by_person = !self.host.is_open();
        self.host.close();
        if let Some(m) = self.metro.take() {
            if by_person {
                crate::parked::park(&self.ctx, m, std::mem::take(&mut self.settings));
            } else {
                end_metro(&self.ctx, &m);
            }
        }
    }
}

/// MATE-056: Metro makes the project's code while the project's screen still opens. The same
/// question as React Native's own, so that Metro answers it with the same work.
fn warm(root: &Path, port: u16, package: &str) {
    let entry = if uses_expo(root) { EXPO_ENTRY } else { "index" };
    let path = format!("/{entry}.bundle?platform=android&dev=true&lazy=true&minify=false&app={package}&modulesOnly=false&runModule=true&excludeSource=true&sourcePaths=url-server");
    std::thread::spawn(move || {
        let at = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let ask = || -> std::io::Result<()> {
            let mut s = std::net::TcpStream::connect_timeout(&at, Duration::from_secs(2))?;
            s.set_read_timeout(Some(SLOW))?;
            write!(
                s,
                "GET {path} HTTP/1.1\r\nHost: localhost:{port}\r\nConnection: close\r\n\r\n"
            )?;
            // only the work counts, not the answer
            std::io::copy(&mut s, &mut std::io::sink())?;
            Ok(())
        };
        // the project asks itself in any case
        let _ = ask();
    });
}

fn describe(root: &Path, port: u16) -> PreviewProject {
    let expo = uses_expo(root);
    PreviewProject {
        url: Some(format!("localhost:{port}")),
        component: Some(component(root)),
        entry: Some(if expo { EXPO_ENTRY } else { "index" }.into()),
        config: if expo { expo_config(port) } else { None },
        file: None,
    }
}

/// MATE-050: the project's code in one file, as in a finished app, with its pictures beside it in
/// `out`. No dev server.
///
/// # Errors
/// A tool of the project failed; its last lines are in the message.
pub fn demo(ctx: &AdapterContext, out: &Path, sink: &Sink) -> Result<PreviewProject, AdapterError> {
    let root = &ctx.project;
    if !dependencies_installed(root) {
        let pm = package_manager(root);
        run_tool(ctx, pm, &[pm, "install"], sink)?;
    }
    let bundle = "index.android.bundle";
    let (file, assets) = (
        out.join(bundle).display().to_string(),
        out.display().to_string(),
    );
    let expo = uses_expo(root);
    let mut args = if expo {
        vec!["npx", "expo", "export:embed"]
    } else {
        vec!["npx", "react-native", "bundle"]
    };
    let main = package_json(root)["main"].as_str().map(str::to_string);
    let entry = main
        .filter(|m| root.join(m).is_file())
        .or_else(|| {
            ["index.android.js", "index.js", "index.ts", "index.tsx"]
                .iter()
                .find(|f| root.join(f).is_file())
                .map(ToString::to_string)
        })
        // Expo Router and older Expo projects have theirs in a package
        .or_else(|| {
            let main = package_json(root)["main"].as_str()?.to_string();
            let main = format!("node_modules/{}", main.trim_start_matches("node_modules/"));
            [main.clone(), format!("{main}.js"), format!("{main}.tsx")]
                .into_iter()
                .find(|f| root.join(f).is_file())
        })
        .ok_or_else(|| AdapterError::Failed("the project's first file was not found".into()))?;
    args.extend([
        "--platform",
        "android",
        "--dev",
        "false",
        "--entry-file",
        &entry,
        "--bundle-output",
        &file,
        "--assets-dest",
        &assets,
    ]);
    run_tool(ctx, "bundle", &args, sink)?;
    let config = if expo {
        let to = out.join("expo.json").display().to_string();
        run_tool(
            ctx,
            "config",
            &[
                "npx", "expo", "config", "--type", "public", "--json", ">", &to,
            ],
            sink,
        )?;
        let text = std::fs::read_to_string(&to).unwrap_or_default();
        let _ = std::fs::remove_file(&to);
        // tools print other lines first
        text.find('{').map(|i| text[i..].trim().to_string())
    } else {
        None
    };
    Ok(PreviewProject {
        url: None,
        component: Some(component(root)),
        entry: Some(bundle.into()),
        config,
        file: None,
    })
}

/// The component the project's entry registers. Expo's `registerRootComponent` always takes
/// `main`; React Native's template takes the name in `app.json`, and some projects write it out.
fn component(root: &Path) -> String {
    let entry = package_json(root)["main"].as_str().map(str::to_string);
    let files = ["index.android", "index"].into_iter().flat_map(|n| {
        ["js", "ts", "tsx", "jsx"]
            .iter()
            .map(move |e| format!("{n}.{e}"))
    });
    let code = entry
        .into_iter()
        .chain(files)
        .find_map(|f| std::fs::read_to_string(root.join(f)).ok())
        .unwrap_or_default();
    if let Some(name) = registered(&code) {
        return name;
    }
    if uses_expo(root) {
        return "main".into();
    }
    std::fs::read_to_string(root.join("app.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["name"].as_str().map(str::to_string))
        .unwrap_or_else(|| "main".into())
}

/// `AppRegistry.registerComponent('Name', …)` with the name written out.
fn registered(code: &str) -> Option<String> {
    code.lines()
        .filter(|l| !l.trim_start().starts_with("//") && !l.trim_start().starts_with('*'))
        .find_map(|l| {
            let rest = l.split_once("registerComponent(")?.1.trim_start();
            let quote = rest
                .chars()
                .next()
                .filter(|c| matches!(c, '\'' | '"' | '`'))?;
            let name = rest[1..].split_once(quote)?.0;
            (!name.is_empty() && !name.contains('$')).then(|| name.to_string())
        })
}

/// MATE-017: the project's own app config, as Expo's dev server gives it to an app.
fn expo_config(port: u16) -> Option<String> {
    let mut s = std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        Duration::from_secs(1),
    )
    .ok()?;
    s.set_read_timeout(Some(Duration::from_secs(20))).ok()?;
    write!(
        s,
        "GET / HTTP/1.0\r\nHost: localhost:{port}\r\nexpo-platform: android\r\nAccept: application/json\r\n\r\n"
    )
    .ok()?;
    let mut answer = String::new();
    s.take(1024 * 1024).read_to_string(&mut answer).ok()?;
    config_in(&answer)
}

fn config_in(answer: &str) -> Option<String> {
    let body = answer.split_once("\r\n\r\n")?.1;
    let from = body.find('{')?;
    let v: Value = serde_json::Deserializer::from_str(&body[from..])
        .into_iter()
        .next()?
        .ok()?;
    let mut c = v["extra"]["expoClient"].as_object()?.clone();
    // what the server adds for Expo Go, and no built app has: with the server's address Expo
    // Router took it for the first page to open
    for added in ["hostUri", "_internal"] {
        c.remove(added);
    }
    Some(Value::Object(c).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registered_component_is_found() {
        let t = std::env::temp_dir().join(format!("tumr-rn-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        std::fs::create_dir_all(&t).unwrap();
        let write = |f: &str, s: &str| std::fs::write(t.join(f), s).unwrap();
        write(
            "package.json",
            r#"{"dependencies":{"react-native":"0.88.1"}}"#,
        );
        write("app.json", r#"{"name":"FromJson","displayName":"x"}"#);
        write(
            "index.js",
            "AppRegistry.registerComponent(appName, () => App);",
        );
        assert_eq!(component(&t), "FromJson");
        write(
            "index.js",
            "// registerComponent('old')\nAppRegistry.registerComponent('Written', () => App);",
        );
        assert_eq!(component(&t), "Written");
        write(
            "package.json",
            r#"{"main":"expo-router/entry","dependencies":{"expo":"58.1.0"}}"#,
        );
        std::fs::remove_file(t.join("index.js")).unwrap();
        assert_eq!(component(&t), "main");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn expos_config_is_read_from_its_manifest() {
        let a = "HTTP/1.1 200 OK\r\nX: y\r\n\r\n{\"id\":\"1\",\"extra\":{\"expoClient\":{\"name\":\"My app\",\"hostUri\":\"127.0.0.1:8081\"}}}";
        assert_eq!(config_in(a).unwrap(), r#"{"name":"My app"}"#);
        assert_eq!(config_in("HTTP/1.1 200 OK\r\n\r\n{\"extra\":{}}"), None);
        assert_eq!(config_in("HTTP/1.1 404 Not Found\r\n\r\nno"), None);
    }
}
