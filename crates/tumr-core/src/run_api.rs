//! Running projects through framework adapters (Phase 3: ADP-001..003).
//!
//! * `project.run`: trusted folder → adapter by detection → toolchain from the plan (nothing may
//!   be missing) → the session's device (booted or switched) → adapter build / install / launch.
//!   Session: running (device) → building → launching → running (app), or `build_failed` /
//!   `launch_failed` with the problems.
//! * `project.reload`: hot / restart / full, only as the adapter declares.
//! * `project.stop`, `project.status` (events with a cursor, so agents fetch only what is new).
//! * `adapter.check`: the contract test kit live on the session's device.

use std::collections::{BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde_json::{json, Value};
use tumr_adapter::{Adapter, AdapterContext, AdapterError, DeviceTarget, Event, ReloadKind, Sink};
use tumr_api::methods::{
    AdapterCheckParams, ProjectPlanParams, ReloadParams, RunParams, RunStatusParams,
    StartSessionParams,
};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_session::Event as SessionEvent;

use crate::api_server::{ok, ApiState};
use crate::{device_api, session_api};

/// Every adapter the product ships.
#[must_use]
pub fn adapters() -> Vec<Box<dyn Adapter>> {
    vec![
        Box::new(tumr_adapter_gradle::GradleAndroid),
        Box::new(tumr_adapter_flutter::Flutter),
        Box::new(tumr_adapter_react_native::ReactNative),
        Box::new(tumr_adapter_web::Web),
    ]
}

/// Adapter events kept for `project.status` (newest last).
#[derive(Debug, Default)]
pub struct EventLog {
    next: u64,
    items: VecDeque<(u64, Value)>,
}

impl EventLog {
    const KEEP: usize = 500;

    pub(crate) fn push(&mut self, e: &Event) {
        self.next += 1;
        // USB-403: tool output lines are cut before they are kept
        let clipped;
        let e = match e {
            Event::Log { line } if line.len() > crate::device_logs::MAX_LINE => {
                clipped = Event::Log {
                    line: crate::device_logs::clip(line, crate::device_logs::MAX_LINE),
                };
                &clipped
            }
            other => other,
        };
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let mut v = serde_json::to_value(e).unwrap_or(Value::Null);
        v["seq"] = json!(self.next);
        v["at_ms"] = json!(u64::try_from(ms).unwrap_or(0));
        self.items.push_back((self.next, v));
        while self.items.len() > Self::KEEP {
            self.items.pop_front();
        }
    }

    /// Events after `since` (at most `limit`, the newest ones) and the cursor to pass next time.
    #[must_use]
    pub fn since(&self, since: u64, limit: usize) -> (Vec<Value>, u64) {
        let v: Vec<Value> = self
            .items
            .iter()
            .filter(|(s, _)| *s > since)
            .map(|(_, v)| v.clone())
            .collect();
        let skip = v.len().saturating_sub(limit);
        (v.into_iter().skip(skip).collect(), self.next)
    }
}

/// A run that did not build yet (PLUG-003): tried again when a file in its folder is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetryRun {
    pub project: String,
    pub adapter: String,
    pub profile: Option<String>,
    /// USB-106: the phone the run was on.
    pub device: Option<String>,
    pub route: Route,
}

/// TMW-03: how a project gets on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// Built and installed as its own app.
    #[default]
    App,
    /// Opened inside TUMR Mate.
    Preview,
    /// TMW-04: its own app like `App`, but known to Mate's list and without an icon on the home
    /// screen, unless a person wants one.
    Full,
}

/// What runs now.
#[derive(Debug, Clone, serde::Serialize)]
pub struct RunInfo {
    pub adapter: String,
    pub project: String,
    pub package: String,
    /// The device's adb serial; Core-internal (a phone's serial is never serialised, USB-D10).
    #[serde(skip)]
    pub serial: String,
    /// The device as shown: emulator name or the phone's opaque ID.
    #[serde(rename = "serial")]
    pub shown: String,
    pub group: String,
    pub route: Route,
}

fn fail(code: i64, msg: impl Into<String>) -> RpcError {
    RpcError::new(code, msg)
}

/// Adapter events → `project.status` events, and problems / log lines → the run's diagnostics.
pub(crate) fn events_sink(state: &ApiState) -> Sink {
    let log = state.run_events.clone();
    let diag = state.diag.clone();
    let weak = state.self_ref.get().cloned();
    Arc::new(move |e: Event| {
        // USB-206: an adapter's phase is the operation's step
        if let (Event::Phase { phase, .. }, Some(st)) =
            (&e, weak.as_ref().and_then(std::sync::Weak::upgrade))
        {
            let step = match phase {
                tumr_adapter::Phase::Building => crate::operation::OpState::Building,
                tumr_adapter::Phase::Installing => crate::operation::OpState::Installing,
                tumr_adapter::Phase::Launching => crate::operation::OpState::Launching,
                tumr_adapter::Phase::Reloading => crate::operation::OpState::Reloading,
            };
            if let Some(op) = st
                .operations
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .current
                .as_mut()
            {
                op.enter(step);
            }
        }
        {
            let mut d = diag.lock().unwrap_or_else(PoisonError::into_inner);
            match &e {
                Event::Problem(p) => d.problem(tumr_diagnostics::from_problem(p)),
                Event::Log { line } => d.log("tool", 'I', None, None, line),
                Event::Phase { phase, message } => {
                    if *phase == tumr_adapter::Phase::Launching {
                        d.app_starts();
                    }
                    d.log(
                        "tumr",
                        'I',
                        Some(format!("{phase:?}").to_lowercase()),
                        None,
                        message,
                    );
                }
                Event::AppStarted { package, pid } => {
                    d.log("tumr", 'I', None, *pid, &format!("app started: {package}"));
                }
                Event::Reloaded { kind, ms } => {
                    d.log(
                        "tumr",
                        'I',
                        None,
                        None,
                        // PH-02: the same word as `tumr reload hot|restart|full`
                        &format!(
                            "reloaded ({}) in {ms} ms",
                            format!("{kind:?}").to_ascii_lowercase()
                        ),
                    );
                }
                Event::Repaired { files } => {
                    d.repaired(&files.iter().cloned().collect());
                }
                Event::AppStopped { reason } => {
                    d.log("tumr", 'W', None, None, &format!("app stopped: {reason}"));
                }
            }
        }
        log.lock().unwrap_or_else(PoisonError::into_inner).push(&e);
    })
}

/// EXPO-004: a few seconds after the app (re)starts, checks that the emulator draws it; if not,
/// a Device problem says so (with the fix). Runs on its own thread: the run does not wait.
/// TB-31: Android's own "… isn't responding" dialog (`android:id/aerr_wait`), its title and
/// the centre of its Wait button, if the screen shows one.
pub(crate) fn anr_dialog(nodes: &[tumr_device::ui::UiNode]) -> Option<(String, [i32; 2])> {
    let wait = nodes.iter().find(|n| n.id == "android:id/aerr_wait")?;
    let title = nodes
        .iter()
        .find(|n| n.id == "android:id/alertTitle")
        .map(|n| n.text.trim().to_string())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "an app isn't responding".into());
    Some((title, wait.center))
}

/// TB-31: for a minute after the app starts, Android sometimes shows "isn't responding" for its
/// own apps (Digital Wellbeing and others) over the app. On TUMR's emulator the run taps Wait
/// (the other app keeps running, the dialog goes) and says so in the log; on a phone it never
/// taps: it names the dialog as a problem and the person answers it.
fn watch_system_dialogs(state: &ApiState, serial: String) {
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    let port = state.adb_port;
    let emulator = serial.starts_with("emulator-");
    let news = AnrNews::new(state, &serial);
    std::thread::spawn(move || {
        for i in 1..=12 {
            std::thread::sleep(std::time::Duration::from_secs(5));
            // OPT-127: reading the screen is work for an Android that has too much of it; each such
            // dialog comes with a line in Android's log
            if !news.came() && i % 4 != 0 {
                continue;
            }
            // TB-138: Android's own user interface is the business of the emulator's watcher
            if emulator && tumr_device::anr::system_anr(port, &serial).is_some() {
                continue;
            }
            let Some(found) = tumr_device::ui::dump(port, &serial)
                .ok()
                .and_then(|n| anr_dialog(&n))
            else {
                continue;
            };
            let Some(state) = weak.upgrade() else { return };
            let (title, at) = found;
            if emulator {
                if !tumr_device::anr::tap_wait(port, &serial, at) {
                    continue; // it closed itself meanwhile (TB-85)
                }
                tracing::info!(dialog = %title, "Android dialog over the app: tapped Wait");
                state
                    .diag
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .log(
                        "tumr",
                        'W',
                        None,
                        None,
                        &format!(
                        "Android showed \"{title}\" over the app; TUMR tapped Wait on its emulator"
                    ),
                    );
                continue;
            }
            state
                .diag
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .problem(tumr_diagnostics::from_problem(&tumr_adapter::Problem {
                    severity: tumr_adapter::Severity::Warning,
                    message: format!(
                        "Android shows its own dialog over the app: \"{title}\". Answer it on the phone (Wait or Close app)"
                    ),
                    file: None,
                    line: None,
                    column: None,
                    source: "android".into(),
                }));
            return;
        }
    });
}

fn check_drawn_later(state: &ApiState, serial: String) {
    // UX-AUDIT-01 C-19: only emulators have a graphics session TUMR can restart. On a USB phone
    // a black screen (screen off, locked, app rebuilding) started an emulator "recovery" that
    // failed ("unknown profile 'phone'"), ended the running Gradle build and hid its problems.
    if !serial.starts_with("emulator-") {
        return;
    }
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    let port = state.adb_port;
    let count = |s: &ApiState| s.runs.load(std::sync::atomic::Ordering::SeqCst);
    let run = count(state);
    let emulator = crate::device_api::running(state)
        .into_iter()
        .find(|r| r.serial == serial);
    let errors = move || {
        emulator
            .as_ref()
            .map_or(0, |r| tumr_device::health::gl_errors(Path::new(&r.log)))
    };
    let before = errors();
    std::thread::spawn(move || {
        // MATE-147: the display went black 10 s after a save, so there is more than one look
        for (nth, wait) in LOOKS.into_iter().enumerate() {
            std::thread::sleep(wait);
            let same = || weak.upgrade().is_some_and(|s| count(&s) == run);
            if !same() {
                return; // another run has its own look
            }
            let gpu_of = |s: &ApiState| {
                crate::device_api::running(s)
                    .into_iter()
                    .find(|r| r.serial == serial)
            };
            let Some(report) = weak.upgrade().and_then(|s| gpu_of(&s)) else {
                return;
            };
            // read now: a run notes its app only after it has asked for these looks
            let package = weak.upgrade().map_or_else(String::new, |s| {
                s.run_info
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                    .filter(|r| r.serial == serial)
                    .map_or_else(String::new, |r| r.package.clone())
            });
            let display = report
                .grpc_port
                .map(|p| tumr_device::grpc::Emulator::new(p, report.grpc_token.clone()));
            let problem = display
                .and_then(|d| {
                    let new = errors().saturating_sub(before);
                    tumr_device::health::check_display(port, &serial, &d, new)
                })
                .or_else(|| {
                    (nth <= 1)
                        .then(|| {
                            tumr_device::health::check_app_drawn(port, &serial)
                                .or_else(|| home_stays(port, &serial, &report.health, &package))
                        })
                        .flatten()
                });
            let Some(state) = weak.upgrade().filter(|_| same()) else {
                return;
            };
            if nth == 0 || problem.is_some() {
                crate::render_log::record(
                    &state,
                    "app",
                    Some(&report.gpu),
                    problem.is_none(),
                    match problem {
                        Some(tumr_device::health::DISPLAY_BROKEN) => {
                            "Android draws, the emulator's display does not"
                        }
                        Some(_) => "app content listed, screen black",
                        None => "app drawn",
                    },
                );
            }
            let Some(problem) = problem else {
                // drawn: a later break starts again with a plain restart
                *state
                    .render_recoveries
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner) = 0;
                continue;
            };
            tracing::warn!(serial = %serial, new_errors = errors().saturating_sub(before), "the app is not drawn: {}", problem.split(':').next().unwrap_or_default());
            if !recover_render(&state, &serial) {
                state
                    .diag
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .problem(tumr_diagnostics::from_message(
                        "render",
                        problem,
                        tumr_diagnostics::Category::Device,
                    ));
            }
            return;
        }
    });
}

/// TB-137: a broken graphics session may leave the home screen standing instead of going black, while
/// Android says that the app is in front. Two looks, as the app may be on its way in.
pub(crate) fn home_stays(
    port: u16,
    serial: &str,
    home: &tumr_device::health::Health,
    package: &str,
) -> Option<&'static str> {
    let still = || {
        let raw = tumr_device::adb::shell_bytes(
            port,
            serial,
            "screencap",
            std::time::Duration::from_secs(20),
        );
        raw.is_ok_and(|r| tumr_device::health::assess(&r).same_picture(home))
            && tumr_device::app::in_front(port, serial, package)
    };
    if package.is_empty() || !still() {
        return None;
    }
    std::thread::sleep(std::time::Duration::from_secs(2));
    still().then_some(tumr_device::health::APP_NOT_DRAWN)
}

/// When TUMR looks whether a started app is on the emulator's screen, each after the one before.
/// The first one comes early: a saved state may pass every check and still go black with the app
/// (2027-01-01, 1 of about 50 starts).
const LOOKS: [std::time::Duration; 4] = [
    std::time::Duration::from_secs(3),
    std::time::Duration::from_secs(5),
    std::time::Duration::from_secs(8),
    std::time::Duration::from_secs(14),
];

/// Problem text after TUMR restarted an emulator that stopped drawing the app.
const RESTARTED_NOTE: &str = "The emulator stopped drawing the app (its graphics session broke), so TUMR restarted the emulator with a cold boot and started the app again. If it happens again right away, TUMR switches to software graphics.";

/// HW-01: what to do about an app that is not drawn, after `previous` recoveries in a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Recovery {
    /// Cold-boot the emulator in the same mode and run the app again.
    Restart,
    /// Run again with this (software) mode.
    Software(&'static str),
    /// Only report it.
    Report,
}

pub(crate) fn recovery(previous: u32, choice: Option<&crate::gpu_mode::Choice>) -> Recovery {
    match (previous, choice.and_then(crate::gpu_mode::fallback)) {
        (0, _) => Recovery::Restart,
        (1, Some(sw)) => Recovery::Software(sw),
        _ => Recovery::Report,
    }
}

/// HW-01: restarts the emulator (then, if that did not help, in software mode) and runs the
/// project again; `false` when nothing was done (the problem is then only reported).
fn recover_render(state: &ApiState, serial: &str) -> bool {
    recover(state, serial, None)
}

/// MATE-147: the emulator froze while a project ran (seen 2026-12-29 with every processor busy: no
/// answer, no processor time, for good), or it crashed. It is started fresh and the project opened again; twice in
/// ten minutes at most, then it is only said. `false`: nothing was done.
pub(crate) fn recover_frozen(state: &ApiState, serial: &str) -> bool {
    static DONE: Mutex<Vec<std::time::Instant>> = Mutex::new(Vec::new());
    let mut done = DONE.lock().unwrap_or_else(PoisonError::into_inner);
    done.retain(|t| t.elapsed() < std::time::Duration::from_secs(600));
    if done.len() >= 2 {
        return false;
    }
    done.push(std::time::Instant::now());
    drop(done);
    recover(state, serial, Some(FROZEN_NOTE))
}

const FROZEN_NOTE: &str = "The emulator froze or crashed, so TUMR started it fresh and opened the project again. This can happen when the whole PC is busy for minutes.";

/// `frozen`: what to say instead of the note about the picture; it is then always a plain restart.
fn recover(state: &ApiState, serial: &str, frozen: Option<&str>) -> bool {
    let Some(run) = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .filter(|r| r.serial == serial)
    else {
        return false;
    };
    let Some(session) = session_api::current(state) else {
        return false;
    };
    let choice = state
        .gpu_choice
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
        .filter(|(avd, _)| *avd == session.avd)
        .map(|(_, c)| c);
    let previous = if frozen.is_some() {
        0
    } else {
        let mut n = state
            .render_recoveries
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let p = *n;
        *n += 1;
        p
    };
    let step = recovery(previous, choice.as_ref());
    let gpu = match &step {
        Recovery::Report => return false,
        Recovery::Restart => None,
        Recovery::Software(sw) => Some(*sw),
    };
    // TB-83: a run that has begun meanwhile is the user's: it goes first
    let Ok(_turn) = state.run_turn.try_lock() else {
        return true;
    };
    state.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    tracing::warn!(avd = %session.avd, ?step, "recovering an emulator that stopped {}", if frozen.is_some() { "answering" } else { "drawing" });
    crate::render_log::record(
        state,
        if gpu.is_some() { "software" } else { "restart" },
        gpu,
        true,
        "automatic recovery of an emulator that stopped drawing",
    );
    let watching = state
        .run_watch
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    stop_app(state);
    crate::device_api::stop_broken_avd(state, &session.avd);
    let result = run_now(
        state,
        &run.project,
        Some(&session.profile),
        None,
        true,
        watching,
        gpu,
        (run.route, Yes::Limits),
    );
    crate::preview_api::refresh_target(state);
    if let Err(e) = &result {
        tracing::warn!(error = %e.message, "running the app again after the restart failed");
    }
    let note = if let Some(note) = frozen {
        note
    } else if gpu.is_some() {
        if let Some((_, c)) = state
            .gpu_choice
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
        {
            c.source = crate::gpu_mode::Source::Fallback;
        }
        crate::gpu_mode::FALLBACK_NOTE
    } else {
        RESTARTED_NOTE
    };
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .problem(tumr_diagnostics::from_message(
            "render",
            note,
            tumr_diagnostics::Category::Device,
        ));
    true
}

pub(crate) fn record_message(state: &ApiState, message: &str) {
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .problem(tumr_diagnostics::from_message(
            "run",
            message,
            tumr_diagnostics::Category::Environment,
        ));
}

/// An adapter error's problems that its events did not already report.
fn record_error(state: &ApiState, e: &AdapterError) {
    let mut d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
    for diag in tumr_diagnostics::from_adapter_error(e) {
        d.problem_once(diag);
    }
}

/// JDK and Flutter folders from the project's plan; refuses when something is still missing.
/// JDK, Flutter and Node folders (the last may be a user install, used read-only).
pub(crate) struct Tools {
    jdk: Option<PathBuf>,
    flutter: Option<PathBuf>,
    node: Option<PathBuf>,
    /// Folder of `git.exe` (the Flutter tool needs Git, INS-008).
    git: Option<PathBuf>,
}

pub(crate) fn toolchain(state: &ApiState, path: &str) -> Result<Tools, RpcError> {
    let (_, plan) = crate::api_server::build_plan(
        state,
        &ProjectPlanParams {
            path: path.to_string(),
            rescan: false,
            framework: None,
            target: None,
            mate_flutter: false,
        },
    )?;
    let missing: Vec<String> = plan
        .items
        .iter()
        .filter(|i| matches!(i.action, tumr_resolver::plan::Action::Install))
        // preview parts: the session boots an installed image; a newer one is not needed to build
        .filter(|i| {
            !matches!(
                i.component.as_str(),
                "android-system-image" | "android-emulator"
            )
        })
        .map(|i| i.title.clone())
        .collect();
    if !missing.is_empty() {
        return Err(fail(
            codes::TOOLS_MISSING,
            format!(
                "still missing for this project: {}; run `tumr install {path}` first",
                missing.join(", ")
            ),
        ));
    }
    let reuse = |c: &str| {
        plan.items
            .iter()
            .find(|i| i.component == c)
            .and_then(|i| match &i.action {
                tumr_resolver::plan::Action::Reuse { path, .. } => Some(PathBuf::from(path)),
                tumr_resolver::plan::Action::Install => None,
            })
    };
    // Node's plan path may be the folder or node.exe itself
    let node = reuse("node").map(|p| {
        if p.is_file() {
            p.parent().map(Path::to_path_buf).unwrap_or(p)
        } else {
            p
        }
    });
    let git = reuse("git").map(|p| {
        if p.is_file() {
            p.parent().map(Path::to_path_buf).unwrap_or(p)
        } else {
            p
        }
    });
    Ok(Tools {
        jdk: reuse("jdk"),
        flutter: reuse("flutter"),
        node,
        git,
    })
}

/// The version of the Flutter on this PC that builds the project; `None` when one has to be
/// installed first (TUMR then takes the one of TUMR Mate, where the project allows it).
pub(crate) fn flutter_of(state: &ApiState, path: &str) -> Option<String> {
    let (_, plan) = crate::api_server::build_plan(
        state,
        &ProjectPlanParams {
            path: path.to_string(),
            rescan: false,
            framework: None,
            target: None,
            mate_flutter: false,
        },
    )
    .ok()?;
    plan.items
        .iter()
        .find(|i| i.component == "flutter")
        .and_then(|i| match &i.action {
            tumr_resolver::plan::Action::Reuse { path, .. } => {
                tumr_env::tools::flutter_version(Path::new(path))
            }
            tumr_resolver::plan::Action::Install => None,
        })
}

/// Folders as written by the user may use `/` and relative parts; the Core needs one spelling.
pub(crate) fn normalise(path: &str) -> String {
    let p = Path::new(path);
    std::fs::canonicalize(p).map_or_else(
        |_| path.to_string(),
        |c| {
            let s = c.display().to_string();
            s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
        },
    )
}

/// TB-47: errors in saved files that the framework shows only on the app's screen.
pub(crate) fn check_saved(state: &ApiState, files: &std::collections::BTreeSet<String>) {
    let files: Vec<String> = files.iter().cloned().collect();
    let sink = events_sink(state);
    let mut slot = state.run_app.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(app) = slot.as_mut() {
        let ran = app.is_alive();
        app.check_saved(&files, &sink);
        // TMW-03: a crashed project was opened again with the saved change: a crash that is not
        // repaired comes again
        if !ran && app.is_alive() {
            state
                .diag
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .started_again();
        }
        if app.shared().is_some() {
            crate::together::reload(state, ReloadKind::Hot);
        }
    }
}

/// A line for the developer, in the run's progress and in its log.
pub(crate) fn say(state: &ApiState, text: &str) {
    events_sink(state)(tumr_adapter::Event::Phase {
        phase: tumr_adapter::Phase::Building,
        message: text.to_string(),
    });
}

/// TB-11: the adapter and context of a folder on a device that is in use already, for its dev
/// server: no session, no device start.
pub(crate) fn context_for(
    state: &ApiState,
    path: &str,
    serial: &str,
    group: &str,
) -> Result<(Box<dyn Adapter>, AdapterContext), RpcError> {
    let adapter = adapters()
        .into_iter()
        .map(|a| (a.detect(Path::new(path)), a))
        .filter(|(c, _)| *c >= 40)
        .max_by_key(|(c, _)| *c)
        .map(|(_, a)| a)
        .ok_or_else(|| fail(codes::INVALID_PARAMS, "no project TUMR runs in this folder"))?;
    let tools = toolchain(state, path)?;
    let ctx = context(state, path, serial, group, tools)?;
    Ok((adapter, ctx))
}

pub(crate) fn context(
    state: &ApiState,
    project: &str,
    serial: &str,
    group: &str,
    tools: Tools,
) -> Result<AdapterContext, RpcError> {
    let sdk = state.toolchains.join("android-sdk");
    let adb = device_api::adb_server(state).map_err(|e| fail(codes::UNAVAILABLE, e))?;
    let ctx = tumr_env::ScanContext::from_system(state.toolchains.clone());
    let sel = tumr_env::recipe::Selection {
        jdk_home: tools.jdk.clone(),
        android_sdk: Some(sdk.clone()),
        flutter_root: tools.flutter.clone(),
        node_dir: tools.node.clone(),
        extra_path: tools.git.clone().into_iter().collect(),
        isolate_appdata: true,
        adb_port: Some(state.adb_port),
    };
    tumr_env::recipe::IsolationDirs::under(&state.toolchains)
        .create()
        .map_err(|e| fail(codes::INTERNAL_ERROR, e.to_string()))?;
    let mut env = tumr_env::recipe::child_env(&ctx, &sel);
    crate::build_api::sign_with_chosen(&state.data_root, project, &mut env)?;
    Ok(AdapterContext {
        project: PathBuf::from(project),
        env,
        sdk,
        jdk_home: tools.jdk,
        flutter_root: tools.flutter,
        device: DeviceTarget {
            serial: serial.to_string(),
            adb,
        },
        supervisor: state.supervisor.clone(),
        group: group.to_string(),
        tools_group: tools_group_for(project),
        log_dir: state.data_root.join("logs"),
        module: state
            .app_modules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(project)
            .cloned(),
    })
}

/// Stops the running app (if any) and its tools.
/// Clears the "run starting" mark when `run_inner` ends, whatever the outcome.
struct StartingGuard<'a>(&'a ApiState);

/// `cancelled` when Cancel stopped the run, else `status`.
fn cancelled_or<'a>(state: &ApiState, status: &'a str) -> &'a str {
    if state
        .run_cancelled
        .swap(false, std::sync::atomic::Ordering::SeqCst)
    {
        "cancelled"
    } else {
        status
    }
}

/// Marks a run as starting (Cancel can stop it) until the guard is dropped. The group is empty
/// until the device is ready; `prepare` fills it in.
fn mark_starting<'a>(state: &'a ApiState, project: &str) -> StartingGuard<'a> {
    state
        .run_cancelled
        .store(false, std::sync::atomic::Ordering::SeqCst);
    *state
        .run_starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(String::new());
    *state
        .starting_project
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(project.to_string());
    StartingGuard(state)
}

/// Whether Cancel was pressed during this run (the flag stays for `cancelled_or`).
pub(crate) fn is_cancelled(state: &ApiState) -> bool {
    state
        .run_cancelled
        .load(std::sync::atomic::Ordering::SeqCst)
}

impl Drop for StartingGuard<'_> {
    fn drop(&mut self) {
        *self
            .0
            .run_starting
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
        *self
            .0
            .starting_project
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// AUD-P1-6: stops a run that is still building or starting (Cancel in the Run step).
/// Returns whether one was running.
pub(crate) fn cancel_starting(state: &ApiState) -> bool {
    let group = state
        .run_starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let Some(group) = group else {
        return false;
    };
    state
        .run_cancelled
        .store(true, std::sync::atomic::Ordering::SeqCst);
    tumr_device::cancel::all();
    if !group.is_empty() {
        // TB-40: the build runs in the project's tools group but is named after the run's
        // group: `stop_members` ends it and keeps the warm daemon
        let _ = state.supervisor.stop_members(&group);
        state.supervisor.stop_group(&group);
    }
    true
}

pub(crate) fn stop_run(state: &ApiState) -> Option<RunInfo> {
    let info = stop_app(state);
    if let Some(i) = &info {
        state.supervisor.stop_group(&i.group);
    }
    info
}

/// TB-40: the Supervisor group of a project's build tools (the Gradle daemon), one per folder.
pub(crate) fn tools_group_for(project: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in project.to_lowercase().bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("tools:{h:016x}")
}

/// OPT-105: so long, and only with so much free memory, the tools of the project before stay warm
/// (a Gradle and a Kotlin daemon may use 2 GB each).
const KEEP_TOOLS: std::time::Duration = std::time::Duration::from_secs(10 * 60);
const FREE_TO_KEEP: u64 = 8 << 30;
const FREE_TO_GO_ON: u64 = 4 << 30;

fn free_memory() -> u64 {
    tumr_device::pc::free_memory()
}

/// OPT-105: ends the kept tools when their time is over or memory gets short, but never while
/// something is built: another project's build may use the same Gradle daemon.
fn end_kept_later(state: &ApiState, group: String) {
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(15));
        let Some(state) = weak.upgrade() else { return };
        // held until the tools are ended, so that no run or reload begins meanwhile
        let ops = state
            .operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut kept = state
            .kept_tools
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some((_, since)) = kept.as_ref().filter(|(g, _)| *g == group) else {
            return;
        };
        let over = since.elapsed() >= KEEP_TOOLS || free_memory() < FREE_TO_GO_ON;
        let builds = ops.current.is_some()
            || state.supervisor.list().iter().any(|p| {
                p.name.starts_with("gradle")
                    && matches!(
                        p.state,
                        tumr_supervisor::RunState::Running | tumr_supervisor::RunState::Restarting
                    )
            });
        if over && !builds {
            *kept = None;
            state.supervisor.stop_group(&group);
            tracing::info!(group = %group, "build tools of the project before stopped");
            return;
        }
    });
}

/// TB-40: ends the build tools kept warm for the last project, unless `keep` is that project's
/// group (the same project runs again). OPT-105: with enough free memory they stay a while, so
/// that going back to that project is quick; there is never more than one such group.
pub(crate) fn end_tools(state: &ApiState, keep: Option<&str>) {
    let mut current = state
        .tools_group
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if current.is_some() && current.as_deref() == keep {
        return;
    }
    let end = |g: &str| {
        state.supervisor.stop_group(g);
        tracing::info!(group = %g, "build tools of the last project stopped");
    };
    let mut kept = state
        .kept_tools
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if let Some((g, _)) = kept.take() {
        if Some(g.as_str()) != keep {
            end(&g);
        }
    }
    if let Some(g) = current.take() {
        if keep.is_some() && free_memory() >= FREE_TO_KEEP {
            *kept = Some((g.clone(), std::time::Instant::now()));
            drop(kept);
            end_kept_later(state, g);
        } else {
            end(&g);
        }
    }
}

/// Stops the watcher and the app but keeps the run's background tools (Gradle daemon) warm:
/// a device switch re-runs the project in the same group (AC-CLI-03).
pub(crate) fn stop_app(state: &ApiState) -> Option<RunInfo> {
    crate::together::stop(state);
    *state
        .run_retry
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    // the watcher first, so no reload starts while the app stops
    drop(
        state
            .run_watch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(),
    );
    drop(
        state
            .diag_collector
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(),
    );
    // EXPO-011: a build or reload holds the app until it ends, which can be a long wait (a
    // dev build that never loads, a Gradle build). End the run's processes first: the reload
    // then fails at once and lets go of the app.
    if matches!(
        state.run_app.try_lock(),
        Err(std::sync::TryLockError::WouldBlock)
    ) {
        let group = state
            .run_info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .map(|i| i.group.clone());
        // TB-112: it may wait for TUMR Mate or an install, which have no process of their own
        tumr_device::cancel::all();
        if let Some(g) = group {
            let n = state.supervisor.stop_members(&g);
            tracing::info!(group = %g, processes = n, "stop: cancelled the reload in progress");
        }
    }
    let app = state
        .run_app
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    let info = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(a) = app {
        a.stop();
    }
    if let Some(i) = &info {
        tracing::info!(adapter = %i.adapter, package = %i.package, "run stopped");
    }
    info
}

pub(crate) fn problems_of(e: &AdapterError) -> Vec<Value> {
    match e {
        AdapterError::BuildFailed { problems, .. } => problems
            .iter()
            .filter_map(|p| serde_json::to_value(p).ok())
            .collect(),
        _ => Vec::new(),
    }
}

/// TB-32: subfolders one level down that an adapter runs (name, what it is), by name.
fn runnable_subfolders(adapters: &[Box<dyn Adapter>], root: &Path) -> Vec<(String, String)> {
    const SKIP: [&str; 6] = ["node_modules", "build", "dist", "out", "target", "venv"];
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .map(|r| {
            r.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir())
                .collect()
        })
        .unwrap_or_default();
    dirs.sort();
    dirs.into_iter()
        .filter_map(|d| {
            let name = d.file_name()?.to_string_lossy().into_owned();
            if name.starts_with('.') || SKIP.contains(&name.as_str()) {
                return None;
            }
            let best = adapters
                .iter()
                .map(|a| (a.detect(&d), a.display_name()))
                .filter(|(c, _)| *c >= 40)
                .max_by_key(|(c, _)| *c)?;
            Some((name, best.1.to_string()))
        })
        .take(5)
        .collect()
}

/// Picks the adapter, checks the toolchain, makes sure the device runs; returns the pieces.
#[allow(clippy::too_many_arguments)]
fn prepare(
    state: &ApiState,
    raw: &str,
    path: &str,
    profile: Option<&str>,
    device: Option<&str>,
    cold: bool,
    gpu: Option<&str>,
    route: Route,
) -> Result<(Box<dyn Adapter>, u8, AdapterContext, tumr_session::Session), RpcError> {
    // trust is recorded as the user wrote the path; accept that spelling or the canonical one
    if crate::project_api::require_trusted(state, raw).is_err() {
        crate::project_api::require_trusted(state, path)?;
    }
    let mut all = adapters();
    let best = all
        .iter()
        .enumerate()
        .map(|(i, a)| (i, a.detect(Path::new(path))))
        .filter(|(_, c)| *c >= 40)
        .max_by_key(|(_, c)| *c);
    let Some((idx, confidence)) = best else {
        let d = tumr_resolver::detect::detect(Path::new(path));
        // TB-32: a repository with `frontend/` and `backend/`: name the app folders one level down
        let inner = runnable_subfolders(&all, Path::new(path));
        let hint = match inner.as_slice() {
            [] => String::new(),
            [(dir, what)] => format!(
                ". The app is in the subfolder `{dir}` ({what}): run `tumr run \"{}\"`",
                Path::new(path).join(dir).display()
            ),
            many => format!(
                ". Apps in subfolders: {}",
                many.iter()
                    .map(|(dir, what)| format!(
                        "`{dir}` ({what}): `tumr run \"{}\"`",
                        Path::new(path).join(dir).display()
                    ))
                    .collect::<Vec<_>>()
                    .join("; ")
            ),
        };
        return Err(fail(
            codes::INVALID_PARAMS,
            format!(
                "no adapter runs this folder yet (detected {:?}, confidence {}); supported: Android (Kotlin/Java, Gradle), Flutter, React Native / Expo, web apps (Chrome on the device){hint}",
                d.framework, d.confidence
            ),
        ));
    };
    let adapter = all.swap_remove(idx);
    let tools = toolchain(state, path)?;
    // the device: the session for this profile (booted, switched or recovered)
    let wanted = profile.unwrap_or("standard").to_string();
    enter(state, crate::operation::OpState::WaitingForDevice);
    session_api::ensure_device(
        state,
        &StartSessionParams {
            profile: wanted,
            device: device.map(str::to_string),
            api: None,
            cold,
            apk: None,
            package: None,
            gpu: gpu.map(str::to_string),
        },
    )?;
    enter(state, crate::operation::OpState::Validating);
    let mut s = session_api::current(state)
        .ok_or_else(|| fail(codes::INTERNAL_ERROR, "no session after boot"))?;
    let serial = s
        .device_serial()
        .map(str::to_string)
        .ok_or_else(|| fail(codes::INTERNAL_ERROR, "the session has no device"))?;
    {
        let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        s.set_project(&db, path)
            .map_err(|e| fail(codes::INTERNAL_ERROR, e.to_string()))?;
    }
    // USB-201: the project must fit the device before anything is built
    device_fits(state, path, &serial, tools.flutter.as_deref(), route)?;
    let group = format!("run:{}", s.id);
    let mut ctx = context(state, path, &serial, &group, tools)?;
    if route == Route::Full && !crate::mate_full::project(state, path).icon {
        ctx.env
            .insert(tumr_adapter::signing::NO_ICON.into(), "1".into());
    }
    // from here Cancel stops the run's processes (the build); before, it stops at this point
    *state
        .run_starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(group.clone());
    let issues = match route {
        Route::App | Route::Full => adapter.validate(&ctx),
        Route::Preview => adapter.validate_preview(&ctx),
    };
    if !issues.is_empty() {
        let text: Vec<String> = issues
            .iter()
            .map(|i| format!("{} (fix: {})", i.message, i.fix))
            .collect();
        return Err(fail(codes::UNAVAILABLE, text.join("; ")));
    }
    Ok((adapter, confidence, ctx, s))
}

/// USB-204: whether the device shows its lock screen.
fn device_locked(state: &ApiState, serial: &str) -> bool {
    tumr_device::adb::shell(
        state.adb_port,
        serial,
        "dumpsys window | grep -E 'isKeyguardShowing='",
    )
    .is_ok_and(|o| crate::app_api::parse_auth_state(&o).locked)
}

/// USB-204: tells the running app that its device is back (adb reverse for Metro, …).
/// `None` = no app runs; `Some(ok)` = the restore worked or not.
pub(crate) fn device_back(state: &ApiState) -> Option<bool> {
    let mut slot = state.run_app.lock().unwrap_or_else(PoisonError::into_inner);
    let app = slot.as_mut()?;
    let sink = events_sink(state);
    match app.device_back(&sink) {
        Ok(()) => Some(true),
        Err(e) => {
            tracing::warn!(error = %e, "restoring the app's device connection failed");
            Some(false)
        }
    }
}

/// USB-201: refuses a run the device cannot take: the project's `minSdk` above the device's API
/// level, or too little free storage. Unknown values (a `minSdk` computed by the build script, a
/// device that does not answer) do not refuse; the install checks the built APK again.
fn device_fits(
    state: &ApiState,
    project: &str,
    serial: &str,
    flutter_root: Option<&Path>,
    route: Route,
) -> Result<(), RpcError> {
    use tumr_device::target_check as tc;
    let shown = crate::device_api::display_name(state, serial);
    let mut facts = tumr_resolver::project::read(Path::new(project));
    if let Some(root) = flutter_root {
        tumr_resolver::project::apply_flutter_defaults(&mut facts, Path::new(project), root);
    }
    let min_sdk = facts
        .android
        .as_ref()
        .and_then(|a| a.min_sdk.as_deref())
        .and_then(|m| m.trim().parse::<u32>().ok());
    if let (Some(min), Some(api)) = (min_sdk, tc::device_api(state.adb_port, serial)) {
        if let Some(why) = tc::api_refusal(min, api, &shown) {
            return Err(fail(codes::UNAVAILABLE, why));
        }
    }
    if route == Route::Preview {
        return Ok(()); // nothing is installed; Mate says it when its few kilobytes do not fit
    }
    let free = tumr_device::adb::shell(state.adb_port, serial, "df /data")
        .ok()
        .and_then(|t| {
            tumr_device::device_info::parse(&format!("@@df\n{t}"))
                .storage
                .map(|s| s.free_bytes)
        });
    if let Some(why) = free.and_then(|f| tc::storage_refusal(f, &shown)) {
        return Err(fail(codes::UNAVAILABLE, why));
    }
    Ok(())
}

/// Seconds with one decimal.
/// HW-02: the running emulator's GPU mode and where it came from (`requested`, `settings`,
/// `remembered`, `default`).
fn gpu_view(state: &ApiState) -> Value {
    let avd = session_api::current(state).map(|s| s.avd);
    let mode = crate::device_api::running(state)
        .into_iter()
        .find(|r| Some(&r.avd) == avd.as_ref())
        .map(|r| r.gpu);
    let source = state
        .gpu_choice
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .filter(|(a, c)| Some(a) == avd.as_ref() && Some(&c.mode) == mode.as_ref())
        .map(|(_, c)| c.source);
    json!({ "mode": mode, "source": source })
}

fn round1(s: f64) -> f64 {
    (s * 10.0).round() / 10.0
}

pub fn run(state: &ApiState, id: Id, p: &RunParams) -> Response {
    // TB-02: an app module chosen for this folder stays chosen for its later runs
    if let Some(m) = p.module.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        state
            .app_modules
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(normalise(&p.path), m.to_string());
    }
    let ended = match (
        p.answer_after_ms,
        state.self_ref.get().and_then(std::sync::Weak::upgrade),
    ) {
        (Some(ms), Some(shared)) => {
            let (tx, rx) = std::sync::mpsc::channel();
            let params = p.clone();
            std::thread::spawn(move || {
                let _ = tx.send(run_with(&shared, &params));
            });
            match rx.recv_timeout(std::time::Duration::from_millis(ms)) {
                Ok(r) => r,
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Ok(json!({
                    "status": "busy", "running": what_starts(state), "waited_s": ms / 1000 })),
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err(fail(
                    codes::INTERNAL_ERROR,
                    "the run ended without a result",
                )),
            }
        }
        _ => run_with(state, p),
    };
    match ended {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// What a person has said yes to for this run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Yes {
    Nothing,
    /// Open it in TUMR Mate although parts will not work there; every restart of a run has it.
    Limits,
    /// MATE-126: make the project's `android` folder. Never carried on to a later start.
    Prebuild,
}

/// React Native and Expo over Wi-Fi.
const NEEDS_CABLE: &str =
    "as its own app this project gets its code over the cable: plug the phone in, or open it in TUMR Mate";

/// Between the two halves of a run: the `android` folder is there now.
const PREBUILT: &str = "prebuilt";

fn run_with(state: &ApiState, p: &RunParams) -> Result<Value, RpcError> {
    let route = match p.route.as_deref() {
        None | Some("app") => Route::App,
        Some("preview") => Route::Preview,
        Some("full") => Route::Full,
        // the choice of last time
        Some("auto") => {
            let known = crate::mate_full::project(state, &normalise(&p.path));
            if known.route == "full" {
                Route::Full
            } else {
                Route::Preview
            }
        }
        Some(other) => {
            let m = format!("unknown route '{other}'; use app, preview, full or auto");
            return Err(fail(codes::INVALID_PARAMS, m));
        }
    };
    if let Some(icon) = p.show_icon {
        let mut known = crate::mate_full::project(state, &normalise(&p.path));
        known.icon = icon;
        crate::mate_full::save(state, &known);
    }
    let run = |yes: Yes| {
        run_inner(
            state,
            &p.path,
            p.profile.as_deref(),
            p.device.as_deref(),
            p.cold,
            p.watch.unwrap_or(true),
            p.gpu.as_deref(),
            (route, yes),
        )
    };
    let mut ran = run(if route == Route::Full && p.prebuild {
        Yes::Prebuild
    } else if p.accept_limits {
        Yes::Limits
    } else {
        Yes::Nothing
    });
    // MATE-126: with its `android` folder the project needs other tools: from the start again
    if ran.as_ref().is_ok_and(|v| v["status"] == PREBUILT) {
        ran = run(Yes::Nothing);
    }
    // a person has read these limits: the next start does not ask about them again
    if p.accept_limits {
        if let Some(met) = ran.as_ref().ok().and_then(|v| v["limits"].as_array()) {
            let met: Vec<&str> = met.iter().filter_map(Value::as_str).collect();
            crate::mate_full::accept(state, &normalise(&p.path), &met);
        }
    }
    ran
}

/// TB-74: what a starting run does now, for whoever waits for it: "the build and start of the app:
/// build (:app:compileDebugKotlin), 312 s so far".
pub(crate) fn what_starts(state: &ApiState) -> String {
    const WHAT: &str = "the build and start of the app";
    let step = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .current
        .as_ref()
        .map(|op| (op.state, op.started_ms));
    let Some((step, started_ms)) = step else {
        return WHAT.into();
    };
    let last = state
        .run_events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .since(0, 1)
        .0;
    // the events belong to the run before until this one builds
    let detail = last
        .first()
        .filter(|e| {
            use crate::operation::OpState::{Building, Installing};
            e["event"] == "phase" && matches!(step, Building | Installing)
        })
        .and_then(|e| e["message"].as_str())
        .map(|m| format!(" ({m})"))
        .unwrap_or_default();
    let seconds = crate::diag_api::now_ms().saturating_sub(started_ms) / 1000;
    let booting = !state
        .booting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_empty();
    let doing = match step {
        crate::operation::OpState::Validating if booting => "starting the emulator",
        crate::operation::OpState::Validating => "checking the project and the device",
        other => crate::operation::step_noun(other),
    };
    format!("{WHAT}: {doing}{detail}, {seconds} s so far")
}

/// TB-74: why the last run failed, when nothing has run since.
pub(crate) fn last_run_error(state: &ApiState) -> Option<String> {
    let last = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .recent(1)
        .pop()?;
    last.error
        .filter(|e| last.kind == "run" && e.code != "cancelled")
        .map(|e| e.message)
}

/// TB-67: a failed install or start that only a fresh start of the emulator cures.
fn emulator_hangs(serial: &str, e: &AdapterError) -> bool {
    let (AdapterError::InstallFailed(why) | AdapterError::LaunchFailed(why)) = e else {
        return false;
    };
    serial.starts_with("emulator-")
        && (why.contains(tumr_device::app::EMULATOR_HANGS) || why.contains("start timeout"))
}

/// `project.run` (also used when a device switch takes the running project along).
/// TB-83: one run at a time. A newer one ends the one that is still starting and waits until it
/// has let go of the device and of its tools: two at once both started Metro, for example.
/// `how`: the route, and what a person has said yes to ([`Yes::Limits`] after the first start).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_inner(
    state: &ApiState,
    raw_path: &str,
    profile: Option<&str>,
    device: Option<&str>,
    cold: bool,
    watch: bool,
    gpu: Option<&str>,
    how: (Route, Yes),
) -> Result<Value, RpcError> {
    let _turn = match state.run_turn.try_lock() {
        Ok(t) => t,
        Err(std::sync::TryLockError::Poisoned(t)) => t.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => {
            cancel_starting(state);
            state
                .run_turn
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        }
    };
    state.runs.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    run_now(state, raw_path, profile, device, cold, watch, gpu, how)
}

#[allow(clippy::too_many_lines)] // the run in order: device, build, launch, watch, result
#[allow(clippy::too_many_arguments)]
fn run_now(
    state: &ApiState,
    raw_path: &str,
    profile: Option<&str>,
    device: Option<&str>,
    cold: bool,
    watch: bool,
    gpu: Option<&str>,
    how: (Route, Yes),
) -> Result<Value, RpcError> {
    let (route, yes) = how;
    let limits = yes == Yes::Limits;
    // AUD-P2-27: one clock for the whole run, from the request to the app on screen (the result
    // showed only the build-and-launch part: 74.4 s while the user waited 99 s)
    let begun = std::time::Instant::now();
    let path = normalise(raw_path);
    // USB-206: the run's operation record
    let run = crate::operation::Operation::start("run");
    let run_id = run.id.clone();
    state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .begin(run);
    // #52: marked before the old app stops, so its exit is not taken for a crash
    let _starting = mark_starting(state, &path);
    stop_run(state);
    // TB-40: the same project keeps its warm Gradle daemon; another project's is ended
    tumr_adapter_react_native::parked::end_unless(Path::new(&path));
    let tools = tools_group_for(&path);
    end_tools(state, Some(&tools));
    *state
        .tools_group
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(tools);
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .reset();
    // missing toolchain, untrusted folder, device that does not boot: shown as problems too
    let (adapter, confidence, ctx, mut s) =
        match prepare(state, raw_path, &path, profile, device, cold, gpu, route) {
            Ok(v) => v,
            Err(e) => {
                record_message(state, &e.message);
                let code = if e.code == codes::UNAVAILABLE {
                    "unavailable"
                } else {
                    "failed"
                };
                end_operation(state, &run_id, |op| op.fail(code, &e.message, true));
                return Err(e);
            }
        };
    let shown_device = crate::device_api::display_name(state, &ctx.device.serial);
    let op_id = {
        let mut ops = state
            .operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        ops.current.as_mut().map(|op| {
            op.device = Some(shown_device.clone());
            op.id.clone()
        })
    };
    // USB-402: every problem of this run says where it happened
    let model = tumr_device::adb::devices(state.adb_port)
        .ok()
        .and_then(|l| l.into_iter().find(|d| d.serial == ctx.device.serial))
        .and_then(|d| d.model);
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .context = Some(tumr_diagnostics::Context {
        project: Some(path.clone()),
        package: None,
        device: Some(shown_device),
        model,
        session: Some(s.id.clone()),
        operation: op_id,
    });
    // Cancel while the emulator booted: stop before the build starts
    if is_cancelled(state) {
        cancelled_or(state, "");
        return Ok(json!({ "status": "cancelled", "adapter": adapter.id(), "session": s }));
    }
    crate::preview_api::refresh_target(state);
    // TMW-03: before anything is started: does it open in Mate, and in which one?
    let mut met = Vec::new();
    let host = match route {
        Route::Full if !crate::mate_full::has_own_app(adapter.id(), Path::new(&path)) => {
            if tumr_adapter_react_native::uses_expo(Path::new(&path)) {
                // before anybody changes the project for it
                if crate::wifi_api::over_wifi(state, &ctx.device.serial) {
                    record_message(state, NEEDS_CABLE);
                    end_operation(state, &run_id, |op| {
                        op.fail("unavailable", NEEDS_CABLE, true);
                    });
                    return Err(fail(codes::UNAVAILABLE, NEEDS_CABLE));
                }
                if yes != Yes::Prebuild {
                    let why = prebuild_choice();
                    let m = why["message"].as_str().unwrap_or_default().to_string();
                    end_operation(state, &run_id, |op| op.fail("needs_choice", &m, true));
                    return Ok(json!({ "status": "needs_choice", "adapter": adapter.id(),
                        "error": m, "choice": why, "session": s }));
                }
                if let Err(e) = tumr_adapter_react_native::prebuild(&ctx, &events_sink(state)) {
                    let m = format!("making the android folder failed: {e}");
                    record_message(state, &m);
                    end_operation(state, &run_id, |op| op.fail("unavailable", &m, true));
                    return Err(fail(codes::UNAVAILABLE, m));
                }
                tracing::info!(project = %path, "expo prebuild, after a person's yes");
                end_operation(state, &run_id, crate::operation::Operation::succeed);
                return Ok(json!({ "status": PREBUILT }));
            }
            let m = if adapter.id() == "web" {
                "a web project has no app of its own; `tumr run` opens it in the browser"
            } else {
                "to run as its own app this project needs its android folder, which every React Native project starts with (fix: restore it)"
            };
            record_message(state, m);
            end_operation(state, &run_id, |op| op.fail("unavailable", m, true));
            return Err(fail(codes::INVALID_PARAMS, m));
        }
        Route::App | Route::Full => None,
        Route::Preview => {
            match crate::mate_api::place(state, Path::new(&path), &ctx.device.serial, limits) {
                Ok(crate::mate_api::Place::Here(h, reasons)) => {
                    // MATE-073: nothing will tell when the project meets one of these
                    for r in reasons.iter().filter(|r| r.silent) {
                        say(state, &format!("not in TUMR Mate: {}", r.text));
                    }
                    met = reasons.into_iter().map(|r| r.feature).collect();
                    Some(h)
                }
                Ok(crate::mate_api::Place::Choice(mut why)) => {
                    // MATE-126: offer only what there is
                    why["own_app"] = (adapter.id() != "web").into();
                    let m = why["message"].as_str().unwrap_or_default().to_string();
                    end_operation(state, &run_id, |op| op.fail("needs_choice", &m, true));
                    return Ok(json!({ "status": "needs_choice", "adapter": adapter.id(),
                        "error": m, "choice": why, "session": s }));
                }
                Err(e) => {
                    record_message(state, &e.message);
                    end_operation(state, &run_id, |op| {
                        op.fail("unavailable", &e.message, true);
                    });
                    return Err(e);
                }
            }
        }
    };
    if route != Route::Preview && crate::wifi_api::over_wifi(state, &ctx.device.serial) {
        return Ok(over_wifi(
            state,
            adapter.as_ref(),
            &ctx,
            &path,
            &run_id,
            begun,
        ));
    }
    let since_ms =
        crate::diag_api::device_now_ms(ctx.device.adb.port, &ctx.device.serial).unwrap_or(0);
    let log = state.run_events.clone();
    *log.lock().unwrap_or_else(PoisonError::into_inner) = EventLog::default();
    // TB-50: which app was started, for a run that ends before it stands
    let launched: Arc<Mutex<Option<String>>> = Arc::default();
    let sink: tumr_adapter::Sink = {
        let (inner, launched) = (events_sink(state), launched.clone());
        let front = std::sync::Once::new();
        let weak = state.self_ref.get().cloned().unwrap_or_default();
        let (folder, serial) = (path.clone(), ctx.device.serial.clone());
        let kind = adapter.id();
        Arc::new(move |e| {
            let installs = matches!(
                &e,
                tumr_adapter::Event::Phase {
                    phase: tumr_adapter::Phase::Installing,
                    ..
                }
            );
            if route == Route::Full && installs {
                front.call_once(|| {
                    if let Some(state) = weak.upgrade() {
                        crate::mate_full::mate_to_front(&state, &folder, &serial);
                    }
                });
            }
            if let tumr_adapter::Event::AppStarted { package, .. } = &e {
                *launched.lock().unwrap_or_else(PoisonError::into_inner) = Some(package.clone());
                if let Some(state) = weak.upgrade().filter(|_| route == Route::Full) {
                    crate::mate_full::installed_as(&state, &folder, kind, &serial, package);
                }
            }
            inner(e);
        })
    };
    let _ = session_api::apply(state, &mut s, SessionEvent::Rebuild, Some(adapter.id()));
    crate::home_api::record_run(&state.data_root, &path, adapter.id());
    // the device part: stopping the previous app, the emulator (boot or switch), the toolchain
    let device_s = begun.elapsed().as_secs_f64();
    warn_low_memory(state, BUILD_NEEDS, "a build");
    wait_for_memory(state, MEMORY_WAIT);
    let start = std::time::Instant::now();
    tracing::info!(adapter = adapter.id(), project = %path, "run");
    let shown_in = host.as_ref().map(crate::mate_host::MateHost::view);
    let in_mate = host.clone();
    let from = tumr_device::front::now(state.adb_port, &ctx.device.serial);
    let started = match host {
        None => adapter.start(&ctx, sink),
        Some(h) => adapter.preview(&ctx, Arc::new(h), sink),
    };
    // TB-112: cancelled in the last moment: the app must not stand as running afterwards
    let started = match started {
        Ok(app) if is_cancelled(state) => {
            app.stop();
            Err(AdapterError::Stopped)
        }
        other => other,
    };
    match started {
        Ok(app) => {
            let package = app.package().to_string();
            s.app = Some(package.clone());
            if s.device_id.is_none() {
                crate::device_api::note_app(state, &s.avd, &package);
            }
            if let Some(c) = state
                .diag
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .context
                .as_mut()
            {
                c.package = Some(package.clone());
            }
            let _ = session_api::apply(
                state,
                &mut s,
                SessionEvent::ArtifactReady,
                Some(adapter.id()),
            );
            let _ = session_api::apply(state, &mut s, SessionEvent::AppForeground, Some(&package));
            check_drawn_later(state, ctx.device.serial.clone());
            watch_system_dialogs(state, ctx.device.serial.clone());
            let info = RunInfo {
                adapter: adapter.id().into(),
                project: path.clone(),
                package: package.clone(),
                serial: ctx.device.serial.clone(),
                shown: crate::device_api::display_name(state, &ctx.device.serial),
                group: ctx.group.clone(),
                route,
            };
            let bundler = app.bundler_port();
            *state.run_app.lock().unwrap_or_else(PoisonError::into_inner) = Some(app);
            *state
                .diag_collector
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(crate::diag_api::start_collector(
                state.diag.clone(),
                ctx.device.adb.port,
                &ctx.device.serial,
                &package,
                since_ms,
                Path::new(&path),
                bundler,
                route,
                live_log(state, &ctx.device.serial),
                lost_changes(state),
            ));
            let watching = if watch {
                match crate::watch::start(state, Path::new(&path), adapter.id()) {
                    Ok(w) => {
                        *state
                            .run_watch
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = Some(w);
                        true
                    }
                    Err(e) => {
                        tracing::warn!(error = %e, "file watching is off");
                        false
                    }
                }
            } else {
                false
            };
            *state
                .run_info
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(info.clone());
            crate::together::start(state, &info, &ctx);
            // MATE-159: closed again before its first picture: nothing is left to wait for, and the
            // next tap on it must not wait either
            let closed = || {
                use tumr_adapter::PreviewHost as _;
                in_mate.as_ref().is_some_and(|h| !h.is_open())
            };
            wait_drawn(state, &info, from.as_deref(), &closed);
            let operation = end_operation(state, &run_id, crate::operation::Operation::succeed);
            note_busy_android(state, &ctx.device.serial);
            let note = crate::mate_full::after(state, &info);
            Ok(json!({
                "note": note, "limits": met,
                "status": "running", "adapter": adapter.id(), "confidence": confidence,
                "operation": operation,
                "capabilities": adapter.capabilities(), "package": package, "watching": watching,
                "serial": info.shown, "route": route, "shown_in": shown_in,
                "seconds": round1(begun.elapsed().as_secs_f64()),
                "device_seconds": round1(device_s),
                "gpu": gpu_view(state),
                "app_seconds": round1(start.elapsed().as_secs_f64()),
                "session": s,
            }))
        }
        // TB-67: the emulator's Android hangs (a saved state gone bad after it was loaded): start
        // it fresh and run once more; `cold` keeps it at one try
        Err(e)
            if !cold
                && s.device_id.is_none()
                && !is_cancelled(state)
                && emulator_hangs(&ctx.device.serial, &e) =>
        {
            tracing::warn!(avd = %s.avd, error = %e, "the emulator hangs; starting it fresh");
            say(
                state,
                "the emulator's Android hung; TUMR starts it fresh and runs the app again",
            );
            state.supervisor.stop_group(&ctx.group);
            crate::device_api::stop_broken_avd(state, &s.avd);
            run_now(
                state,
                raw_path,
                profile,
                device,
                true,
                watch,
                gpu,
                (route, Yes::Limits),
            )
        }
        Err(e) => {
            // TB-50: the app was started and closed at once: its crash, with file and line, says
            // more than "it closed"
            let app = launched
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
                .filter(|_| matches!(e, AdapterError::LaunchFailed(_)));
            let crashed = app.is_some_and(|package| {
                let (port, serial) = (ctx.device.adb.port, &ctx.device.serial);
                let project = Path::new(&path);
                crate::diag_api::collect_crash(
                    &state.diag,
                    port,
                    serial,
                    &package,
                    since_ms,
                    project,
                )
            });
            // a cancelled build is no problem of the app
            if !is_cancelled(state) && !crashed {
                record_error(state, &e);
            }
            let (ev, status) = match &e {
                AdapterError::BuildFailed { .. } => {
                    (Some(SessionEvent::BuildFailed), "build_failed")
                }
                AdapterError::InstallFailed(_) | AdapterError::LaunchFailed(_) => {
                    let _ = session_api::apply(state, &mut s, SessionEvent::ArtifactReady, None);
                    (Some(SessionEvent::LaunchFailed), "launch_failed")
                }
                AdapterError::Stopped => (Some(SessionEvent::BuildFailed), "cancelled"),
                _ => (Some(SessionEvent::BuildFailed), "failed"),
            };
            if let Some(ev) = ev {
                let _ = session_api::apply(state, &mut s, ev, Some(&e.to_string()));
            }
            // TB-119: a dev server has a job of its own and is only named after the run. The one that
            // stays ready after a person closed the project goes on (MATE-119)
            if !e
                .to_string()
                .contains(tumr_adapter_react_native::CLOSED_EARLY)
            {
                let left = state.supervisor.stop_members(&ctx.group);
                if left > 0 {
                    tracing::info!(processes = left, "ended what the failed run left behind");
                }
            }
            state.supervisor.stop_group(&ctx.group);
            tracing::warn!(adapter = adapter.id(), error = %e, "run failed");
            if route == Route::Full {
                // Mate says that it is being built: that is over
                crate::mate_full::tell_later(
                    state,
                    &ctx.device.serial,
                    Some(crate::mate_full::News::Failed(path.clone())),
                );
            }
            let status = cancelled_or(state, status);
            // PLUG-003: a build error in the app's code: keep the folder watched and run again
            // on the next save, so the fix is picked up (and the agent's stop hook sees it)
            let retrying = watch
                && ((status == "build_failed" && matches!(e, AdapterError::BuildFailed { .. }))
                    || (status == "launch_failed" && crashed))
                && start_retry(
                    state,
                    RetryRun {
                        project: path.clone(),
                        adapter: adapter.id().to_string(),
                        profile: profile.map(String::from),
                        device: device.map(String::from),
                        route,
                    },
                );
            // USB-204: an app started behind a locked screen never comes to the front (it does
            // not load, a React Native app never asks Metro): say so
            let mut error = e.to_string();
            // USB-206: a failure while the device is gone is a disconnect, whatever adb said
            let online = crate::device_api::phone_online(state, &ctx.device.serial);
            let code = if status == "cancelled" {
                "cancelled"
            } else {
                match &e {
                    AdapterError::BuildFailed { .. } => "build_failed",
                    AdapterError::InstallFailed(_) => "install_failed",
                    AdapterError::LaunchFailed(_) => "launch_failed",
                    AdapterError::Missing(_) => "missing",
                    _ => "failed",
                }
            };
            let operation = end_operation(state, &run_id, |op| op.fail(code, &error, online));
            if let Some(err) = operation.as_ref().and_then(|o| o.error.as_ref()) {
                if err.code == "device_disconnected" {
                    error.clone_from(&err.message);
                }
            }
            if online && status != "build_failed" && device_locked(state, &ctx.device.serial) {
                error.push_str(
                    " — the device is locked: unlock it (and keep the screen on) and run again",
                );
            }
            Ok(json!({
                "status": status, "adapter": adapter.id(), "error": error,
                "problems": problems_of(&e), "session": s, "watching": retrying,
                "operation": operation,
            }))
        }
    }
}

/// MATE-126: an Expo project without its `android` folder has no app of its own yet. What making
/// one changes, for the person who decides.
fn prebuild_choice() -> Value {
    let reason = |text: &str| json!({ "text": text, "file": "", "route": "full", "silent": false });
    json!({
        "reason": "prebuild", "own_app": true, "lost": 0,
        "message": "to run as its own app, this Expo project needs an android folder, which Expo's own tool can make",
        "reasons": [
            reason("Expo's tool adds the folder and may change app.json and package.json (npx expo prebuild --platform android)"),
            reason("From then on TUMR always builds this project as its own app instead of opening it in Expo Go. To go back, delete the folder"),
        ],
    })
}

/// MATE-095: a project as its own app on a phone over Wi-Fi: built, installed through TUMR Mate,
/// where Android asks the person, and opened. Another app's log and processes are out of Mate's
/// reach, so the run ends there.
fn over_wifi(
    state: &ApiState,
    adapter: &dyn Adapter,
    ctx: &AdapterContext,
    path: &str,
    run_id: &str,
    begun: std::time::Instant,
) -> Value {
    let sink = events_sink(state);
    let serial = &ctx.device.serial;
    let port = state.adb_port;
    let done = adapter.build(ctx, &sink).and_then(|built| {
        let other = |e: String| AdapterError::Failed(e);
        let package = tumr_device::app::find_aapt2(&ctx.sdk)
            .ok_or_else(|| other("Android build-tools (aapt2) are not installed".into()))
            .and_then(|a| tumr_device::app::apk_package(&a, &built.apk).map_err(other))?;
        sink(Event::Phase {
            phase: tumr_adapter::Phase::Installing,
            message: format!("install {package} through TUMR Mate; answer Android on the phone"),
        });
        tumr_device::app::install(&ctx.device.adb, serial, &built.apk)
            .map_err(AdapterError::InstallFailed)?;
        crate::mate_full::installed_as(state, path, adapter.id(), serial, &package);
        let opened = tumr_device::app::launcher_activity(port, serial, &package).and_then(|a| {
            tumr_device::adb::shell(port, serial, &format!("am start -n {a}"))
                .map_err(|e| e.to_string())
        });
        Ok((package, opened.is_ok_and(|o| !o.contains("Error"))))
    });
    // MATE-131: Mate says "TUMR builds it" until it hears how it went
    let project = path.to_string();
    let news = if done.is_ok() {
        crate::mate_full::News::Started(project)
    } else {
        crate::mate_full::News::Failed(project)
    };
    crate::mate_full::tell_later(state, serial, Some(news));
    match done {
        Ok((package, opened)) => {
            end_operation(state, run_id, crate::operation::Operation::succeed);
            let how = if opened {
                "and open"
            } else {
                "; open it from TUMR Mate's list"
            };
            json!({
                "status": "installed", "adapter": adapter.id(), "project": path, "package": package,
                "serial": crate::device_api::display_name(state, serial),
                "seconds": (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0,
                "note": format!("{package} is installed as its own app {how}. For its problems, its log and changes as you save, plug in the cable or open it in TUMR Mate"),
            })
        }
        Err(e) => {
            let (status, error) = match &e {
                AdapterError::BuildFailed { .. } => ("build_failed", e.to_string()),
                AdapterError::InstallFailed(_) => ("install_failed", e.to_string()),
                AdapterError::Unsupported(_) => ("failed", NEEDS_CABLE.into()),
                _ => ("failed", e.to_string()),
            };
            record_message(state, &error);
            end_operation(state, run_id, |op| op.fail(status, &error, true));
            json!({ "status": status, "adapter": adapter.id(), "error": error,
                "problems": problems_of(&e) })
        }
    }
}

/// MATE-115: the app takes no saved change any more and says that only a reload helps.
fn lost_changes(state: &ApiState) -> crate::diag_api::LostChanges {
    let weak = state.self_ref.get().cloned().unwrap_or_default();
    let run = state.runs.load(std::sync::atomic::Ordering::SeqCst);
    Box::new(move || {
        let weak = weak.clone();
        // not on the reader's own thread: a reload waits for the app
        std::thread::spawn(move || {
            let Some(state) = weak.upgrade() else { return };
            if state.runs.load(std::sync::atomic::Ordering::SeqCst) != run {
                return; // another run has begun
            }
            tracing::info!("React Native lost its live changes: loading the code again");
            say(
                &state,
                "live changes had stopped; the project's code is loaded again",
            );
            if let Err(e) = reload_kind(&state, ReloadKind::Restart, None) {
                tracing::warn!(error = %e.message, "the reload after lost live changes");
            }
        });
    })
}

/// TB-124: the present run, to start it again on the emulator with the next save.
pub(crate) fn to_run_again(state: &ApiState, profile: &str) -> Option<RetryRun> {
    let info = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()?;
    Some(RetryRun {
        project: info.project,
        adapter: info.adapter,
        profile: Some(profile.to_string()),
        device: None,
        route: info.route,
    })
}

/// Watches a run that did not build and tries it again on the next save. Returns whether the
/// folder is watched.
pub(crate) fn start_retry(state: &ApiState, retry: RetryRun) -> bool {
    match crate::watch::start_retry(state, retry.clone()) {
        Ok(w) => {
            *state
                .run_watch
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(w);
            *state
                .run_retry
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = Some(retry);
            true
        }
        Err(e) => {
            tracing::warn!(error = %e, "file watching is off");
            false
        }
    }
}

pub fn reload(state: &ApiState, id: Id, p: &ReloadParams) -> Response {
    let kind = match p.kind.as_deref().unwrap_or("hot") {
        "hot" => ReloadKind::Hot,
        "restart" => ReloadKind::Restart,
        "full" => ReloadKind::Full,
        other => {
            return Response::err(
                Some(id),
                fail(
                    codes::INVALID_PARAMS,
                    format!("unknown reload kind '{other}'; use hot, restart or full"),
                ),
            )
        }
    };
    match reload_kind(state, kind, None) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// Runs one reload (API and file watcher); the result describes what happened. `saved`: the files
/// whose save caused it (TB-48).
#[allow(clippy::too_many_lines)] // one reload in order: operation, session, adapter, result
pub(crate) fn reload_kind(
    state: &ApiState,
    kind: ReloadKind,
    saved: Option<&BTreeSet<String>>,
) -> Result<Value, RpcError> {
    let sink = events_sink(state);
    let mut guard = state.run_app.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(app) = guard.as_mut() else {
        return Err(fail(
            codes::UNAVAILABLE,
            "nothing is running; start it with `tumr run <folder>`",
        ));
    };
    // USB-206: one operation per reload
    let mut op_id = String::new();
    let device = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|i| (i.shown.clone(), i.serial.clone()));
    {
        let mut op = crate::operation::Operation::start("reload");
        op_id.clone_from(&op.id);
        op.device = device.as_ref().map(|d| d.0.clone());
        op.enter(crate::operation::OpState::Reloading);
        state
            .operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .begin(op);
    }
    let mut s = session_api::current(state);
    let full = kind == ReloadKind::Full;
    if let Some(s) = s.as_mut() {
        let ev = if full {
            SessionEvent::Rebuild
        } else {
            SessionEvent::HotChange
        };
        let _ = session_api::apply(state, s, ev, Some(&format!("{kind:?}").to_lowercase()));
    }
    // this build reports its own compile and runtime errors: the previous ones (at old lines,
    // or already fixed) would otherwise stay listed
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .reload_started(saved);
    let from = device
        .as_ref()
        .filter(|_| kind != ReloadKind::Hot)
        .and_then(|d| tumr_device::front::now(state.adb_port, &d.1));
    // what it builds must not change while another device is being opened with it
    let building = (app.shared().is_none() && kind != ReloadKind::Hot)
        .then(|| crate::together::while_building(state));
    let r = app.reload(kind, &sink);
    drop(building);
    drop(guard);
    if r.is_ok() {
        crate::together::reload(state, kind);
    }
    // AUD-P2-25: the build is over; what it did not report again is fixed now (not before)
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .reload_finished();
    match r {
        Ok(d) => {
            state
                .diag
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .build_fixed();
            let ms = u64::try_from(d.as_millis()).unwrap_or(u64::MAX);
            if let Some(s) = s.as_mut() {
                if full {
                    let _ = session_api::apply(state, s, SessionEvent::ArtifactReady, None);
                    let _ = session_api::apply(
                        state,
                        s,
                        SessionEvent::AppForeground,
                        Some(&format!("full reload {ms} ms")),
                    );
                } else {
                    let _ = session_api::apply(
                        state,
                        s,
                        SessionEvent::Reloaded,
                        Some(&format!("{ms} ms")),
                    );
                }
            }
            if kind != ReloadKind::Hot {
                let serial = state
                    .run_info
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .as_ref()
                    .map(|i| i.serial.clone());
                if let Some(serial) = serial {
                    check_drawn_later(state, serial);
                }
                let info = state
                    .run_info
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .clone();
                if let Some(info) = info {
                    wait_drawn(state, &info, from.as_deref(), &|| false);
                }
            }
            let operation = end_operation(state, &op_id, crate::operation::Operation::succeed);
            Ok(json!({ "status": "reloaded", "kind": kind, "ms": ms, "operation": operation }))
        }
        Err(e) => {
            let online = device
                .as_ref()
                .is_some_and(|d| crate::device_api::phone_online(state, &d.1));
            let code = match &e {
                AdapterError::BuildFailed { .. } => "build_failed",
                AdapterError::Unsupported(_) => "unsupported",
                AdapterError::Stopped => "cancelled",
                _ => "failed",
            };
            end_operation(state, &op_id, |op| op.fail(code, &e.to_string(), online));
            if !matches!(e, AdapterError::Unsupported(_)) {
                record_error(state, &e);
            }
            if let Some(s) = s.as_mut() {
                if full && !matches!(e, AdapterError::Stopped) {
                    let _ = session_api::apply(
                        state,
                        s,
                        SessionEvent::BuildFailed,
                        Some(&e.to_string()),
                    );
                } else {
                    // the app keeps running the previous code; a compile error is a failed
                    // build (AUD-P1-4: it was reported as "reloaded", and later as "crashed")
                    let ev = if matches!(e, AdapterError::BuildFailed { .. }) {
                        SessionEvent::BuildFailed
                    } else {
                        SessionEvent::Reloaded
                    };
                    let _ = session_api::apply(state, s, ev, Some(&format!("failed: {e}")));
                }
            }
            let status = match e {
                AdapterError::Unsupported(_) => "unsupported",
                AdapterError::BuildFailed { .. } => "build_failed",
                AdapterError::Stopped => "cancelled",
                _ => "failed",
            };
            Ok(
                json!({ "status": status, "kind": kind, "error": e.to_string(), "problems": problems_of(&e) }),
            )
        }
    }
}

pub fn stop(state: &ApiState, id: Id) -> Response {
    let cancelled = cancel_starting(state);
    let info = stop_run(state);
    tumr_adapter_react_native::parked::end();
    // TB-119: a dev server that no run knows any more
    let left = session_api::current(state).map_or(0, |s| {
        state.supervisor.stop_members(&format!("run:{}", s.id))
    });
    // TB-40: `tumr run --stop` ends the warm build tools too
    end_tools(state, None);
    if let (Some(i), Some(mut s)) = (&info, session_api::current(state)) {
        if s.state == tumr_session::State::Running && s.app.as_deref() == Some(i.package.as_str()) {
            let _ = session_api::apply(
                state,
                &mut s,
                SessionEvent::ProcessDied,
                Some("stopped with project.stop"),
            );
        }
    }
    ok(
        id,
        &json!({ "stopped": info, "cancelled_build": cancelled, "left_over": left }),
    )
}

/// TMW-03: the user closed the project in Mate: its run ends as with `tumr mate stop`.
pub(crate) fn closed_on_device(state: &ApiState, package: &str) {
    stop_run(state);
    session_event(
        state,
        package,
        SessionEvent::AppStop,
        "closed on the device",
    );
}

/// TMW-03: the project crashed; Mate itself goes on.
pub(crate) fn preview_crashed(state: &ApiState, package: &str) {
    session_event(
        state,
        package,
        SessionEvent::ProcessDied,
        "the project crashed in TUMR Mate",
    );
}

fn session_event(state: &ApiState, package: &str, event: SessionEvent, why: &str) {
    if let Some(mut s) = session_api::current(state) {
        if s.state == tumr_session::State::Running && s.app.as_deref() == Some(package) {
            let _ = session_api::apply(state, &mut s, event, Some(why));
        }
    }
}

pub fn status(state: &ApiState, id: Id, p: &RunStatusParams) -> Response {
    let info = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let alive = state
        .run_app
        .try_lock()
        .ok()
        .and_then(|mut g| g.as_mut().map(|a| a.is_alive()));
    let (events, cursor) = state
        .run_events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .since(p.since.unwrap_or(0), p.limit.unwrap_or(100).min(500));
    let (operation, operations) = {
        let ops = state
            .operations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        (ops.current.clone(), ops.recent(10))
    };
    ok(
        id,
        &json!({
            "run": info, "alive": alive, "events": events, "cursor": cursor,
            // USB-206: the operation in progress and the last finished ones (newest first)
            "operation": operation, "operations": operations,
        }),
    )
}

/// USB-206: ends operation `id` with `f`; returns its record.
fn end_operation(
    state: &ApiState,
    id: &str,
    f: impl FnOnce(&mut crate::operation::Operation),
) -> Option<crate::operation::Operation> {
    let ended = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .end(id, f);
    // OPT-112: one line per run or reload says where its time went
    if let Some(op) = &ended {
        let ms = op.ended_ms.map_or(0, |e| e.saturating_sub(op.started_ms));
        tracing::info!(op = %op.id, kind = %op.kind, state = ?op.state, ms, stages = %op.stage_line(), "stage times");
    }
    ended
}

/// OPT-127: whether an app stopped answering since the last question, by the emulator's live log.
/// Without one (a phone, or no log followed) the answer is always yes, so the screen is read.
pub(crate) struct AnrNews {
    live: crate::diag_api::LiveLog,
    seen: std::cell::Cell<u64>,
}

impl AnrNews {
    pub(crate) fn new(state: &ApiState, serial: &str) -> Self {
        Self {
            live: live_log(state, serial),
            seen: std::cell::Cell::new(0),
        }
    }

    pub(crate) fn came(&self) -> bool {
        let Some(b) = (self.live)() else { return true };
        let f = crate::device_logs::Filter {
            since: self.seen.get(),
            tag: Some("ActivityManager".into()),
            grep: Some("ANR in ".into()),
            ..crate::device_logs::Filter::default()
        };
        let (lines, next) = b.lock().unwrap_or_else(PoisonError::into_inner).read(&f, 1);
        self.seen.set(next);
        !lines.is_empty()
    }

    /// Like [`Self::came`], but `false` as long as there is no live log to look at.
    pub(crate) fn told(&self) -> bool {
        (self.live)().is_some() && self.came()
    }
}

/// OPT-127: says once that Android is still busy after its start, when the first app waits for it.
fn note_busy_android(state: &ApiState, serial: &str) {
    let busy = serial.starts_with("emulator-")
        && tumr_device::load::now(state.adb_port, serial)
            .is_some_and(tumr_device::load::Load::busy);
    if busy {
        say(
            state,
            "Android is still busy after its start; apps get quicker in a minute or two",
        );
    }
}

/// OPT-113: the live log of the emulator the run is on. A phone's live log may fall behind
/// (USB-507), so there the device is asked every time.
fn live_log(state: &ApiState, serial: &str) -> crate::diag_api::LiveLog {
    let weak = state.self_ref.get().cloned().unwrap_or_default();
    let emulator = serial.starts_with("emulator-");
    Box::new(move || {
        let state = weak.upgrade().filter(|_| emulator)?;
        let logs = state
            .device_logs
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        logs.live()
    })
}

/// OPT-132: what an emulator with its 4 GB of Android takes, and a build, measured.
pub(crate) const EMULATOR_NEEDS: u64 = 7 << 30;
const BUILD_NEEDS: u64 = 3 << 29;

/// OPT-132: a warning when less than `needs` is free; never a refusal.
fn memory_note(free: u64, needs: u64, what: &str) -> Option<String> {
    let gb = |b: u64| {
        let tenths = b / (1 << 30) * 10 + b % (1 << 30) * 10 / (1 << 30);
        format!("{}.{}", tenths / 10, tenths % 10)
    };
    // 0: Windows did not say
    (free > 0 && free < needs).then(|| {
        format!(
            "only {} GB of memory are free and {what} takes about {} GB: close programs you do not need, or use a phone over USB; until then everything may be slow",
            gb(free),
            gb(needs)
        )
    })
}

/// OPT-132: warns when the PC has little memory left for what begins now.
pub(crate) fn warn_low_memory(state: &ApiState, needs: u64, what: &str) {
    if let Some(note) = memory_note(free_memory(), needs, what) {
        tracing::warn!(note = %note, "little memory");
        say(state, &note);
        state
            .diag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .log("tumr", 'W', None, None, &note);
    }
}

/// MATE-148: "ready" means that the app is there to be seen. An agent takes a screenshot right after
/// it, and saw the home screen, the start screen or the version before.
fn wait_drawn(state: &ApiState, info: &RunInfo, from: Option<&str>, closed: &dyn Fn() -> bool) {
    use tumr_device::front::Drawn;
    // Mate answers for a Flutter or web project itself once it is drawn; Flutter's own launch waits
    if info.adapter == "web" && info.route != Route::Preview {
        wait_page(state);
        return;
    }
    let (how, limit) = match info.adapter.as_str() {
        "gradle-android" => (Drawn::Displayed, 10),
        "react-native" => (Drawn::ReactViews, 30),
        _ => return,
    };
    let Some(from) = from else { return };
    if crate::wifi_api::over_wifi(state, &info.serial) {
        return; // Mate alone cannot tell
    }
    let begun = std::time::Instant::now();
    let limit = std::time::Duration::from_secs(limit);
    while begun.elapsed() < limit && !is_cancelled(state) && !has_errors(state) {
        if closed() {
            return;
        }
        if tumr_device::front::drawn(state.adb_port, &info.serial, &info.package, how, from) {
            // the new screen still slides in
            std::thread::sleep(std::time::Duration::from_millis(350));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    tracing::info!(
        s = begun.elapsed().as_secs(),
        "the app's first picture was not seen; going on"
    );
}

/// TB-121: the page of a web app; Chrome opens about 5 s before it shows something.
fn wait_page(state: &ApiState) {
    let begun = std::time::Instant::now();
    while begun.elapsed() < std::time::Duration::from_secs(30)
        && !is_cancelled(state)
        && !has_errors(state)
    {
        let drawn = state
            .run_app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_mut()
            .map(|a| a.drawn());
        match drawn {
            Some(Some(false)) => std::thread::sleep(std::time::Duration::from_millis(200)),
            _ => return,
        }
    }
    tracing::info!(
        s = begun.elapsed().as_secs(),
        "the page was not seen to paint; going on"
    );
}

/// A broken app draws nothing: its error is the answer.
fn has_errors(state: &ApiState) -> bool {
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .problems
        .entries()
        .iter()
        .any(|e| e.diagnostic.severity == tumr_diagnostics::Severity::Error)
}

/// OPT-143: so little is free that a new build would make Windows swap.
const TOO_LITTLE: u64 = 1 << 30;
/// OPT-143: the longest a new build waits for memory; then it begins all the same.
const MEMORY_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// OPT-143: a new build waits while almost no memory is free: the watcher in `load.rs` ends idle
/// Java meanwhile, and the user may close something.
fn wait_for_memory(state: &ApiState, limit: std::time::Duration) {
    let little = || matches!(free_memory(), 1..TOO_LITTLE);
    if !little() {
        return;
    }
    say(
        state,
        "less than 1 GB of memory is free; the build waits up to a minute for more. Closing programs helps, and so does the emulator: `tumr stop` ends it, and a phone over USB takes its place",
    );
    let begun = std::time::Instant::now();
    while little() && begun.elapsed() < limit && !is_cancelled(state) {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// OPT-112: the run is in another step now.
fn enter(state: &ApiState, step: crate::operation::OpState) {
    if let Some(op) = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .current
        .as_mut()
    {
        op.enter(step);
    }
}

/// ADP-001: the contract kit live on the session's device.
pub fn check(state: &ApiState, id: Id, p: &AdapterCheckParams) -> Response {
    let path = normalise(&p.path);
    let _starting = mark_starting(state, &path);
    stop_run(state);
    let (adapter, _, ctx, _) = match prepare(
        state,
        &p.path,
        &path,
        p.profile.as_deref(),
        None,
        false,
        None,
        Route::App,
    ) {
        Ok(v) => v,
        Err(e) => return Response::err(Some(id), e),
    };
    let port = ctx.device.adb.port;
    let serial = ctx.device.serial.clone();
    let probe = move |pkg: &str| tumr_device::app::pid(port, &serial, pkg).is_some();
    tracing::info!(adapter = adapter.id(), project = %path, "adapter contract check");
    let report = tumr_adapter::contract::run(adapter.as_ref(), &ctx, &probe);
    state.supervisor.stop_group(&ctx.group);
    ok(id, &json!({ "passed": report.passed(), "report": report }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn little_memory_is_said_but_only_then() {
        use super::{memory_note, EMULATOR_NEEDS};
        let note = memory_note(5 << 29, EMULATOR_NEEDS, "the emulator").unwrap();
        assert!(note.starts_with("only 2.5 GB of memory are free"), "{note}");
        assert!(note.contains("about 7.0 GB"), "{note}");
        assert_eq!(memory_note(8 << 30, EMULATOR_NEEDS, "x"), None);
        assert_eq!(memory_note(0, EMULATOR_NEEDS, "x"), None, "not known");
    }

    /// TB-40, OPT-105: the tools of one project before stay warm; a third project or a stop ends
    /// them.
    #[test]
    fn the_tools_of_the_project_before_stay_a_while() {
        let tmp = crate::test_support::TempRoot::new("kept-tools");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = crate::api_server::ApiState::new(tmp.path().to_path_buf(), auth, db);
        let run = |group: &str| {
            super::end_tools(&state, Some(group));
            *state.tools_group.lock().unwrap() = Some(group.into());
            if !state.supervisor.is_running(group) {
                let mut spec = tumr_supervisor::ProcessSpec::new(
                    group,
                    "ping.exe",
                    tmp.path().join(format!("{group}.log")),
                )
                .args(["-n", "60", "127.0.0.1"]);
                spec.group = Some(group.into());
                state.supervisor.start(spec).unwrap();
            }
        };
        let warm = |g: &str| state.supervisor.is_running(g);
        run("a");
        run("b");
        let keeps = super::free_memory() >= super::FREE_TO_KEEP;
        assert_eq!((warm("a"), warm("b")), (keeps, true));
        // back to the first one: both are still there
        run("a");
        assert_eq!((warm("a"), warm("b")), (true, keeps));
        // a third one: only the last two
        run("c");
        assert_eq!((warm("a"), warm("b"), warm("c")), (keeps, false, true));
        super::end_tools(&state, None);
        assert!(!warm("a") && !warm("c"), "a stop ends all of them");
    }

    #[test]
    fn androids_not_responding_dialog_is_found() {
        // TB-31: AOSP's AppNotRespondingDialog (ids fixed in every language)
        let xml = r#"<hierarchy><node index="0" text="" resource-id="" class="android.widget.FrameLayout" package="android" bounds="[0,0][1080,2400]"><node index="0" text="Digital Wellbeing isn't responding" resource-id="android:id/alertTitle" class="android.widget.TextView" package="android" bounds="[100,900][980,1000]"/><node index="1" text="Close app" resource-id="android:id/aerr_close" class="android.widget.Button" package="android" clickable="true" bounds="[100,1100][980,1200]"/><node index="2" text="Wait" resource-id="android:id/aerr_wait" class="android.widget.Button" package="android" clickable="true" bounds="[100,1250][980,1350]"/></node></hierarchy>"#;
        let n = tumr_device::ui::parse_dump(xml);
        let (title, at) = super::anr_dialog(&n).unwrap();
        assert_eq!(title, "Digital Wellbeing isn't responding");
        assert_eq!(at, [540, 1300]);
        let app = tumr_device::ui::parse_dump(
            r#"<hierarchy><node index="0" text="0" resource-id="" class="android.widget.TextView" package="com.x" bounds="[0,0][10,10]"/></hierarchy>"#,
        );
        assert!(super::anr_dialog(&app).is_none());
    }

    #[test]
    fn a_black_app_is_restarted_once_then_moved_to_software() {
        use super::{recovery, Recovery};
        use crate::gpu_mode::{Choice, Source, SOFTWARE_MODE};
        let host = |source| Choice {
            mode: "host".into(),
            source,
        };
        let ours = host(Source::Remembered);
        assert_eq!(recovery(0, Some(&ours)), Recovery::Restart);
        assert_eq!(recovery(1, Some(&ours)), Recovery::Software(SOFTWARE_MODE));
        assert_eq!(
            recovery(2, Some(&ours)),
            Recovery::Report,
            "no endless restarts"
        );
        // a mode the user chose is restarted, never replaced
        assert_eq!(
            recovery(0, Some(&host(Source::Requested))),
            Recovery::Restart
        );
        assert_eq!(recovery(1, Some(&host(Source::Settings))), Recovery::Report);
        let soft = Choice {
            mode: SOFTWARE_MODE.into(),
            source: Source::Fallback,
        };
        assert_eq!(recovery(1, Some(&soft)), Recovery::Report);
        assert_eq!(recovery(1, None), Recovery::Report);
    }

    use super::*;

    #[test]
    fn cancel_reaches_a_run_until_it_ends() {
        // AUD-P1-6: the mark lives for the whole run, not only while it prepares
        let tmp = crate::test_support::TempRoot::new("run-cancel");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = ApiState::new(tmp.path().to_path_buf(), auth, db);
        assert!(!cancel_starting(&state), "nothing runs");
        {
            let _run = mark_starting(&state, "D:/work/app");
            assert!(cancel_starting(&state), "Cancel while the emulator boots");
            assert!(is_cancelled(&state));
            assert_eq!(cancelled_or(&state, "failed"), "cancelled");
            assert_eq!(cancelled_or(&state, "failed"), "failed", "reported once");
        }
        assert!(!cancel_starting(&state), "the run ended");
    }

    #[test]
    fn event_log_cursor_and_limit() {
        let mut log = EventLog::default();
        for i in 0..5 {
            log.push(&Event::Log {
                line: format!("l{i}"),
            });
        }
        let (all, cur) = log.since(0, 100);
        assert_eq!((all.len(), cur), (5, 5));
        assert_eq!(all[0]["event"], "log");
        assert_eq!(all[4]["seq"], 5);
        let (newer, cur2) = log.since(3, 100);
        assert_eq!(
            newer
                .iter()
                .map(|e| e["line"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["l3", "l4"]
        );
        assert_eq!(cur2, 5);
        let (last, _) = log.since(0, 2);
        assert_eq!(last[0]["line"], "l3", "limit keeps the newest");
        for i in 0..600 {
            log.push(&Event::Log {
                line: format!("x{i}"),
            });
        }
        assert_eq!(log.since(0, 1000).0.len(), EventLog::KEEP);
    }

    #[test]
    fn shipped_adapters_pass_the_static_contract() {
        let all = adapters();
        assert_eq!(
            all.iter().map(|a| a.id()).collect::<Vec<_>>(),
            ["gradle-android", "flutter", "react-native", "web"]
        );
        for a in &all {
            assert_eq!(
                tumr_adapter::contract::check_static(a.as_ref()),
                Vec::<String>::new(),
                "{}",
                a.id()
            );
        }
    }

    /// TB-67: only an emulator that hangs is started fresh, not one that refuses the app.
    #[test]
    fn a_hanging_emulator_is_told_from_a_refused_app() {
        let hang =
            AdapterError::InstallFailed(format!("{} (17 s)", tumr_device::app::EMULATOR_HANGS));
        assert!(emulator_hangs("emulator-5554", &hang));
        assert!(!emulator_hangs("PHONE1", &hang));
        let slow = AdapterError::LaunchFailed("Android ended it: start timeout".into());
        assert!(emulator_hangs("emulator-5554", &slow));
        let full = AdapterError::InstallFailed("install failed: out of storage".into());
        assert!(!emulator_hangs("emulator-5554", &full));
    }
}
