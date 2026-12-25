//! A Flutter project inside TUMR Mate: only its Dart code and assets are built (no Gradle, no JDK),
//! Mate's own Flutter engine runs them, and the Flutter tool attaches for hot reload.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, SendError};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use serde_json::json;
use tumr_adapter::{
    AdapterContext, AdapterError, Event, Issue, Phase, PreviewHost, PreviewProject, ReloadKind,
    RunningApp, Sink,
};

use crate::{
    launch_tool, pub_get, run_build, target_platform, vm_service, wait, FlutterApp, Session,
};

/// How long a project may take from its start to its first picture.
const SHOWN: Duration = Duration::from_secs(60);
/// How long the project's Dart service may take to say where it listens.
const ANNOUNCED: Duration = Duration::from_secs(20);
/// ... and the tool to connect to it.
const CONNECTS: Duration = Duration::from_secs(90);

pub(crate) fn validate(ctx: &AdapterContext) -> Vec<Issue> {
    let issue = |message: &str, fix: &str| Issue {
        message: message.into(),
        fix: fix.into(),
    };
    let mut v = Vec::new();
    if !ctx.project.join("pubspec.yaml").is_file() {
        v.push(issue(
            "no pubspec.yaml in the project folder",
            "open the Flutter project's root folder",
        ));
    }
    let tool = ctx.flutter_root.as_ref().map(|r| r.join("bin/flutter.bat"));
    if !tool.is_some_and(|t| t.is_file()) {
        v.push(issue(
            "Flutter SDK is not installed",
            "run `tumr install` for this project",
        ));
    }
    v
}

pub(crate) fn start(
    ctx: &AdapterContext,
    host: Arc<dyn PreviewHost>,
    sink: &Sink,
) -> Result<Box<dyn RunningApp>, AdapterError> {
    if let Some(i) = validate(ctx).into_iter().next() {
        return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
    }
    let mut p = FlutterPreview {
        app: FlutterApp {
            ctx: ctx.clone(),
            package: host.package().to_string(),
            session: None,
        },
        connecting: None,
        host,
    };
    match p.open(sink) {
        Ok(()) => Ok(Box::new(p)),
        Err(e) => {
            Box::new(p).stop();
            Err(e)
        }
    }
}

#[derive(Debug)]
struct FlutterPreview {
    /// The attached tool: hot reload and hot restart are the same as in a run.
    app: FlutterApp,
    /// MATE-056: the tool connects while the project is in use already; it takes 5 to 25 s.
    connecting: Option<(Receiver<Option<Session>>, Arc<AtomicBool>)>,
    host: Arc<dyn PreviewHost>,
}

impl FlutterPreview {
    /// Builds what changed, opens the project and connects the tool.
    fn open(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.detach();
        let ctx = self.app.ctx.clone();
        self.host.wake();
        let file = bundle(&ctx, sink)?;
        let from = self.shell("date '+%m-%d %H:%M:%S.000'");
        let project = PreviewProject {
            file: Some(file),
            ..PreviewProject::default()
        };
        self.host.open(&project, sink)?;
        if !self.host.wait_shown(SHOWN) && !self.host.is_open() {
            return Err(AdapterError::LaunchFailed(
                "the project closed in TUMR Mate right after its start".into(),
            ));
        }
        let (tx, rx) = channel();
        let over = Arc::new(AtomicBool::new(false));
        let ended = over.clone();
        let (package, sink) = (self.host.package().to_string(), sink.clone());
        std::thread::spawn(move || {
            let session = attach(&ctx, &package, from.trim(), &sink, &over);
            if session.is_none() && !over.load(Ordering::SeqCst) {
                // it runs; a saved change opens it again with the new code
                sink(Event::Log {
                    line: "the Flutter tool did not connect to the project: saved changes open it again instead of a hot reload".into(),
                });
            }
            // nobody waits any more: the run is over
            if let Err(SendError(Some(s))) = tx.send(session) {
                ctx.supervisor.stop(&s.name);
            }
        });
        self.connecting = Some((rx, ended));
        Ok(())
    }

    fn shell(&self, cmd: &str) -> String {
        shell(&self.app.ctx, cmd)
    }

    /// The tool, once it has connected. `true`: just now, and code was saved since the project was
    /// built. The tool takes the code it finds for the one that runs, so a hot reload would leave
    /// such a change out; a restart brings it.
    fn settle(&mut self, sink: &Sink) -> bool {
        let Some((rx, _)) = self.connecting.take() else {
            return false;
        };
        if let Ok(Some(s)) = rx.recv_timeout(CONNECTS) {
            self.app.session = Some(s);
            self.app.errors_to_console(sink);
        }
        let project = &self.app.ctx.project;
        changed_since(project, &project.join("build").join("tumr-mate.zip"))
    }
}

fn shell(ctx: &AdapterContext, cmd: &str) -> String {
    let d = &ctx.device;
    tumr_device::adb::shell(d.adb.port, &d.serial, cmd).unwrap_or_default()
}

fn attach(
    ctx: &AdapterContext,
    package: &str,
    from: &str,
    sink: &Sink,
    over: &AtomicBool,
) -> Option<Session> {
    let begun = Instant::now();
    let (port, path) = loop {
        // the project's own process, not Mate's
        let log = shell(
            ctx,
            &format!("logcat -d -T '{from}' --pid=$(pidof {package}:project) -s flutter:I"),
        );
        if let Some(found) = log.lines().rev().find_map(vm_service) {
            break found;
        }
        if begun.elapsed() > ANNOUNCED || over.load(Ordering::SeqCst) {
            return None;
        }
        std::thread::sleep(Duration::from_millis(250));
    };
    let url = format!("http://127.0.0.1:{port}{path}");
    let s = launch_tool(ctx, sink, Some((package, &url)), None).ok()?;
    let started = wait(&s.state, Duration::from_secs(60), |st| {
        st.started.then_some(())
    });
    if started.is_err() {
        ctx.supervisor.stop(&s.name);
        return None;
    }
    Some(s)
}

impl FlutterPreview {
    /// Ends the tool and leaves the app alone: the tool's own "stop" would end all of Mate.
    fn detach(&mut self) {
        if let Some((rx, over)) = self.connecting.take() {
            over.store(true, Ordering::SeqCst);
            let name = format!("flutter:{}", self.app.ctx.group);
            self.app.ctx.supervisor.stop(&name);
            // the next one has the same name
            if let Ok(Some(s)) = rx.recv_timeout(Duration::from_secs(5)) {
                self.app.ctx.supervisor.stop(&s.name);
            }
        }
        let Some(mut s) = self.app.session.take() else {
            return;
        };
        let id = s.next_id;
        let app = {
            let st = s.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            st.app_id.clone()
        };
        if let Some(app) = app {
            let line = json!([{ "id": id, "method": "app.detach", "params": { "appId": app } }]);
            let _ = writeln!(s.stdin, "{line}").and_then(|()| s.stdin.flush());
            let _ = wait(&s.state, Duration::from_secs(5), |st| {
                st.replies.contains_key(&id).then_some(())
            });
        }
        self.app.ctx.supervisor.stop(&s.name);
    }

    fn connected(&self) -> bool {
        self.host.is_open()
            && self.app.session.as_ref().is_some_and(|s| {
                let over = s.state.0.lock().unwrap_or_else(PoisonError::into_inner).eof;
                !over && self.app.ctx.supervisor.is_running(&s.name)
            })
    }
}

impl RunningApp for FlutterPreview {
    fn package(&self) -> &str {
        self.host.package()
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let mut kind = kind;
        if kind != ReloadKind::Full && self.host.is_open() && self.settle(sink) {
            kind = ReloadKind::Restart;
        }
        if kind != ReloadKind::Full && self.connected() {
            return self.app.reload(kind, sink);
        }
        let start = Instant::now();
        sink(Event::Phase {
            phase: Phase::Reloading,
            message: "the project is built and opened again".into(),
        });
        self.open(sink)?;
        let took = start.elapsed();
        sink(Event::Reloaded {
            kind: ReloadKind::Full,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn device_back(&mut self, sink: &Sink) -> Result<(), AdapterError> {
        self.settle(sink);
        if self.host.still_open() && self.connected() {
            return Ok(());
        }
        self.open(sink)
    }

    fn is_alive(&mut self) -> bool {
        self.host.is_open()
    }

    fn stop(mut self: Box<Self>) {
        self.detach();
        self.host.close();
    }
}

/// The project's Dart code and assets as one file. MATE-056: the one of last time when nothing has
/// changed since.
fn bundle(ctx: &AdapterContext, sink: &Sink) -> Result<PathBuf, AdapterError> {
    pub_get(ctx, sink)?;
    let cpus = tumr_device::target_check::device_abis(ctx.device.adb.port, &ctx.device.serial);
    let platform = target_platform(&cpus).unwrap_or("android-arm64");
    let zip = ctx.project.join("build").join("tumr-mate.zip");
    let note = zip.with_extension("txt");
    // what else decides about the content
    let made_with = format!(
        "{platform} {}",
        ctx.flutter_root
            .as_ref()
            .map(|r| r.display().to_string())
            .unwrap_or_default()
    );
    let same = std::fs::read_to_string(&note).is_ok_and(|n| n == made_with);
    if same && !changed_since(&ctx.project, &zip) {
        sink(Event::Phase {
            phase: Phase::Building,
            message: "nothing changed since the last build of the Dart code".into(),
        });
        return Ok(zip);
    }
    let begun = std::time::SystemTime::now();
    run_build(
        ctx,
        sink,
        vec![
            "bundle".into(),
            "--debug".into(),
            "--target-platform".into(),
            platform.into(),
            // errors as text, which the runtime reads (as in `launch_tool`)
            "--dart-define=flutter.inspector.structuredErrors=false".into(),
        ],
    )?;
    let _ = std::fs::remove_file(&note);
    let failed = |e: String| AdapterError::Failed(format!("packing the Dart code: {e}"));
    pack(&ctx.project.join("build").join("flutter_assets"), &zip).map_err(failed)?;
    // a file saved while the build ran counts as a change
    if let Ok(f) = std::fs::File::options().write(true).open(&zip) {
        let _ = f.set_modified(begun);
    }
    let _ = std::fs::write(&note, made_with);
    Ok(zip)
}

/// Folders that are no part of the Dart code or its assets.
const ELSEWHERE: &[&str] = &[
    "build",
    "android",
    "ios",
    "macos",
    "linux",
    "windows",
    "web",
    "test",
    "integration_test",
];

fn changed_since(root: &Path, zip: &Path) -> bool {
    let modified = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let Some(built) = modified(zip) else {
        return true;
    };
    // code in folders outside of the project is not looked at: build, which is right in any case
    let spec = std::fs::read_to_string(root.join("pubspec.yaml")).unwrap_or_default();
    if spec.lines().any(|l| l.trim_start().starts_with("path:")) {
        return true;
    }
    if modified(&root.join(".dart_tool/package_config.json")).is_none_or(|t| t > built) {
        return true;
    }
    let Ok(all) = std::fs::read_dir(root) else {
        return true;
    };
    all.flatten().any(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || ELSEWHERE.contains(&name.as_str()) {
            return false;
        }
        let p = e.path();
        let t = if p.is_dir() {
            crate::newest(&p, crate::DEEP)
        } else {
            modified(&p)
        };
        t.is_some_and(|t| t > built)
    })
}

/// The same content gives the same bytes: Mate then has the file already.
fn pack(folder: &Path, zip: &Path) -> Result<(), String> {
    fn files(dir: &Path, into: &mut Vec<PathBuf>) -> std::io::Result<()> {
        for e in std::fs::read_dir(dir)? {
            let p = e?.path();
            if p.is_dir() {
                files(&p, into)?;
            } else {
                into.push(p);
            }
        }
        Ok(())
    }
    let mut all = Vec::new();
    files(folder, &mut all).map_err(|e| e.to_string())?;
    all.sort();
    let new = zip.with_extension("new");
    let out = std::fs::File::create(&new).map_err(|e| e.to_string())?;
    let mut z = zip::ZipWriter::new(std::io::BufWriter::new(out));
    let how = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(zip::DateTime::default());
    for f in all {
        let name = f
            .strip_prefix(folder)
            .map_err(|e| e.to_string())?
            .to_string_lossy()
            .replace('\\', "/");
        // they belong to the Flutter version: Mate has them
        if matches!(name.as_str(), "vm_snapshot_data" | "isolate_snapshot_data") {
            continue;
        }
        z.start_file(name, how).map_err(|e| e.to_string())?;
        let mut from = std::fs::File::open(&f).map_err(|e| e.to_string())?;
        std::io::copy(&mut from, &mut z).map_err(|e| e.to_string())?;
    }
    z.finish()
        .map_err(|e| e.to_string())?
        .flush()
        .map_err(|e| e.to_string())?;
    std::fs::rename(&new, zip).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_code_is_the_same_file_and_only_a_change_builds_again() {
        let root = std::env::temp_dir().join(format!("tumr-flutter-zip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (f, text) in [
            ("pubspec.yaml", "name: x\n"),
            ("lib/main.dart", "void main() {}"),
            (".dart_tool/package_config.json", "{}"),
            ("build/flutter_assets/kernel_blob.bin", "kernel"),
            ("build/flutter_assets/assets/a.txt", "a"),
            ("build/flutter_assets/vm_snapshot_data", "engine's own"),
        ] {
            let p = root.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        let (assets, zip) = (root.join("build/flutter_assets"), root.join("build/x.zip"));
        assert!(changed_since(&root, &zip), "never built");
        std::thread::sleep(Duration::from_millis(30));
        pack(&assets, &zip).unwrap();
        let first = std::fs::read(&zip).unwrap();
        assert!(!changed_since(&root, &zip));
        assert!(!String::from_utf8_lossy(&first).contains("engine's own"));
        std::thread::sleep(Duration::from_millis(30));
        pack(&assets, &zip).unwrap();
        assert_eq!(first, std::fs::read(&zip).unwrap());
        std::fs::write(root.join("build/other.txt"), "x").unwrap();
        assert!(!changed_since(&root, &zip), "build output is no change");
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(root.join("lib/main.dart"), "void main() { }").unwrap();
        assert!(changed_since(&root, &zip));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
