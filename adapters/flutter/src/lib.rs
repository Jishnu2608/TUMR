//! Flutter adapter (ADP-003, Phase 3 step 3.3).
//!
//! Drives `flutter run --machine -d <serial>` (the Flutter tool's JSON protocol, POC-006) through
//! the Supervisor with stdin / stdout piped:
//!
//! * stdout: one JSON array per line, e.g. `[{"event":"app.started","params":{"appId":"…"}}]`;
//!   `app.progress` → progress, `app.log` / `daemon.logMessage` → log + problems,
//!   `app.stop` → the app ended. Plain lines (Gradle output) are parsed for problems.
//! * stdin: `[{"id":1,"method":"app.restart","params":{"appId":"…","fullRestart":false}}]`
//!   → hot reload (`fullRestart:false`) or hot restart (`true`); the reply carries
//!   `{"code":0,"message":"Reloaded 1 of 640 libraries in 312ms."}` (non-zero = compile error).
//! * Full reload = stop the tool and run again (native changes, new plugins).
//!
//! Fast start (PRV-012 / AC-CLI-01): when nothing native changed since the last debug APK was
//! built, `flutter run --use-application-binary` reuses it (no Gradle). When the device even has
//! that exact APK installed (same size and SHA-256), the adapter skips the install too: it starts
//! `flutter attach`, launches the app and lets the tool connect and sync the current Dart code.
//! If attaching fails, it falls back to `flutter run`.
//!
//! Environment: the isolated recipe with `FLUTTER_ROOT`, `PUB_CACHE` and `APPDATA` in the managed
//! folder (Flutter keeps `.flutter_settings` in `APPDATA`, POC-006 finding 10).

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, ChildStdout};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tumr_adapter::problems::{flutter_exception, parse_line};
use tumr_adapter::signing;
use tumr_adapter::{
    Adapter, AdapterContext, AdapterError, Capabilities, Event, Framework, Issue, Phase,
    PreviewHost, Problem, ReloadKind, RunningApp, Severity, Sink,
};
use tumr_supervisor::{ProcessSpec, RunState};

mod preview;

/// Longest first run (Gradle build of the Android shell, pub get).
pub const START_TIMEOUT: Duration = Duration::from_secs(30 * 60);
pub const RELOAD_TIMEOUT: Duration = Duration::from_secs(120);
/// TB-52: how long the installed app may run before the tool has found its Dart service (it
/// takes a second or two).
const NOT_FOUND: Duration = Duration::from_secs(30);
/// TB-50: how long the installed app may have no process while the tool waits for it.
const GONE: Duration = Duration::from_secs(20);

/// Where Flutter leaves the debug APK.
const APK: &str = "build/app/outputs/flutter-apk/app-debug.apk";

#[derive(Debug, Default, Clone, Copy)]
pub struct Flutter;

/// One decoded line of `flutter run --machine` output.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Event {
        name: String,
        params: Value,
    },
    Reply {
        id: u64,
        result: Option<Value>,
        error: Option<Value>,
    },
    Text(String),
}

/// Decodes a stdout line (`[{...}]` JSON, anything else is text).
#[must_use]
pub fn decode(line: &str) -> Vec<Message> {
    let t = line.trim();
    if t.starts_with('[') && t.ends_with(']') {
        if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(t) {
            return items
                .into_iter()
                .map(|v| {
                    if let Some(name) = v.get("event").and_then(Value::as_str) {
                        Message::Event {
                            name: name.to_string(),
                            params: v.get("params").cloned().unwrap_or(Value::Null),
                        }
                    } else if let Some(id) = v.get("id").and_then(Value::as_u64) {
                        Message::Reply {
                            id,
                            result: v.get("result").cloned(),
                            error: v.get("error").cloned(),
                        }
                    } else {
                        Message::Text(v.to_string())
                    }
                })
                .collect();
        }
    }
    vec![Message::Text(line.to_string())]
}

/// `app.restart` request line.
#[must_use]
pub fn restart_request(id: u64, app_id: &str, full: bool) -> String {
    json!([{ "id": id, "method": "app.restart",
             "params": { "appId": app_id, "fullRestart": full, "pause": false, "reason": "manual" } }])
    .to_string()
}

/// `app.callServiceExtension` request line: runs a Flutter service extension in the app.
#[must_use]
pub fn extension_request(id: u64, app_id: &str, method: &str, params: &Value) -> String {
    json!([{ "id": id, "method": "app.callServiceExtension",
             "params": { "appId": app_id, "methodName": method, "params": params } }])
    .to_string()
}

#[must_use]
pub fn stop_request(id: u64, app_id: &str) -> String {
    json!([{ "id": id, "method": "app.stop", "params": { "appId": app_id } }]).to_string()
}

/// Folder levels searched for changed files. TB-59: Kotlin code lies deep
/// (`android/app/src/main/kotlin/com/example/app/ui`); with 6 levels its changes went unseen.
const DEEP: usize = 24;

/// Newest modification time under `dir` (skipping build output and tool state).
fn newest(dir: &Path, depth: usize) -> Option<std::time::SystemTime> {
    let mut best = std::fs::metadata(dir).and_then(|m| m.modified()).ok();
    if depth == 0 {
        return best;
    }
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if matches!(
            name.as_str(),
            "build" | ".gradle" | ".cxx" | ".kotlin" | "local.properties"
        ) {
            continue;
        }
        let p = e.path();
        let t = if p.is_dir() {
            newest(&p, depth - 1)
        } else {
            e.metadata().and_then(|m| m.modified()).ok()
        };
        if t > best {
            best = t;
        }
    }
    best
}

/// The last debug APK, if nothing native changed after it was built (pubspec, `android/`).
#[must_use]
pub fn reusable_apk(root: &Path) -> Option<PathBuf> {
    let apk = root.join(APK);
    let built = std::fs::metadata(&apk).and_then(|m| m.modified()).ok()?;
    let inputs = [
        std::fs::metadata(root.join("pubspec.yaml"))
            .and_then(|m| m.modified())
            .ok(),
        std::fs::metadata(root.join("pubspec.lock"))
            .and_then(|m| m.modified())
            .ok(),
        newest(&root.join("android"), DEEP),
    ];
    inputs.iter().flatten().all(|t| *t <= built).then_some(apk)
}

/// TB-25: [`reusable_apk`], unless another signing key was chosen since it was built, or (TB-109)
/// another Flutter: its engine refuses the code of any other version.
fn current_apk(ctx: &AdapterContext) -> Option<PathBuf> {
    let apk = reusable_apk(&ctx.project)?;
    if !same_flutter(&ctx.project, &apk, ctx.flutter_root.as_deref()) {
        return None;
    }
    let built = std::fs::read_to_string(key_note(&apk)).unwrap_or_default();
    (built == signing::build_choice(&ctx.env).unwrap_or_default()).then_some(apk)
}

/// Whether the APK was built for the device's own CPU type (TB-58).
fn made_for(apk: &Path, cpus: &[String]) -> bool {
    tumr_device::target_check::apk_abis(apk)
        .is_ok_and(|a| tumr_device::target_check::made_for(&a, cpus))
}

/// The file next to the APK that names the signing key chosen for it.
fn key_note(apk: &Path) -> PathBuf {
    apk.with_file_name(KEY_NOTE)
}
const KEY_NOTE: &str = ".tumr-key";
/// The file next to the APK that names the Flutter it was built with (TB-109).
const FLUTTER_NOTE: &str = ".tumr-flutter";

fn same_flutter(root: &Path, apk: &Path, flutter: Option<&Path>) -> bool {
    let Some(now) = flutter.and_then(tumr_env::tools::flutter_version) else {
        return true;
    };
    if let Ok(built) = std::fs::read_to_string(apk.with_file_name(FLUTTER_NOTE)) {
        return built == now;
    }
    // built by an earlier TUMR: the packages say which Flutter resolved them, before the build
    let config = root.join(PACKAGES);
    let at = |p: &Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    resolved_by(&config).is_none_or(|(_, v)| v == now) && at(&config) <= at(apk)
}

const PACKAGES: &str = ".dart_tool/package_config.json";

/// The Flutter that wrote `package_config.json`: its folder and version.
fn resolved_by(config: &Path) -> Option<(String, String)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(config).ok()?).ok()?;
    let text = |k: &str| v[k].as_str().map(String::from);
    Some((text("flutterRoot")?, text("flutterVersion")?))
}

/// `file:///D:/my%20tools/flutter/` and `D:\my tools\flutter` are the same folder.
fn same_folder(url: &str, folder: &Path) -> bool {
    let plain = |s: &str| {
        s.replace("%20", " ")
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase()
    };
    let url = url.trim_start_matches("file:///");
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    plain(url) == plain(&folder.display().to_string())
        // the link of a version manager (FVM) and what it leads to
        || real(Path::new(&url.replace("%20", " "))).is_some_and(|a| real(folder) == Some(a))
}

fn note_key(ctx: &AdapterContext) {
    let apk = ctx.project.join(APK);
    let key = signing::build_choice(&ctx.env).unwrap_or_default();
    // no note means no chosen key
    if apk.is_file() && (!key.is_empty() || key_note(&apk).is_file()) {
        let _ = std::fs::write(key_note(&apk), key);
    }
    let flutter = ctx.flutter_root.as_deref();
    if let Some(v) = flutter.and_then(tumr_env::tools::flutter_version) {
        if apk.is_file() {
            let _ = std::fs::write(apk.with_file_name(FLUTTER_NOTE), v);
        }
    }
}

/// Whether the Dart sources (`lib/`) changed after `apk` was built: then an attached app runs
/// older code than the editor shows (PRV-015).
#[must_use]
pub fn sources_newer_than(root: &Path, apk: &Path) -> bool {
    let Ok(built) = std::fs::metadata(apk).and_then(|m| m.modified()) else {
        return true;
    };
    newest(&root.join("lib"), DEEP).is_some_and(|t| t > built)
}

/// `applicationId` from `android/app/build.gradle(.kts)`.
#[must_use]
pub fn application_id(root: &Path) -> Option<String> {
    for f in ["build.gradle.kts", "build.gradle"] {
        let Ok(t) = std::fs::read_to_string(root.join("android").join("app").join(f)) else {
            continue;
        };
        for line in t.lines() {
            let l = line.trim();
            if let Some(rest) = l.strip_prefix("applicationId") {
                let v = rest
                    .trim_start_matches([' ', '='])
                    .trim()
                    .trim_matches(['"', '\'']);
                if tumr_device::app::valid_package(v) {
                    return Some(v.to_string());
                }
            }
        }
    }
    None
}

/// How far `flutter run` is, from its own messages.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Stage {
    #[default]
    Building,
    /// It installs the app, starts it and looks for its Dart service.
    Installing,
    /// It has found the Dart service.
    Connected,
}

#[derive(Debug, Default)]
struct Shared {
    /// Any output from the tool yet (attach: the tool is listening).
    seen: bool,
    app_id: Option<String>,
    started: bool,
    stage: Stage,
    stopped: Option<String>,
    replies: HashMap<u64, (Option<Value>, Option<Value>)>,
    problems: Vec<Problem>,
    eof: bool,
    /// Lines of a Flutter exception being printed (one `app.log` event per line).
    exc: Vec<String>,
}

type State = Arc<(Mutex<Shared>, Condvar)>;

/// Reports a problem. Every occurrence goes to the sink, which deduplicates by fingerprint and
/// counts repeats (DIA-007: a crash on every tap must show ×N, not one stale entry); the session
/// keeps each distinct problem once for its summary.
fn add_problem(p: Problem, sink: &Sink, st: &mut Shared) {
    sink(Event::Problem(p.clone()));
    if !st.problems.contains(&p) {
        st.problems.push(p);
    }
}

/// Flutter prints an error's full block only the first time; later ones are one line:
/// `Another exception was thrown: FormatException: Invalid radix-10 number …`. Such a line is the
/// same problem again when an earlier block ended with the same text, otherwise a new one
/// (without a location: the line has none).
fn repeated_exception(rest: &str, st: &Shared) -> Problem {
    let detail = rest.split_once(": ").map_or(rest, |(_, d)| d).trim();
    st.problems
        .iter()
        .rev()
        .find(|p| p.source == "flutter" && !detail.is_empty() && p.message.ends_with(detail))
        .cloned()
        .unwrap_or_else(|| Problem {
            severity: Severity::Error,
            message: rest.trim().to_string(),
            file: None,
            line: None,
            column: None,
            source: "flutter".into(),
        })
}

/// Reports the buffered exception block (if any) as one problem.
fn flush_exception(root: &Path, sink: &Sink, st: &mut Shared) {
    if st.exc.is_empty() {
        return;
    }
    let text = std::mem::take(&mut st.exc).join(
        "
",
    );
    if let Some(p) = flutter_exception(&text, root) {
        add_problem(p, sink, st);
    }
}

/// `E/flutter ( 4321): x` → `x`.
fn log_text(line: &str) -> &str {
    match line
        .find("/flutter (")
        .and_then(|a| line[a..].find("): ").map(|b| a + b + 3))
    {
        Some(at) => &line[at..],
        None => line,
    }
}

/// Compiler errors line by line; Flutter exceptions as whole blocks: a framework error runs to
/// its closing `════` line, an unhandled exception to its first app frame (or the first line
/// after its stack).
fn problem_from_log(text: &str, root: &Path, sink: &Sink, st: &mut Shared) {
    for line in text.lines() {
        if let Some(p) = parse_line(line, root) {
            add_problem(p, sink, st);
        }
        let t = log_text(line).trim();
        if let Some(rest) = t.strip_prefix("Another exception was thrown:") {
            flush_exception(root, sink, st);
            let p = repeated_exception(rest, st);
            add_problem(p, sink, st);
            continue;
        }
        if t.contains("EXCEPTION CAUGHT BY") || t.contains("Unhandled Exception:") {
            flush_exception(root, sink, st);
            st.exc.push(line.to_string());
            continue;
        }
        if st.exc.is_empty() {
            continue;
        }
        let framework_block = st.exc[0].contains("EXCEPTION CAUGHT BY");
        let frame = t.starts_with('#');
        let had_frames = st.exc.iter().any(|l| log_text(l).trim().starts_with('#'));
        if !framework_block && had_frames && !frame {
            flush_exception(root, sink, st);
            continue;
        }
        st.exc.push(line.to_string());
        let located = !framework_block
            && frame
            && flutter_exception(
                &st.exc.join(
                    "
",
                ),
                root,
            )
            .is_some_and(|p| p.file.is_some());
        if (framework_block && t.starts_with("════")) || located || st.exc.len() >= 80 {
            flush_exception(root, sink, st);
        }
    }
}

/// Handles one decoded message (reader thread).
fn handle(msg: Message, root: &Path, sink: &Sink, st: &mut Shared) {
    match msg {
        Message::Event { name, params } => match name.as_str() {
            "app.start" => st.app_id = params["appId"].as_str().map(String::from),
            "app.started" => st.started = true,
            "app.debugPort" => st.stage = Stage::Connected,
            "app.progress" => {
                if let Some(m) = params["message"].as_str() {
                    let phase = if m.starts_with("Installing") {
                        st.stage = Stage::Installing;
                        Phase::Installing
                    } else {
                        Phase::Building
                    };
                    sink(Event::Phase {
                        phase,
                        message: m.to_string(),
                    });
                }
            }
            "app.log" | "daemon.logMessage" => {
                let text = params["log"]
                    .as_str()
                    .or_else(|| params["message"].as_str())
                    .unwrap_or_default();
                for l in text.lines() {
                    sink(Event::Log {
                        line: l.to_string(),
                    });
                }
                problem_from_log(text, root, sink, st);
            }
            "app.stop" => {
                flush_exception(root, sink, st);
                let why = params["error"]
                    .as_str()
                    .unwrap_or("the app stopped")
                    .to_string();
                st.stopped = Some(why.clone());
                sink(Event::AppStopped { reason: why });
            }
            _ => {}
        },
        Message::Reply { id, result, error } => {
            st.replies.insert(id, (result, error));
        }
        Message::Text(t) => {
            if !t.trim().is_empty() {
                sink(Event::Log { line: t.clone() });
                problem_from_log(&t, root, sink, st);
            }
        }
    }
}

#[allow(clippy::needless_pass_by_value)] // owned by the reader thread
fn reader(out: ChildStdout, root: PathBuf, sink: Sink, state: State) {
    let r = BufReader::new(out);
    for line in r.lines() {
        let Ok(line) = line else { break };
        let (lock, cv) = &*state;
        let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
        st.seen = true;
        for m in decode(&line) {
            handle(m, &root, &sink, &mut st);
        }
        cv.notify_all();
    }
    let (lock, cv) = &*state;
    lock.lock().unwrap_or_else(PoisonError::into_inner).eof = true;
    cv.notify_all();
}

/// Waits until `done(state)` returns `Some`, the tool ends, or the timeout passes.
fn wait<T>(
    state: &State,
    timeout: Duration,
    mut done: impl FnMut(&mut Shared) -> Option<T>,
) -> Result<T, String> {
    let (lock, cv) = &**state;
    let start = Instant::now();
    let mut st = lock.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if let Some(v) = done(&mut st) {
            return Ok(v);
        }
        if st.eof {
            return Err(st
                .stopped
                .clone()
                .unwrap_or_else(|| "the Flutter tool exited".into()));
        }
        let left = timeout.checked_sub(start.elapsed()).ok_or("timed out")?;
        st = cv
            .wait_timeout(st, left.min(Duration::from_millis(500)))
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

#[derive(Debug)]
struct Session {
    name: String,
    log: PathBuf,
    stdin: ChildStdin,
    state: State,
    next_id: u64,
    /// Started through the attach shortcut: the app runs the Dart code compiled into the
    /// installed APK until the first restart (PRV-015).
    attached: bool,
}

/// Caches the launcher component resolved for an APK (`pkg/.MainActivity`), keyed like
/// [`apk_hash`]: avoids a `cmd package resolve-activity` round trip on every attach.
fn cached_component(apk: &Path, resolve: impl FnOnce() -> Option<String>) -> Option<String> {
    let m = std::fs::metadata(apk).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    let key = format!("{} {}", m.len(), mtime);
    let cache = apk.with_extension("apk.tumr-activity");
    if let Ok(t) = std::fs::read_to_string(&cache) {
        if let Some((k, c)) = t.trim().rsplit_once(' ') {
            if k == key {
                return Some(c.to_string());
            }
        }
    }
    let c = resolve()?;
    let _ = std::fs::write(&cache, format!("{key} {c}"));
    Some(c)
}

/// Dependencies are resolved (`.dart_tool/package_config.json` newer than the pubspec files):
/// `flutter run --no-pub` skips `pub get`. Not when another Flutter resolved them (TB-109): they
/// name the folder of its framework, and the project would be built from that one.
fn pub_resolved(root: &Path, flutter: Option<&Path>) -> bool {
    let other = flutter.is_some_and(|f| {
        resolved_by(&root.join(PACKAGES)).is_some_and(|(folder, v)| {
            !same_folder(&folder, f)
                || tumr_env::tools::flutter_version(f).is_some_and(|now| now != v)
        })
    });
    if other {
        return false;
    }
    let t = |p: &str| {
        std::fs::metadata(root.join(p))
            .and_then(|m| m.modified())
            .ok()
    };
    match t(".dart_tool/package_config.json") {
        Some(cfg) => [t("pubspec.yaml"), t("pubspec.lock")]
            .iter()
            .flatten()
            .all(|x| *x <= cfg),
        None => false,
    }
}

/// MATE-086: `pub get` hung for 10 minutes once after it had downloaded everything; the second try
/// took a second. So a silent one is ended and tried once more.
const PUB_SILENT: Duration = Duration::from_secs(180);

/// `flutter pub get`, when the packages are not resolved yet.
fn pub_get(ctx: &AdapterContext, sink: &Sink) -> Result<(), AdapterError> {
    if pub_resolved(&ctx.project, ctx.flutter_root.as_deref()) {
        return Ok(());
    }
    let name = format!("flutter-pub:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("flutter-pub-{}.log", ctx.group.replace(':', "-")));
    for again in [false, true] {
        sink(Event::Phase {
            phase: Phase::Building,
            message: if again {
                "flutter pub get, second try: the first one did not go on"
            } else {
                "flutter pub get"
            }
            .into(),
        });
        let spec = tool_spec(ctx, &name, &log, vec!["pub".into(), "get".into()])?;
        match run_while_it_talks(&ctx.supervisor, spec, &log, PUB_SILENT)? {
            Some(0) => return Ok(()),
            Some(code) => {
                let why = tumr_adapter::testing::tail(&log, 12);
                return Err(AdapterError::BuildFailed {
                    summary: format!("flutter pub get ended with {code}: {why}"),
                    problems: Vec::new(),
                });
            }
            None => {}
        }
    }
    Err(AdapterError::Failed(format!(
        "`flutter pub get` stopped answering twice, for {} s each time; look at the internet connection and at {}",
        PUB_SILENT.as_secs(),
        log.display()
    )))
}

/// Runs a tool to its end: its exit code, or `None` when it wrote nothing for `silent` and was ended.
fn run_while_it_talks(
    supervisor: &tumr_supervisor::Supervisor,
    spec: ProcessSpec,
    log: &Path,
    silent: Duration,
) -> Result<Option<i32>, AdapterError> {
    let name = spec.name.clone();
    let _ = std::fs::write(log, b"");
    supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start {name}: {e}")))?;
    let size = || std::fs::metadata(log).map_or(0, |m| m.len());
    let (mut last, mut since) = (size(), Instant::now());
    loop {
        let st = supervisor.status(&name);
        match st.as_ref().map(|s| s.state) {
            Some(RunState::Running | RunState::Restarting) => {}
            _ if tumr_adapter::was_stopped(st.as_ref()) => return Err(AdapterError::Stopped),
            _ => return Ok(Some(st.and_then(|s| s.exit_code).unwrap_or(-1))),
        }
        if size() != last {
            (last, since) = (size(), Instant::now());
        }
        if since.elapsed() > silent {
            supervisor.stop(&name);
            let _ = supervisor.wait_exit(&name, Duration::from_secs(5));
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// The app's own Dart package (`name:` in `pubspec.yaml`), for stack lines like `package:app/a.dart`.
fn package_name(root: &Path) -> String {
    std::fs::read_to_string(root.join("pubspec.yaml"))
        .unwrap_or_default()
        .lines()
        .find_map(|l| l.strip_prefix("name:"))
        .map(|n| n.trim().trim_matches(['"', '\'']).to_string())
        .unwrap_or_default()
}

/// `dart.exe` + arguments that run the Flutter tool snapshot directly, when the SDK has prepared
/// it (`bin/cache/flutter_tools.stamp` is written after the snapshot is built).
#[must_use]
pub fn direct_tool(root: &Path) -> Option<(PathBuf, Vec<String>)> {
    let cache = root.join("bin").join("cache");
    let dart = cache.join("dart-sdk").join("bin").join("dart.exe");
    let snapshot = cache.join("flutter_tools.snapshot");
    let packages = root
        .join("packages")
        .join("flutter_tools")
        .join(".dart_tool")
        .join("package_config.json");
    let stamp = cache.join("flutter_tools.stamp");
    (dart.is_file() && packages.is_file() && stamp.is_file() && snapshot.is_file()).then(|| {
        (
            dart,
            vec![
                format!("--packages={}", packages.display()),
                snapshot.display().to_string(),
            ],
        )
    })
}

/// TB-25: the Gradle project properties of the environment (`ORG_GRADLE_PROJECT_…`: the signing
/// key, no SDK downloads) as the tool's own arguments. Dart writes every variable name in
/// capitals on Windows, so Gradle, started by the tool, does not know them any more.
fn gradle_properties(ctx: &AdapterContext) -> Vec<String> {
    let knows = ctx.flutter_root.as_ref().is_some_and(|r| {
        std::fs::read_to_string(
            r.join("packages/flutter_tools/lib/src/runner/flutter_command.dart"),
        )
        .is_ok_and(|t| t.contains("android-project-arg"))
    });
    if knows {
        project_args(&ctx.env)
    } else {
        Vec::new()
    }
}

fn project_args(env: &HashMap<String, String>) -> Vec<String> {
    let mut v: Vec<String> = env
        .iter()
        .filter_map(|(k, v)| {
            let name = k.strip_prefix("ORG_GRADLE_PROJECT_")?;
            Some(format!("--android-project-arg={name}={v}"))
        })
        .collect();
    v.sort();
    v
}

/// A call of the Flutter tool in the project's isolated environment.
fn tool_spec(
    ctx: &AdapterContext,
    name: &str,
    log: &Path,
    args: Vec<String>,
) -> Result<ProcessSpec, AdapterError> {
    let flutter = ctx
        .flutter_root
        .as_ref()
        .map(|r| r.join("bin").join("flutter.bat"))
        .filter(|p| p.is_file())
        .ok_or_else(|| {
            AdapterError::Missing("Flutter SDK (run `tumr install` for this project)".into())
        })?;
    // the prepared tool snapshot starts ~1.5 s faster than flutter.bat (which first checks
    // whether the snapshot is stale); the batch file stays the path when it is not prepared
    let (program, args) = match ctx.flutter_root.as_deref().and_then(direct_tool) {
        Some((dart, mut pre)) => {
            pre.extend(args);
            (dart, pre)
        }
        None => (flutter, args),
    };
    let mut spec = ProcessSpec::new(name, program, log).args(args);
    spec.env.clone_from(&ctx.env);
    if let Some(j) = &ctx.jdk_home {
        spec.env.insert("JAVA_HOME".into(), j.display().to_string());
    }
    spec.env
        .insert("ANDROID_HOME".into(), ctx.sdk.display().to_string());
    spec.env
        .insert("ANDROID_SDK_ROOT".into(), ctx.sdk.display().to_string());
    // OPT-141: the template asks for 8 GB
    tumr_adapter::heap::fit(&mut spec.env, &ctx.project.join("android"), &ctx.log_dir);
    spec.cwd = Some(ctx.project.clone());
    spec.group = Some(ctx.group.clone());
    Ok(spec)
}

fn launch_tool(
    ctx: &AdapterContext,
    sink: &Sink,
    attach: Option<(&str, &str)>,
    apk: Option<&Path>,
) -> Result<Session, AdapterError> {
    let name = format!("flutter:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("flutter-{}.log", ctx.group.replace(':', "-")));
    let mut args: Vec<String> = match attach {
        // (package, VM service URL on the host)
        Some((pkg, url)) => [
            "attach",
            "--machine",
            "-d",
            ctx.device.serial.as_str(),
            "--app-id",
            pkg,
            "--debug-url",
            url,
        ]
        .iter()
        .map(ToString::to_string)
        .collect(),
        None => [
            "run",
            "--machine",
            "--debug",
            "-d",
            ctx.device.serial.as_str(),
        ]
        .iter()
        .map(ToString::to_string)
        .collect(),
    };
    if attach.is_none() {
        // AUD-P0-1: `--machine` builds the app with structured errors on (for IDEs, which read
        // `Flutter.Error` events); then Flutter prints no errors at all, and a red error screen
        // reaches nobody. Printed errors are what the runtime reads.
        args.push("--dart-define=flutter.inspector.structuredErrors=false".into());
        args.extend(gradle_properties(ctx));
    }
    if attach.is_none() && pub_resolved(&ctx.project, ctx.flutter_root.as_deref()) {
        args.push("--no-pub".into());
    }
    // AC-CLI-01: no native change since the last build → install that APK and sync the current
    // Dart code into it, instead of a Gradle build on every start
    if let Some(apk) = apk.filter(|_| attach.is_none()) {
        sink(Event::Phase {
            phase: Phase::Building,
            message: format!(
                "reusing {} (no native changes since it was built)",
                apk.display()
            ),
        });
        args.push("--use-application-binary".into());
        args.push(apk.display().to_string());
    }
    let spec = tool_spec(ctx, &name, &log, args)?;
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!(
            "flutter {} --machine -d {}",
            if attach.is_some() { "attach" } else { "run" },
            ctx.device.serial
        ),
    });
    let (_pid, stdin, stdout) = ctx
        .supervisor
        .start_piped(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start Flutter: {e}")))?;
    let state: State = Arc::default();
    let (root, s2, st2) = (ctx.project.clone(), sink.clone(), state.clone());
    std::thread::Builder::new()
        .name("tumr-flutter-reader".into())
        .spawn(move || reader(stdout, root, s2, st2))
        .map_err(|e| AdapterError::Failed(e.to_string()))?;
    Ok(Session {
        attached: false,
        name,
        log,
        stdin,
        state,
        next_id: 1,
    })
}

/// The app's VM service URL from its log line
/// `The Dart VM service is listening on http://127.0.0.1:41931/MnsHt2taLio=/` → (port, path).
#[must_use]
pub fn vm_service(line: &str) -> Option<(u16, String)> {
    let at = line.find("http://127.0.0.1:")? + "http://127.0.0.1:".len();
    let rest = &line[at..];
    let end = rest.find('/')?;
    let port = rest[..end].parse().ok()?;
    let path = rest[end..].split_whitespace().next()?.to_string();
    path.chars()
        .all(|c| c.is_ascii_alphanumeric() || "/=_-".contains(c))
        .then_some((port, path))
}

/// Fast path: the device has the exact APK → launch it, find its VM service in the log and attach
/// the tool to that address (no install, no discovery race).
fn attach_app(ctx: &AdapterContext, sink: &Sink, package: &str) -> Option<Session> {
    let apk = current_apk(ctx)?;
    if !tumr_device::app::installed_same(ctx.device.adb.port, &ctx.device.serial, package, &apk) {
        return None;
    }
    sink(Event::Phase {
        phase: Phase::Launching,
        message: format!("{package} on the device matches the last build — attaching (no install)"),
    });
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    let component = cached_component(&apk, || {
        tumr_device::app::launcher_activity(port, serial, package).ok()
    })?;
    sink(Event::Phase {
        phase: Phase::Launching,
        message: package.to_string(),
    });
    // one round trip for force-stop + the launch instead of three (resolve-activity, force-stop,
    // am start): PRV-012, each round trip costs seconds under host load
    let out = tumr_device::adb::shell(
        port,
        serial,
        &format!("am force-stop {package}; am start -W -n {component}"),
    )
    .unwrap_or_else(|e| e.to_string());
    let (ok, ..) = tumr_device::app::parse_am_start(&out);
    // TB-104: a busy Android says "timeout" for an app that is on its way: its log decides
    if !ok && !tumr_device::app::transient_launch_failure(&out) {
        return None;
    }
    // the app logs its VM service address right after start; an emulator that has just started
    // needs longer for it
    let busy = tumr_device::load::now(port, serial).is_some_and(tumr_device::load::Load::busy);
    let limit = Duration::from_secs(if busy { 60 } else { 15 });
    let start = Instant::now();
    let (dev_port, path) = loop {
        if start.elapsed() > limit {
            sink(Event::Phase {
                phase: Phase::Building,
                message: "the app did not announce its VM service; running it instead".into(),
            });
            return None;
        }
        std::thread::sleep(Duration::from_millis(250));
        let Some(pid) = tumr_device::app::pid(port, serial, package) else {
            continue;
        };
        let log =
            tumr_device::adb::shell(port, serial, &format!("logcat -d --pid={pid} -s flutter:I"))
                .unwrap_or_default();
        if let Some(found) = log.lines().rev().find_map(vm_service) {
            break found;
        }
    };
    // the device-side address: `flutter attach` forwards the port itself
    let url = format!("http://127.0.0.1:{dev_port}{path}");
    let mut s = launch_tool(ctx, sink, Some((package, &url)), None).ok()?;
    s.attached = true;
    if !attached(&s.state, busy) {
        sink(Event::Phase {
            phase: Phase::Building,
            message: "attach did not connect; running the app instead".into(),
        });
        ctx.supervisor.stop(&s.name);
        let _ = ctx.supervisor.wait_exit(&s.name, Duration::from_secs(5));
        return None;
    }
    Some(s)
}

/// TB-122: waits until the tool has the app. It first says that it found the app, then sends its
/// files: 40 s and more on an emulator that has just started. So it may take its time once it has
/// said something; a tool that says nothing is given up sooner, as the next try worked at once.
fn attached(state: &State, busy: bool) -> bool {
    let silent = Duration::from_secs(if busy { 60 } else { 30 });
    match wait(state, silent, |st| {
        (st.started || st.app_id.is_some()).then_some(st.started)
    }) {
        Ok(true) => true,
        Ok(false) => wait(state, SENDS_FILES, |st| st.started.then_some(())).is_ok(),
        Err(_) => false,
    }
}

/// How long the tool may send files to an app it has found.
const SENDS_FILES: Duration = Duration::from_secs(150);

/// Starts the tool and waits for `app.started` ([`attach_app`] first, [`launch_tool`] otherwise).
fn run_app(ctx: &AdapterContext, sink: &Sink, package: &str) -> Result<Session, AdapterError> {
    let cpus =
        tumr_device::target_check::device_abis(ctx.device.adb.port, ctx.device.serial.as_str());
    // OPT-117: the emulator's APK and the phone's take turns in the same place
    if let Some(cpu) = cpus
        .iter()
        .find(|c| target_platform(std::slice::from_ref(*c)).is_some())
    {
        tumr_adapter::per_cpu::bring_back(
            &ctx.project.join(APK),
            &[KEY_NOTE, FLUTTER_NOTE],
            &ctx.project.join("build"),
            cpu,
            |apk| made_for(apk, &cpus),
        );
    }
    if signing::no_icon(&ctx.env) {
        return run_without_icon(ctx, sink, package, &cpus);
    }
    if current_apk(ctx).is_some_and(|apk| made_for(&apk, &cpus)) {
        if let Some(s) = attach_app(ctx, sink, package) {
            return Ok(s);
        }
    }
    let (apk, installed) = put_in_place(ctx, sink, package)?;
    if let Some(id) = installed {
        // never `flutter run` here: it installs again, and uninstalls when that fails
        return attach_app(ctx, sink, &id).ok_or_else(|| {
            let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
            if tumr_device::app::runs(port, serial, &id) == Some(false) {
                return closed(ctx, sink, &id);
            }
            AdapterError::LaunchFailed(format!(
                "{id} is installed but did not answer after its start; run it again"
            ))
        });
    }
    let mut watch = AppWatch::new(ctx, package);
    let s = launch_tool(ctx, sink, None, apk.as_deref())?;
    let r = loop {
        let r = wait(&s.state, Duration::from_secs(1), |st| {
            st.started.then_some(())
        });
        let (over, waiting) = {
            let st = s.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            (st.eof, st.stage == Stage::Installing)
        };
        if r.is_ok() || over || watch.begun.elapsed() > START_TIMEOUT {
            break r;
        }
        match watch.look(ctx, waiting) {
            Seen::Fine => {}
            Seen::NotFound => return find_app(ctx, sink, &s, package, apk.is_none()),
            Seen::Gone => {
                ctx.supervisor.stop(&s.name);
                return Err(closed(ctx, sink, package));
            }
        }
    };
    if let Err(why) = r {
        let (stage, problems) = {
            let st = s.state.0.lock().unwrap_or_else(PoisonError::into_inner);
            (st.stage, st.problems.clone())
        };
        // TB-50: built and installed, then the app closed at once and the tool ended with it
        let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
        if stage != Stage::Building
            && problems.is_empty()
            && tumr_device::app::is_installed(port, serial, package)
            && tumr_device::app::runs(port, serial, package) == Some(false)
        {
            ctx.supervisor.stop(&s.name);
            return Err(closed(ctx, sink, package));
        }
        ctx.supervisor.stop(&s.name);
        // the Android build writes to stderr (the tool's log): its summary and compiler lines
        let _ = ctx.supervisor.wait_exit(&s.name, Duration::from_secs(5));
        if more_memory(ctx, &s.log, sink) {
            return run_app(ctx, sink, package);
        }
        return Err(build_error(ctx, &s.log, problems, why));
    }
    if apk.is_none() {
        note_key(ctx);
    }
    Ok(s)
}

/// TB-50: the app was started and closed at once; the event lets the Core read its crash.
fn closed(ctx: &AdapterContext, sink: &Sink, package: &str) -> AdapterError {
    sink(Event::AppStarted {
        package: package.to_string(),
        pid: None,
    });
    let why = tumr_device::app::why_gone(ctx.device.adb.port, &ctx.device.serial, package)
        .unwrap_or_else(|| "the device log gives no reason".into());
    AdapterError::LaunchFailed(format!("{package} closed right after its start; {why}"))
}

/// What the app does on the device while the tool waits for it.
#[derive(Debug, PartialEq, Eq)]
enum Seen {
    Fine,
    /// TB-52: it runs, but the tool does not find it.
    NotFound,
    /// TB-50: it was installed and has no process.
    Gone,
}

/// Watches the app itself while the Flutter tool installs, starts and looks for it: the tool
/// waits without end when the app's start message is lost or the app closes at once.
struct AppWatch {
    package: String,
    begun: Instant,
    /// The process of an older copy, still running while the tool installs.
    old_pid: Option<u32>,
    was_installed: bool,
    alive: Option<Instant>,
    gone: Option<Instant>,
}

impl AppWatch {
    fn new(ctx: &AdapterContext, package: &str) -> Self {
        let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
        Self {
            package: package.to_string(),
            begun: Instant::now(),
            old_pid: tumr_device::app::pid(port, serial, package),
            was_installed: tumr_device::app::is_installed(port, serial, package),
            alive: None,
            gone: None,
        }
    }

    /// `waiting`: the tool has begun to install and has not found the app yet.
    fn look(&mut self, ctx: &AdapterContext, waiting: bool) -> Seen {
        if !waiting {
            (self.alive, self.gone) = (None, None);
            return Seen::Fine;
        }
        let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
        let pid = tumr_device::app::pid(port, serial, &self.package);
        let new = pid.is_some() && pid != self.old_pid;
        // a phone may ask its owner before the install: no process is normal until then
        let missing = !new
            && !self.was_installed
            && tumr_device::app::runs(port, serial, &self.package) == Some(false)
            && tumr_device::app::is_installed(port, serial, &self.package);
        self.note(new, missing, Instant::now())
    }

    fn note(&mut self, new: bool, missing: bool, now: Instant) -> Seen {
        self.alive = new.then(|| self.alive.unwrap_or(now));
        self.gone = missing.then(|| self.gone.unwrap_or(now));
        let over = |since: Option<Instant>, most| {
            since.is_some_and(|t| now.saturating_duration_since(t) > most)
        };
        if over(self.alive, NOT_FOUND) {
            Seen::NotFound
        } else if over(self.gone, GONE) {
            Seen::Gone
        } else {
            Seen::Fine
        }
    }
}

/// TB-52: the app runs, but the tool waits for a start message it missed: end the tool, start
/// the app again and connect to the address it announces.
fn find_app(
    ctx: &AdapterContext,
    sink: &Sink,
    tool: &Session,
    package: &str,
    built: bool,
) -> Result<Session, AdapterError> {
    sink(Event::Phase {
        phase: Phase::Launching,
        message: format!(
            "{package} runs, but Flutter's tool has not found it; connecting to it directly"
        ),
    });
    ctx.supervisor.stop(&tool.name);
    let _ = ctx.supervisor.wait_exit(&tool.name, Duration::from_secs(5));
    if built {
        note_key(ctx);
    }
    attach_app(ctx, sink, package).ok_or_else(|| {
        AdapterError::LaunchFailed(format!(
            "{package} is installed and runs, but its Dart service did not answer, so it cannot be connected; run it again"
        ))
    })
}

/// A failed Android build: the problems so far and the compiler's in the tool's log.
fn build_error(
    ctx: &AdapterContext,
    log: &Path,
    mut problems: Vec<Problem>,
    why: String,
) -> AdapterError {
    let text = std::fs::read(log).map_or_else(
        |_| String::new(),
        |b| String::from_utf8_lossy(&b).into_owned(),
    );
    for p in text.lines().filter_map(|l| parse_line(l, &ctx.project)) {
        if !problems.contains(&p) {
            problems.push(p);
        }
    }
    let summary = tumr_adapter::problems::gradle_failure(&text).unwrap_or(why);
    if problems.is_empty() {
        problems.push(Problem {
            severity: Severity::Error,
            message: summary.clone(),
            file: None,
            line: None,
            column: None,
            source: "gradle".into(),
        });
    }
    AdapterError::BuildFailed { summary, problems }
}

/// TB-25: when Android refuses an update (another signing key, an older version, no space), the
/// Flutter tool uninstalls the app, with its data, and installs again. TUMR never does that. So
/// an app that is on the device already is built and installed here, and the tool only attaches.
/// Returns the current APK, if there is one, and the app's id when it is on the device now. If not,
/// the tool installs by itself: nothing is there that could be lost.
fn put_in_place(
    ctx: &AdapterContext,
    sink: &Sink,
    package: &str,
) -> Result<(Option<PathBuf>, Option<String>), AdapterError> {
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    // the APK's own id: a debug build may add a suffix to the one in the build script
    let id_of = |apk: &Path| {
        tumr_device::app::find_aapt2(&ctx.sdk)
            .and_then(|a| tumr_device::app::apk_package(&a, apk).ok())
            .unwrap_or_else(|| package.to_string())
    };
    // an APK built for another CPU (the emulator's) does not run here
    let cpus = tumr_device::target_check::device_abis(port, serial);
    let ready = current_apk(ctx).filter(|apk| made_for(apk, &cpus));
    let known = ready.is_some() || !renames_debug_builds(&ctx.project);
    let id = ready.as_deref().map_or_else(|| package.to_string(), id_of);
    // no answer counts as "installed": the careful way costs a few seconds only
    let there = tumr_device::adb::shell(port, serial, &format!("pm list packages {id}")).map_or(
        true,
        |o| {
            o.lines()
                .any(|l| l.trim().strip_prefix("package:") == Some(id.as_str()))
        },
    );
    if known && !there {
        return Ok((ready, None));
    }
    let apk = match ready {
        Some(a) => a,
        None => build_apk(ctx, sink, &cpus)?,
    };
    let id = id_of(&apk);
    if !tumr_device::app::installed_same(port, serial, &id, &apk) {
        sink(Event::Phase {
            phase: Phase::Installing,
            message: apk.display().to_string(),
        });
        signing::install(ctx, &id, &apk)?;
    }
    Ok((Some(apk), Some(id)))
}

/// Whether the build script may give debug builds another package id.
fn renames_debug_builds(root: &Path) -> bool {
    ["build.gradle.kts", "build.gradle"].iter().any(|f| {
        std::fs::read_to_string(root.join("android").join("app").join(f))
            .is_ok_and(|t| t.contains("applicationIdSuffix") || t.contains("productFlavors"))
    })
}

/// `flutter build apk --debug` for the device's CPU; the same build `flutter run` makes.
fn build_apk(ctx: &AdapterContext, sink: &Sink, cpus: &[String]) -> Result<PathBuf, AdapterError> {
    let mut args = vec![
        "apk".to_string(),
        "--debug".into(),
        "--dart-define=flutter.inspector.structuredErrors=false".into(),
    ];
    if let Some(p) = target_platform(cpus) {
        args.push(format!("--target-platform={p}"));
    }
    let apk = flutter_build(ctx, sink, args, APK)?;
    note_key(ctx);
    Ok(apk)
}

/// TMW-04: `flutter run` refuses an app without a launcher entry. So Gradle builds it, as in
/// [`flutter_build`] but with the script that removes the entry; TUMR installs it, and the tool
/// connects to the running app.
fn run_without_icon(
    ctx: &AdapterContext,
    sink: &Sink,
    package: &str,
    cpus: &[String],
) -> Result<Session, AdapterError> {
    let apk = match current_apk(ctx).filter(|apk| made_for(apk, cpus)) {
        Some(apk) => apk,
        None => build_without_icon(ctx, sink, cpus)?,
    };
    let id = tumr_device::app::find_aapt2(&ctx.sdk)
        .and_then(|a| tumr_device::app::apk_package(&a, &apk).ok())
        .unwrap_or_else(|| package.to_string());
    let (port, serial) = (ctx.device.adb.port, ctx.device.serial.as_str());
    if !tumr_device::app::installed_same(port, serial, &id, &apk) {
        sink(Event::Phase {
            phase: Phase::Installing,
            message: apk.display().to_string(),
        });
        signing::install(ctx, &id, &apk)?;
    }
    attach_app(ctx, sink, &id).ok_or_else(|| {
        if tumr_device::app::runs(port, serial, &id) == Some(false) {
            return closed(ctx, sink, &id);
        }
        AdapterError::LaunchFailed(format!(
            "{id} is installed but did not answer after its start; run it again"
        ))
    })
}

fn build_without_icon(
    ctx: &AdapterContext,
    sink: &Sink,
    cpus: &[String],
) -> Result<PathBuf, AdapterError> {
    let platform = target_platform(cpus).unwrap_or("android-x64");
    let platform = format!("--target-platform={platform}");
    // the tool writes what Gradle needs (the SDK's place, the plugins), and builds nothing
    let what = ["apk", "--debug", "--config-only", &platform].map(String::from);
    run_build(ctx, sink, what.to_vec())?;
    let mut side = ctx.clone();
    side.project = ctx.project.join("android");
    let args = [
        platform.replace("--", "-P"),
        "-Ptarget=lib/main.dart".into(),
        "-Pbase-application-name=android.app.Application".into(),
        "-Pdart-obfuscation=false".into(),
        "-Ptrack-widget-creation=true".into(),
        "-Ptree-shake-icons=false".into(),
    ];
    let name = format!("flutter-gradle:{}", ctx.group);
    let log = ctx.log_dir.join(format!(
        "flutter-gradle-{}.log",
        ctx.group.replace(':', "-")
    ));
    let mut spec = tool_spec(ctx, &name, &log, Vec::new())?;
    spec.program = side.project.join("gradlew.bat");
    spec.args = ["--console=plain".to_string()]
        .into_iter()
        .chain(signing::icon_args(&ctx.env, &ctx.log_dir))
        .chain([":app:assembleDebug".to_string()])
        .chain(args)
        .collect();
    spec.cwd = Some(side.project);
    sink(Event::Phase {
        phase: Phase::Building,
        message: "gradlew :app:assembleDebug (without an icon on the home screen)".into(),
    });
    follow_build(ctx, sink, spec, &log)?;
    let apk = ctx.project.join(APK);
    if !apk.is_file() {
        return Err(AdapterError::Failed(format!(
            "the build succeeded but {APK} is not there"
        )));
    }
    note_key(ctx);
    Ok(apk)
}

/// The Flutter tool's name for the device's CPU.
fn target_platform(cpus: &[String]) -> Option<&'static str> {
    cpus.iter().find_map(|c| match c.as_str() {
        "arm64-v8a" => Some("android-arm64"),
        "armeabi-v7a" => Some("android-arm"),
        "x86_64" => Some("android-x64"),
        _ => None,
    })
}

/// `flutter build …`; `makes` is the file it leaves in the project.
fn flutter_build(
    ctx: &AdapterContext,
    sink: &Sink,
    what: Vec<String>,
    makes: &str,
) -> Result<PathBuf, AdapterError> {
    run_build(ctx, sink, what)?;
    let made = ctx.project.join(makes);
    if made.is_file() {
        return Ok(made);
    }
    Err(AdapterError::Failed(format!(
        "the build succeeded but {makes} is not there"
    )))
}

/// `flutter build …`, to its end.
fn run_build(ctx: &AdapterContext, sink: &Sink, what: Vec<String>) -> Result<(), AdapterError> {
    let name = format!("flutter-build:{}", ctx.group);
    let log = ctx
        .log_dir
        .join(format!("flutter-build-{}.log", ctx.group.replace(':', "-")));
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!("flutter build {}", what[..2.min(what.len())].join(" ")),
    });
    let mut args = vec!["build".to_string()];
    let gradle = what.first().is_some_and(|w| w != "bundle");
    args.extend(what);
    if gradle {
        args.extend(gradle_properties(ctx));
    }
    if pub_resolved(&ctx.project, ctx.flutter_root.as_deref()) {
        args.push("--no-pub".into());
    }
    let spec = tool_spec(ctx, &name, &log, args)?;
    follow_build(ctx, sink, spec, &log)
}

/// OPT-141: the failed build ran out of TUMR's limit; the next one has the project's own value.
fn more_memory(ctx: &AdapterContext, log: &Path, sink: &Sink) -> bool {
    let text = std::fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    tumr_adapter::heap::own_value_instead(ctx, &ctx.project.join("android"), &text, sink)
}

/// [`follow_once`]; OPT-141: once more with the project's own memory when TUMR's was not enough.
fn follow_build(
    ctx: &AdapterContext,
    sink: &Sink,
    mut spec: ProcessSpec,
    log: &Path,
) -> Result<(), AdapterError> {
    match follow_once(ctx, sink, spec.clone(), log) {
        Err(AdapterError::BuildFailed { .. }) if more_memory(ctx, log, sink) => {
            match ctx.env.get("GRADLE_OPTS") {
                Some(own) => spec.env.insert("GRADLE_OPTS".into(), own.clone()),
                None => spec.env.remove("GRADLE_OPTS"),
            };
            follow_once(ctx, sink, spec, log)
        }
        r => r,
    }
}

/// Runs a build to its end; a failure comes with the problems in its log.
fn follow_once(
    ctx: &AdapterContext,
    sink: &Sink,
    spec: ProcessSpec,
    log: &Path,
) -> Result<(), AdapterError> {
    let name = spec.name.clone();
    ctx.supervisor
        .start(spec)
        .map_err(|e| AdapterError::Failed(format!("cannot start the build: {e}")))?;
    let begun = Instant::now();
    let code = loop {
        let st = ctx.supervisor.status(&name);
        match st.as_ref().map(|s| s.state) {
            Some(RunState::Running | RunState::Restarting) => {}
            _ if tumr_adapter::was_stopped(st.as_ref()) => return Err(AdapterError::Stopped),
            _ => break st.and_then(|s| s.exit_code),
        }
        if begun.elapsed() > START_TIMEOUT {
            ctx.supervisor.stop(&name);
            break None;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if code != Some(0) {
        let why = format!("the build ended with {code:?}; log: {}", log.display());
        let e = build_error(ctx, log, Vec::new(), why);
        if let AdapterError::BuildFailed { problems, .. } = &e {
            for p in problems {
                sink(Event::Problem(p.clone()));
            }
        }
        return Err(e);
    }
    sink(Event::Log {
        line: format!("build finished in {:.1} s", begun.elapsed().as_secs_f64()),
    });
    Ok(())
}

impl Adapter for Flutter {
    fn id(&self) -> &'static str {
        "flutter"
    }
    fn display_name(&self) -> &'static str {
        "Flutter"
    }
    fn frameworks(&self) -> &'static [Framework] {
        &[Framework::Flutter]
    }
    fn capabilities(&self) -> Capabilities {
        Capabilities {
            hot_reload: true,
            hot_restart: true,
            incremental_build: true,
            structured_build_events: true,
        }
    }

    fn validate(&self, ctx: &AdapterContext) -> Vec<Issue> {
        let mut v = Vec::new();
        if !ctx.project.join("pubspec.yaml").is_file() {
            v.push(Issue {
                message: "no pubspec.yaml in the project folder".into(),
                fix: "open the Flutter project's root folder".into(),
            });
        }
        if !ctx.project.join("android").is_dir() {
            v.push(Issue {
                message: "the project has no android folder".into(),
                fix: "run `flutter create --platforms android .` in the project".into(),
            });
        }
        if !ctx
            .flutter_root
            .as_ref()
            .is_some_and(|r| r.join("bin").join("flutter.bat").is_file())
        {
            v.push(Issue {
                message: "Flutter SDK is not installed".into(),
                fix: "run `tumr install` for this project".into(),
            });
        }
        if !ctx
            .jdk_home
            .as_ref()
            .is_some_and(|j| j.join("bin").join("java.exe").is_file())
        {
            v.push(Issue {
                message: "no JDK selected for the Android build".into(),
                fix: "run `tumr install` for this project".into(),
            });
        }
        v
    }

    /// Dart code → hot reload; assets → hot restart; dependencies and native code → full.
    fn change_kind(&self, rel: &str) -> Option<ReloadKind> {
        if rel.starts_with("lib/")
            && std::path::Path::new(rel)
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("dart"))
        {
            Some(ReloadKind::Hot)
        } else if rel.starts_with("assets/") || rel.starts_with("fonts/") {
            Some(ReloadKind::Restart)
        } else if rel == "pubspec.yaml" || rel == "pubspec.lock" || rel.starts_with("android/") {
            Some(ReloadKind::Full)
        } else {
            None
        }
    }

    fn build_release(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<Vec<PathBuf>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        [
            ("apk", "build/app/outputs/flutter-apk/app-release.apk"),
            (
                "appbundle",
                "build/app/outputs/bundle/release/app-release.aab",
            ),
        ]
        .into_iter()
        .map(|(what, file)| flutter_build(ctx, sink, vec![what.into(), "--release".into()], file))
        .collect()
    }

    fn test(
        &self,
        ctx: &AdapterContext,
        sink: &Sink,
    ) -> Result<tumr_adapter::testing::Tested, AdapterError> {
        if !ctx.project.join("test").is_dir() {
            return Ok(tumr_adapter::testing::Tested::default());
        }
        let log = ctx
            .log_dir
            .join(format!("flutter-test-{}.log", ctx.group.replace(':', "-")));
        let mut args = vec!["test".to_string(), "--machine".into()];
        if pub_resolved(&ctx.project, ctx.flutter_root.as_deref()) {
            args.push("--no-pub".into());
        }
        sink(Event::Phase {
            phase: Phase::Building,
            message: "flutter test".into(),
        });
        let spec = tool_spec(ctx, &format!("flutter-test:{}", ctx.group), &log, args)?;
        let code = tumr_adapter::testing::run_to_end(ctx, spec)?;
        let output = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
        let tested =
            tumr_adapter::testing::flutter(&output, &ctx.project, &package_name(&ctx.project));
        let none = tested == tumr_adapter::testing::Tested::default();
        if code == Some(0)
            || !tested.failures.is_empty()
            || none && output.contains("does not appear to contain any test files")
        {
            return Ok(tested);
        }
        let why = tumr_adapter::testing::tail(&log, 6);
        Err(AdapterError::BuildFailed {
            summary: format!("flutter test ended with {code:?}: {why}"),
            problems: Vec::new(),
        })
    }

    fn start(&self, ctx: &AdapterContext, sink: Sink) -> Result<Box<dyn RunningApp>, AdapterError> {
        if let Some(i) = self.validate(ctx).into_iter().next() {
            return Err(AdapterError::Missing(format!("{} ({})", i.message, i.fix)));
        }
        let package = application_id(&ctx.project).ok_or_else(|| {
            AdapterError::Missing("applicationId in android/app/build.gradle(.kts)".into())
        })?;
        pub_get(ctx, &sink)?;
        let s = run_app(ctx, &sink, &package)?;
        let mut app = FlutterApp {
            ctx: ctx.clone(),
            package: package.clone(),
            session: Some(s),
        };
        app.sync_after_attach(&sink);
        app.errors_to_console(&sink);
        let pid = tumr_device::app::pid(ctx.device.adb.port, &ctx.device.serial, &package);
        sink(Event::AppStarted { package, pid });
        Ok(Box::new(app))
    }

    fn validate_preview(&self, ctx: &AdapterContext) -> Vec<Issue> {
        preview::validate(ctx)
    }

    fn preview(
        &self,
        ctx: &AdapterContext,
        host: Arc<dyn PreviewHost>,
        sink: Sink,
    ) -> Result<Box<dyn RunningApp>, AdapterError> {
        preview::start(ctx, host, &sink)
    }
}

#[derive(Debug)]
struct FlutterApp {
    ctx: AdapterContext,
    package: String,
    session: Option<Session>,
}

impl FlutterApp {
    /// After the attach shortcut the app runs the code inside the installed APK. When `lib/`
    /// changed since that build, a hot restart loads the current code, so what the user and the
    /// agent see matches the editor (PRV-015). A failed restart (e.g. a compile error) leaves the
    /// app running and reports its problems; the next save or reload tries again.
    fn sync_after_attach(&mut self, sink: &Sink) {
        let attached = self.session.as_ref().is_some_and(|s| s.attached);
        let stale = reusable_apk(&self.ctx.project)
            .is_none_or(|apk| sources_newer_than(&self.ctx.project, &apk));
        if !attached || !stale {
            return;
        }
        sink(Event::Phase {
            phase: Phase::Reloading,
            message:
                "the installed build is older than lib/ — hot restart to load the current code"
                    .into(),
        });
        if let Some(s) = self.session.as_mut() {
            s.attached = false;
        }
        if let Err(e) = self.reload(ReloadKind::Restart, sink) {
            sink(Event::Log {
                line: format!("hot restart after attach failed: {e}"),
            });
        }
    }
}

impl FlutterApp {
    /// AUD-P0-1: with "structured errors" on (as after `flutter attach` to an app the tool did
    /// not start), Flutter reports a framework error only as a VM service event and prints
    /// nothing, so the app shows a red screen while no problem is reported. Turning it off makes
    /// every error print its full block, which [`problem_from_log`] reads. Best effort: an app
    /// without the extension simply answers with an error.
    fn errors_to_console(&mut self, sink: &Sink) {
        let Some((id, app_id, state)) = self.session.as_mut().and_then(|s| {
            let app_id = s
                .state
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .app_id
                .clone()?;
            let id = s.next_id;
            s.next_id += 1;
            Some((id, app_id, s.state.clone()))
        }) else {
            return;
        };
        let line = extension_request(
            id,
            &app_id,
            "ext.flutter.inspector.structuredErrors",
            &json!({ "enabled": "false" }),
        );
        if self.send(&line).is_ok() {
            let answer = wait(&state, Duration::from_secs(5), |st| st.replies.remove(&id));
            let text = match answer {
                Ok((_, Some(e))) => format!("structured errors not switched off: {e}"),
                Ok((r, None)) => format!("structured errors off: {}", r.unwrap_or(Value::Null)),
                Err(e) => format!("structured errors not switched off: {e}"),
            };
            sink(Event::Log { line: text });
        }
    }

    fn send(&mut self, line: &str) -> Result<(), AdapterError> {
        let s = self
            .session
            .as_mut()
            .ok_or_else(|| AdapterError::Failed("the Flutter tool is not running".into()))?;
        writeln!(s.stdin, "{line}")
            .and_then(|()| s.stdin.flush())
            .map_err(|e| AdapterError::Failed(format!("Flutter tool: {e}")))
    }

    fn end_tool(&mut self) {
        if let Some(mut s) = self.session.take() {
            let app_id = s
                .state
                .0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .app_id
                .clone();
            if let Some(a) = app_id {
                let id = s.next_id;
                let _ = writeln!(s.stdin, "{}", stop_request(id, &a));
                let _ = s.stdin.flush();
                let _ = wait(&s.state, Duration::from_secs(10), |st| {
                    st.replies.contains_key(&id).then_some(())
                });
            }
            drop(s.stdin);
            let _ = self
                .ctx
                .supervisor
                .wait_exit(&s.name, Duration::from_secs(10));
            self.ctx.supervisor.stop(&s.name);
        }
    }
}

impl RunningApp for FlutterApp {
    fn package(&self) -> &str {
        &self.package
    }

    fn reload(&mut self, kind: ReloadKind, sink: &Sink) -> Result<Duration, AdapterError> {
        let start = Instant::now();
        if kind == ReloadKind::Full {
            sink(Event::Phase {
                phase: Phase::Reloading,
                message: "full rebuild (flutter run again)".into(),
            });
            self.end_tool();
            self.session = Some(run_app(&self.ctx, sink, &self.package)?);
            self.sync_after_attach(sink);
        } else {
            let full = kind == ReloadKind::Restart;
            let (id, app_id, state) = {
                let s = self.session.as_mut().ok_or_else(|| {
                    AdapterError::Failed("the Flutter tool is not running".into())
                })?;
                let app_id = s
                    .state
                    .0
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .app_id
                    .clone()
                    .ok_or_else(|| AdapterError::Failed("no Flutter app id yet".into()))?;
                let id = s.next_id;
                s.next_id += 1;
                (id, app_id, s.state.clone())
            };
            // compile errors of a reload go to the tool's stderr (its log): remember where it ends
            let log = self.session.as_ref().map(|s| s.log.clone());
            let log_pos = log
                .as_ref()
                .and_then(|l| std::fs::metadata(l).ok())
                .map_or(0, |m| m.len());
            sink(Event::Phase {
                phase: Phase::Reloading,
                message: if full { "hot restart" } else { "hot reload" }.into(),
            });
            self.send(&restart_request(id, &app_id, full))?;
            let (result, error) = wait(&state, RELOAD_TIMEOUT, |st| st.replies.remove(&id))
                .map_err(AdapterError::Failed)?;
            if let Some(e) = error {
                return Err(AdapterError::Failed(format!("Flutter: {e}")));
            }
            let r = result.unwrap_or(Value::Null);
            let code = r["code"].as_i64().unwrap_or(0);
            let message = r["message"].as_str().unwrap_or_default().to_string();
            if code != 0 {
                // give the tool a moment to flush stderr, then read what the reload added
                std::thread::sleep(Duration::from_millis(200));
                let added = log
                    .as_ref()
                    .and_then(|l| std::fs::read(l).ok())
                    .map(|b| {
                        let from = usize::try_from(log_pos).unwrap_or(0).min(b.len());
                        String::from_utf8_lossy(&b[from..]).into_owned()
                    })
                    .unwrap_or_default();
                let mut problems: Vec<Problem> = Vec::new();
                for p in message
                    .lines()
                    .chain(added.lines())
                    .filter_map(|l| parse_line(l, &self.ctx.project))
                {
                    if !problems.contains(&p) {
                        problems.push(p);
                    }
                }
                if problems.is_empty() {
                    problems.push(Problem {
                        severity: Severity::Error,
                        message: message.clone(),
                        file: None,
                        line: None,
                        column: None,
                        source: "flutter".into(),
                    });
                }
                for p in &problems {
                    sink(Event::Problem(p.clone()));
                }
                return Err(AdapterError::BuildFailed {
                    summary: message,
                    problems,
                });
            }
            sink(Event::Log { line: message });
        }
        if kind != ReloadKind::Hot {
            // a restart starts a new isolate with the tool's default again
            self.errors_to_console(sink);
        }
        let took = start.elapsed();
        sink(Event::Reloaded {
            kind,
            ms: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
        });
        Ok(took)
    }

    fn is_alive(&mut self) -> bool {
        let tool = self
            .session
            .as_ref()
            .is_some_and(|s| self.ctx.supervisor.is_running(&s.name));
        tool && tumr_device::app::pid(
            self.ctx.device.adb.port,
            &self.ctx.device.serial,
            &self.package,
        )
        .is_some()
    }

    fn stop(mut self: Box<Self>) {
        self.end_tool();
        let _ = tumr_device::app::force_stop(
            self.ctx.device.adb.port,
            &self.ctx.device.serial,
            &self.package,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MATE-086: a tool that says nothing any more is ended; one that ends by itself is not.
    #[test]
    fn a_tool_that_found_the_app_may_take_its_time() {
        let state: State = Arc::default();
        let tell = state.clone();
        std::thread::spawn(move || {
            tell.0.lock().unwrap().app_id = Some("a1".into());
            tell.1.notify_all();
            std::thread::sleep(Duration::from_millis(300));
            tell.0.lock().unwrap().started = true;
            tell.1.notify_all();
        });
        assert!(attached(&state, false));
        // it ended without the app
        let gone: State = Arc::default();
        gone.0.lock().unwrap().eof = true;
        assert!(!attached(&gone, true));
    }

    #[test]
    fn a_silent_tool_is_ended() {
        let dir = std::env::temp_dir().join(format!("tumr-silent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let sup = tumr_supervisor::Supervisor::default();
        let run = |name: &str, command: &str| {
            let log = dir.join(format!("{name}.log"));
            let spec = ProcessSpec::new(name, "cmd.exe", &log).args(["/c", command]);
            let begun = Instant::now();
            let end = run_while_it_talks(&sup, spec, &log, Duration::from_secs(2)).unwrap();
            (end, begun.elapsed())
        };
        assert_eq!(run("quick", "echo done").0, Some(0));
        assert_eq!(run("fails", "exit 7").0, Some(7));
        let (end, took) = run("hangs", "echo began & ping -n 30 127.0.0.1 >nul");
        assert_eq!(end, None);
        assert!(took < Duration::from_secs(20), "{took:?}");
        // a line each second is work, also when it takes longer than the limit
        assert_eq!(run("talks", "ping -n 5 127.0.0.1").0, Some(0));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// TB-25: Dart upper-cases variable names, so Gradle's properties travel as arguments.
    /// TB-52, TB-50: the tool may wait for an app it will never find.
    /// TB-59: a change in the app's Kotlin code means that its APK is not reused.
    #[test]
    fn a_changed_kotlin_file_is_seen() {
        let root = std::env::temp_dir().join(format!("tumr-flutter-deep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let code = root.join("android/app/src/main/kotlin/com/example/shop/ui/pay");
        std::fs::create_dir_all(&code).unwrap();
        std::fs::create_dir_all(root.join("build/app/outputs/flutter-apk")).unwrap();
        let old = std::time::SystemTime::now() - Duration::from_secs(60);
        let file = code.join("Pay.kt");
        std::fs::write(&file, "class Pay").unwrap();
        std::fs::write(root.join(APK), "apk").unwrap();
        // the folders are as old as the APK or older: only the file's own time can tell
        let set = |p: &Path, t| {
            let f = std::fs::File::options().write(true).open(p).unwrap();
            f.set_modified(t).unwrap();
        };
        set(
            &root.join(APK),
            std::time::SystemTime::now() + Duration::from_secs(5),
        );
        set(&file, old);
        assert!(reusable_apk(&root).is_some());
        set(
            &file,
            std::time::SystemTime::now() + Duration::from_secs(30),
        );
        assert_eq!(reusable_apk(&root), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_app_is_watched_while_the_tool_waits() {
        let t = Instant::now();
        let at = |s: u64| t + Duration::from_secs(s);
        let fresh = || AppWatch {
            package: "com.x".into(),
            begun: t,
            old_pid: None,
            was_installed: false,
            alive: None,
            gone: None,
        };
        let mut w = fresh();
        assert_eq!(w.note(true, false, at(0)), Seen::Fine);
        assert_eq!(w.note(true, false, at(29)), Seen::Fine);
        assert_eq!(w.note(true, false, at(31)), Seen::NotFound);
        // a restart in between counts from the start again
        let mut w = fresh();
        assert_eq!(w.note(true, false, at(0)), Seen::Fine);
        assert_eq!(w.note(false, true, at(20)), Seen::Fine);
        assert_eq!(w.note(true, false, at(35)), Seen::Fine);
        assert_eq!(w.note(false, true, at(40)), Seen::Fine);
        assert_eq!(w.note(false, true, at(61)), Seen::Gone);
        // the owner has not answered the phone's install question yet
        let mut w = fresh();
        assert_eq!(w.note(false, false, at(0)), Seen::Fine);
        assert_eq!(w.note(false, false, at(600)), Seen::Fine);
    }

    #[test]
    fn gradle_properties_become_arguments() {
        let mut env = HashMap::from([
            ("PATH".to_string(), "x".to_string()),
            (
                "ORG_GRADLE_PROJECT_android.builder.sdkDownload".to_string(),
                "false".to_string(),
            ),
        ]);
        assert_eq!(
            project_args(&env),
            ["--android-project-arg=android.builder.sdkDownload=false"]
        );
        signing::use_key(&mut env, Path::new(r"C:\my keys\debug.keystore"));
        let v = project_args(&env);
        assert_eq!(v.len(), 5);
        assert!(v.contains(
            &r"--android-project-arg=android.injected.signing.store.file=C:\my keys\debug.keystore"
                .to_string()
        ));
    }

    #[test]
    fn decodes_machine_protocol_lines() {
        let m = decode(
            r#"[{"event":"app.start","params":{"appId":"a1","deviceId":"emulator-5554","supportsRestart":true}}]"#,
        );
        assert!(
            matches!(&m[0], Message::Event { name, params } if name == "app.start" && params["appId"] == "a1")
        );
        let r = decode(
            r#"[{"id":3,"result":{"code":0,"message":"Reloaded 1 of 640 libraries in 312ms."}}]"#,
        );
        assert!(matches!(&r[0], Message::Reply { id: 3, result: Some(v), .. } if v["code"] == 0));
        assert_eq!(
            decode("Running Gradle task 'assembleDebug'..."),
            vec![Message::Text(
                "Running Gradle task 'assembleDebug'...".into()
            )]
        );
        assert!(matches!(&decode("[not json")[0], Message::Text(_)));
    }

    #[test]
    fn extension_request_turns_structured_errors_off() {
        let r: Value = serde_json::from_str(&extension_request(
            3,
            "a1",
            "ext.flutter.inspector.structuredErrors",
            &json!({ "enabled": "false" }),
        ))
        .unwrap();
        assert_eq!(r[0]["method"], "app.callServiceExtension");
        assert_eq!(r[0]["params"]["appId"], "a1");
        assert_eq!(
            r[0]["params"]["methodName"],
            "ext.flutter.inspector.structuredErrors"
        );
        assert_eq!(r[0]["params"]["params"]["enabled"], "false");
    }

    #[test]
    fn requests_have_the_protocol_shape() {
        let r: Value = serde_json::from_str(&restart_request(7, "a1", false)).unwrap();
        assert_eq!(r[0]["method"], "app.restart");
        assert_eq!(r[0]["params"]["fullRestart"], false);
        assert_eq!(r[0]["id"], 7);
        let s: Value = serde_json::from_str(&stop_request(8, "a1")).unwrap();
        assert_eq!(s[0]["method"], "app.stop");
    }

    #[test]
    fn events_drive_state_and_problems() {
        let root = Path::new(r"C:\p");
        let seen: Arc<Mutex<Vec<Event>>> = Arc::default();
        let s2 = seen.clone();
        let sink: Sink = Arc::new(move |e| s2.lock().unwrap().push(e));
        let mut st = Shared::default();
        for line in [
            r#"[{"event":"app.start","params":{"appId":"a1"}}]"#,
            r#"[{"event":"app.progress","params":{"message":"Running Gradle task 'assembleDebug'..."}}]"#,
            "lib/main.dart:12:5: Error: Expected ';' after this.",
            r#"[{"event":"app.started","params":{"appId":"a1"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"══╡ EXCEPTION CAUGHT BY WIDGETS LIBRARY ╞══"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"The following assertion was thrown building Home:"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"boom"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"The relevant error-causing widget was:"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"  Home Home:file:///C:/p/lib/home.dart:9:3"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"════════════════"}}]"#,
            r#"[{"event":"app.log","params":{"appId":"a1","log":"[ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: Bad state: No element"}}]"#,
            r##"[{"event":"app.log","params":{"appId":"a1","log":"#0      List.first (dart:core-patch/growable_array.dart:343:5)"}}]"##,
            r##"[{"event":"app.log","params":{"appId":"a1","log":"#1      load (package:demo/data.dart:12:9)"}}]"##,
            r##"[{"event":"app.log","params":{"appId":"a1","log":"#2      main (package:demo/main.dart:5:3)"}}]"##,
            r#"[{"id":1,"result":{"code":0,"message":"ok"}}]"#,
            r#"[{"event":"app.stop","params":{"appId":"a1"}}]"#,
        ] {
            for m in decode(line) {
                handle(m, root, &sink, &mut st);
            }
        }
        assert_eq!(st.app_id.as_deref(), Some("a1"));
        assert!(st.started);
        assert_eq!(st.problems.len(), 3, "{:?}", st.problems);
        assert_eq!(st.problems[0].file.as_deref(), Some("lib/main.dart"));
        assert_eq!(
            st.problems[1].message, "EXCEPTION CAUGHT BY WIDGETS LIBRARY: boom",
            "one problem per block, with what was thrown"
        );
        assert_eq!(
            (st.problems[1].file.as_deref(), st.problems[1].line),
            (Some("lib/home.dart"), Some(9)),
            "the error-causing widget, relative to the project"
        );
        assert_eq!(
            st.problems[2].message,
            "Unhandled Exception: Bad state: No element"
        );
        assert_eq!(
            (st.problems[2].file.as_deref(), st.problems[2].line),
            (Some("lib/data.dart"), Some(12)),
            "the first app frame, not dart:core"
        );
        assert!(st.replies.contains_key(&1));
        assert!(st.stopped.is_some());
        let ev = seen.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Phase {
                phase: Phase::Building,
                ..
            }
        )));
        assert!(ev.iter().any(|e| matches!(e, Event::AppStopped { .. })));
    }

    #[test]
    fn repeated_exceptions_are_counted() {
        // DIA-007: Flutter prints the block once, then "Another exception was thrown: …"
        let root = Path::new(r"C:\p");
        let seen: Arc<Mutex<Vec<Event>>> = Arc::default();
        let s2 = seen.clone();
        let sink: Sink = Arc::new(move |e| s2.lock().unwrap().push(e));
        let mut st = Shared::default();
        let log = |l: &str| {
            format!(
                r#"[{{"event":"app.log","params":{{"appId":"a1","log":{}}}}}]"#,
                serde_json::to_string(l).unwrap()
            )
        };
        for line in [
            "══╡ EXCEPTION CAUGHT BY GESTURE ╞════",
            "The following FormatException was thrown while handling a gesture:",
            "Invalid radix-10 number (at character 1)",
            "When the exception was thrown, this was the stack:",
            "#0      int.parse (dart:core-patch/integers_patch.dart:52:25)",
            "#1      _MyHomePageState._incrementCounter.<anonymous closure> (package:demo/main.dart:66:19)",
            "════════════════",
            "Another exception was thrown: FormatException: Invalid radix-10 number (at character 1)",
            "Another exception was thrown: FormatException: Invalid radix-10 number (at character 1)",
            "Another exception was thrown: StateError: something else",
        ] {
            for m in decode(&log(line)) {
                handle(m, root, &sink, &mut st);
            }
        }
        assert_eq!(st.problems.len(), 2, "{:?}", st.problems);
        assert_eq!(
            (st.problems[0].file.as_deref(), st.problems[0].line),
            (Some("lib/main.dart"), Some(66))
        );
        let ev = seen.lock().unwrap();
        let same = ev
            .iter()
            .filter(|e| matches!(e, Event::Problem(p) if *p == st.problems[0]))
            .count();
        assert_eq!(
            same, 3,
            "the block and both repeats reach the store, which counts them"
        );
        assert_eq!(st.problems[1].message, "StateError: something else");
        assert_eq!(st.problems[1].file, None);
    }

    /// TB-109: after a new Flutter the packages are resolved again, and the app is built again.
    #[test]
    fn another_flutter_means_new_packages_and_a_new_build() {
        let d = std::env::temp_dir().join(format!("tumr-fl-other-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let write = |p: &Path, t: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        let sdk = |v: &str| {
            let root = d.join("my tools").join(v);
            write(&root.join("version"), v);
            root
        };
        let (old, new) = (sdk("3.50.0"), sdk("3.50.4"));
        let p = d.join("app");
        let url = old
            .display()
            .to_string()
            .replace('\\', "/")
            .replace(' ', "%20");
        write(&p.join("pubspec.yaml"), "name: x");
        write(
            &p.join(PACKAGES),
            &json!({ "flutterRoot": format!("file:///{url}"), "flutterVersion": "3.50.0" })
                .to_string(),
        );
        let apk = p.join(APK);
        write(&apk, "x");
        assert!(pub_resolved(&p, Some(&old)) && pub_resolved(&p, None));
        assert!(!pub_resolved(&p, Some(&new)));
        // built by an earlier TUMR, without a note
        assert!(same_flutter(&p, &apk, Some(&old)) && !same_flutter(&p, &apk, Some(&new)));
        write(&apk.with_file_name(FLUTTER_NOTE), "3.50.4");
        assert!(same_flutter(&p, &apk, Some(&new)) && !same_flutter(&p, &apk, Some(&old)));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn stale_installed_build_is_detected() {
        // PRV-015: lib/ newer than the APK → the attached app runs old code
        let d = std::env::temp_dir().join(format!("tumr-flutter-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("lib")).unwrap();
        let apk = d.join("app-debug.apk");
        std::fs::write(d.join("lib").join("main.dart"), "void main() {}").unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        std::fs::write(&apk, b"apk").unwrap();
        assert!(!sources_newer_than(&d, &apk), "built after the last edit");
        std::thread::sleep(Duration::from_millis(1100));
        std::fs::write(d.join("lib").join("main.dart"), "void main() { }").unwrap();
        assert!(sources_newer_than(&d, &apk), "edited after the build");
        assert!(
            sources_newer_than(&d, &d.join("missing.apk")),
            "no build: treat as stale"
        );
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn apk_is_reused_only_without_native_changes() {
        let d = std::env::temp_dir().join(format!("tumr-flutter-apk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("android/app")).unwrap();
        std::fs::write(d.join("pubspec.yaml"), "name: x").unwrap();
        std::fs::write(d.join("android/app/build.gradle.kts"), "").unwrap();
        assert!(reusable_apk(&d).is_none(), "nothing built yet");
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::create_dir_all(d.join("build/app/outputs/flutter-apk")).unwrap();
        std::fs::write(d.join("build/app/outputs/flutter-apk/app-debug.apk"), "apk").unwrap();
        assert!(reusable_apk(&d).is_some());
        std::thread::sleep(std::time::Duration::from_millis(50));
        std::fs::write(d.join("android/app/build.gradle.kts"), "changed").unwrap();
        assert!(reusable_apk(&d).is_none(), "native change → rebuild");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn component_is_cached_and_invalidated_with_the_apk() {
        let d = std::env::temp_dir().join(format!("tumr-flutter-activity-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let apk = d.join("app.apk");
        std::fs::write(&apk, "v1").unwrap();
        let calls = std::sync::atomic::AtomicU32::new(0);
        let resolve = || {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some("com.x/.MainActivity".to_string())
        };
        assert_eq!(
            cached_component(&apk, resolve),
            Some("com.x/.MainActivity".into())
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        // same apk (size + mtime unchanged): no device round trip
        assert_eq!(
            cached_component(&apk, resolve),
            Some("com.x/.MainActivity".into())
        );
        assert_eq!(
            calls.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "cache hit"
        );
        // a rebuilt apk invalidates the cache
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&apk, "v2, longer").unwrap();
        cached_component(&apk, resolve);
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn direct_tool_only_when_prepared() {
        let d = std::env::temp_dir().join(format!("tumr-flutter-direct-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cache = d.join("bin/cache");
        std::fs::create_dir_all(cache.join("dart-sdk/bin")).unwrap();
        std::fs::create_dir_all(d.join("packages/flutter_tools/.dart_tool")).unwrap();
        std::fs::write(cache.join("dart-sdk/bin/dart.exe"), "").unwrap();
        std::fs::write(cache.join("flutter_tools.snapshot"), "").unwrap();
        std::fs::write(
            d.join("packages/flutter_tools/.dart_tool/package_config.json"),
            "{}",
        )
        .unwrap();
        assert!(
            direct_tool(&d).is_none(),
            "no stamp: the snapshot may be stale"
        );
        std::fs::write(cache.join("flutter_tools.stamp"), "rev").unwrap();
        let (dart, pre) = direct_tool(&d).unwrap();
        assert!(dart.ends_with("dart.exe"));
        assert!(pre[0].starts_with("--packages=") && pre[1].ends_with("flutter_tools.snapshot"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn vm_service_from_log_line() {
        let l = "11-13 15:15:21.844  6760  6806 I flutter : The Dart VM service is listening on http://127.0.0.1:41931/MnsHt2taLio=/";
        assert_eq!(vm_service(l), Some((41931, "/MnsHt2taLio=/".into())));
        assert_eq!(vm_service("I flutter : hello"), None);
        assert_eq!(
            vm_service("listening on http://127.0.0.1:41931/a;rm=/"),
            None
        );
    }

    #[test]
    fn change_kinds() {
        let f = Flutter;
        assert_eq!(f.change_kind("lib/src/page.dart"), Some(ReloadKind::Hot));
        assert_eq!(f.change_kind("assets/logo.png"), Some(ReloadKind::Restart));
        assert_eq!(f.change_kind("pubspec.yaml"), Some(ReloadKind::Full));
        assert_eq!(
            f.change_kind("android/app/build.gradle.kts"),
            Some(ReloadKind::Full)
        );
        assert_eq!(f.change_kind("test/widget_test.dart"), None);
    }

    #[test]
    fn application_id_from_gradle() {
        let d = std::env::temp_dir().join(format!("tumr-flutter-appid-{}", std::process::id()));
        std::fs::create_dir_all(d.join("android").join("app")).unwrap();
        std::fs::write(
            d.join("android").join("app").join("build.gradle.kts"),
            "android {\n    defaultConfig {\n        applicationId = \"com.tumr.flutterdemo\"\n    }\n}\n",
        )
        .unwrap();
        assert_eq!(application_id(&d).as_deref(), Some("com.tumr.flutterdemo"));
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(
            tumr_adapter::contract::check_static(&Flutter),
            Vec::<String>::new()
        );
    }
}
