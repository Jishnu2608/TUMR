//! TMW-03: TUMR Mate as the place where a run's project opens (`route: "preview"`). The adapter
//! says what to open ([`PreviewProject`]); this hands it to Mate through the link and follows what
//! Mate tells about it: a crash becomes a problem of the project, and a project that the user
//! closed on the device ends its run.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, PoisonError, Weak};
use std::time::Duration;

use serde_json::{json, Value};
use tumr_adapter::{AdapterError, PreviewHost, PreviewProject, Sink};
use tumr_diagnostics::Category;
use tumr_mate::link::{Cursor, Engine, Event, EventKind, Link, LinkError, Project};
use tumr_mate::wifi::BEHIND;

use crate::api_server::ApiState;

/// The end of the old project and the start of the same one arrive as two events.
const FOLLOWS: Duration = Duration::from_millis(1500);
/// How long the person has to bring Mate back to the front.
const TAP: Duration = Duration::from_secs(60);
/// The device's log is read every 1.5 s, and it has the exception with its stack.
const LOG_FIRST: Duration = Duration::from_secs(4);

/// One project, in one Mate, on one device.
#[derive(Clone)]
pub struct MateHost {
    link: Link,
    id: String,
    name: String,
    folder: String,
    engine: Engine,
    /// MATE-139: which of Mate's React Native engines.
    sdk: String,
    state: Weak<ApiState>,
    flags: Arc<Flags>,
    /// MATE-167: the device's name, when the run itself is on another one.
    beside: Option<String>,
}

#[derive(Debug, Default)]
struct Flags {
    /// The project is open.
    open: AtomicBool,
    /// `open` is being asked for: the end of the project before it is wanted.
    busy: AtomicBool,
    /// The run is over: nobody follows any more.
    done: Arc<AtomicBool>,
    following: AtomicBool,
    /// Mate comes to the front for the next project.
    waking: std::sync::Mutex<Option<std::thread::JoinHandle<()>>>,
    /// The project has drawn something of its own since it was opened.
    shown: AtomicBool,
}

impl std::fmt::Debug for MateHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the serial stays out of logs (USB-D10)
        f.debug_struct("MateHost")
            .field("package", &self.link.package)
            .field("project", &self.id)
            .field("flags", &self.flags)
            .finish_non_exhaustive()
    }
}

/// What Mate opens for each kind of project the check knows.
pub(crate) fn engine_of(kind: &str) -> Engine {
    match kind {
        "android" => Engine::Apk,
        "flutter" => Engine::Flutter,
        "web" => Engine::Web,
        _ => Engine::ReactNative,
    }
}

impl MateHost {
    pub(crate) fn new(
        state: &ApiState,
        link: Link,
        project: &std::path::Path,
        engine: Engine,
        sdk: String,
    ) -> Self {
        Self {
            link,
            id: tumr_mate::link::project_id(project),
            name: crate::home_api::name_of(&state.data_root, &project.display().to_string())
                .unwrap_or_else(|| shown_name(project)),
            folder: project.display().to_string(),
            engine,
            sdk,
            state: state.self_ref.get().cloned().unwrap_or_default(),
            flags: Arc::default(),
            beside: None,
        }
    }

    /// MATE-167: the project on one more device: closing it there, or a crash, leaves the run alone.
    pub(crate) fn beside(mut self, name: &str) -> Self {
        self.beside = Some(name.to_string());
        self
    }

    /// Closed for good, by a person on the device or by the end of the run.
    pub(crate) fn is_done(&self) -> bool {
        self.flags.done.load(Ordering::SeqCst)
    }

    /// MATE-117: the screen Mate opens: the one with the icon.
    fn first_screen(&self, p: &PreviewProject) -> Option<String> {
        if self.engine != Engine::Apk {
            return None;
        }
        let sdk = self.state.upgrade()?.toolchains.join("android-sdk");
        tumr_device::app::apk_activity(&tumr_device::app::find_aapt2(&sdk)?, p.file.as_deref()?)
    }

    /// The project as `mate.status` and the session show it.
    #[must_use]
    pub fn view(&self) -> Value {
        json!({ "mate": self.link.package, "id": self.id, "name": self.name })
    }

    /// Reads Mate's events from now on, until the run ends. Two threads: one reads, one acts, as
    /// acting can take longer than Mate waits.
    fn follow(&self) {
        if self.flags.following.swap(true, Ordering::SeqCst) {
            return;
        }
        if self.beside.is_none() {
            crate::mate_limits::start(
                crate::mate_limits::Watch {
                    state: self.state.clone(),
                    link: self.link.clone(),
                    id: self.id.clone(),
                    folder: self.folder.clone(),
                },
                self.flags.done.clone(),
            );
        }
        let (tx, rx) = channel();
        let (reader, actor) = (self.clone(), self.clone());
        std::thread::spawn(move || reader.read(&tx));
        std::thread::spawn(move || actor.act(&rx));
    }

    fn read(&self, tx: &Sender<Event>) {
        let mut cursor: Option<Cursor> = None;
        while !self.flags.done.load(Ordering::SeqCst) {
            let open_now = |id: Option<&str>| {
                // Mate or the device was started again meanwhile, and nobody could tell
                if id != Some(self.id.as_str())
                    && self.flags.open.load(Ordering::SeqCst)
                    && !self.flags.busy.load(Ordering::SeqCst)
                {
                    let _ = tx.send(Event {
                        seq: 0,
                        at: 0,
                        kind: EventKind::Closed,
                        project: self.id.clone(),
                        text: "TUMR Mate was started again".into(),
                    });
                }
            };
            let each = |e: Event| {
                if e.project == self.id {
                    let _ = tx.send(e);
                }
                !self.flags.done.load(Ordering::SeqCst)
            };
            match self.link.events(cursor.as_ref(), open_now, each) {
                Ok(_) => return,
                Err((_, at)) => {
                    cursor = at.or(cursor);
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }

    fn act(&self, rx: &Receiver<Event>) {
        let mut next: Option<Event> = None;
        while !self.flags.done.load(Ordering::SeqCst) {
            let e = match next.take() {
                Some(e) => e,
                None => match rx.recv_timeout(Duration::from_secs(1)) {
                    Ok(e) => e,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
            };
            match e.kind {
                EventKind::Opened => {
                    self.flags.shown.store(false, Ordering::SeqCst);
                    self.log('I', "the project's screen is open");
                }
                EventKind::Drawn => {
                    self.flags.shown.store(true, Ordering::SeqCst);
                    self.log('I', "the project has drawn its first picture");
                }
                EventKind::Closed => {
                    // closed to be opened again, by TUMR itself: `opened` follows at once
                    if let Ok(f) = rx.recv_timeout(FOLLOWS) {
                        if f.kind == EventKind::Opened {
                            next = Some(f);
                            continue;
                        }
                        next = Some(f);
                    }
                    if self.wanted() {
                        continue;
                    }
                    self.closed(&e.text);
                }
                EventKind::Crashed => {
                    if !self.wanted() {
                        self.crashed(&e.text);
                    }
                }
                EventKind::Error => self.log('E', &e.text),
                // `mate_limits` waits for the choice, also when the run is over
                EventKind::Choice | EventKind::Start | EventKind::Unknown => {}
            }
        }
    }

    /// Its end was asked for: by the end of the run, or to open it again.
    fn wanted(&self) -> bool {
        self.flags.done.load(Ordering::SeqCst) || self.flags.busy.load(Ordering::SeqCst)
    }

    /// The project has reported an error since `from` (the device's clock): its own screen may never
    /// come. Asked of the device, as the run reads its log only once the project is open.
    fn has_error(&self, from: &str) -> bool {
        let cmd = format!("logcat -d -T '{from}' -s ReactNativeJS:E");
        tumr_device::adb::shell(self.link.adb_port, &self.link.serial, &cmd)
            .is_ok_and(|log| log.contains("E ReactNativeJS"))
    }

    fn log(&self, level: char, text: &str) {
        let named = self.beside.as_ref().map(|n| format!("{n}: {text}"));
        let text = named.as_deref().unwrap_or(text);
        if let Some(state) = self.state.upgrade() {
            state
                .diag
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .log("tumr", level, Some("mate".into()), None, text);
        }
    }

    /// Closed on the device. By the user: the run is over. By Android (`why`): the next saved
    /// change opens it again.
    fn closed(&self, why: &str) {
        self.flags.open.store(false, Ordering::SeqCst);
        if !why.is_empty() {
            self.log(
                'W',
                &format!("{why}. The next saved change, or `tumr reload restart`, opens it again"),
            );
            return;
        }
        self.flags.done.store(true, Ordering::SeqCst);
        if self.beside.is_some() {
            self.log('I', "closed there; it goes on on the others");
            return;
        }
        self.log('I', "the project was closed on the device; the run ends");
        if let Some(state) = self.state.upgrade() {
            crate::run_api::closed_on_device(&state, &self.link.package);
        }
    }

    fn crashed(&self, text: &str) {
        self.flags.open.store(false, Ordering::SeqCst);
        let Some(state) = self.state.upgrade() else {
            return;
        };
        if self.beside.is_some() {
            // the log of this device is not read: what Mate tells is all there is
            self.log('E', "the project crashed; a saved change opens it again");
            let mut diag = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
            diag.problem(told_crash(text));
            return;
        }
        let known = |state: &ApiState| {
            let d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
            d.problems
                .entries()
                .iter()
                .filter(|e| e.diagnostic.category == Category::Crash)
                .map(|e| e.seq)
                .max()
                .unwrap_or(0)
        };
        let before = known(&state);
        self.log('E', "the project crashed; a saved change opens it again");
        crate::run_api::preview_crashed(&state, &self.link.package);
        // Android closes Mate's own screen too after two native crashes in a minute, and lets Mate
        // open nothing: the card with the reason waits there (MATE-053)
        back_from_home(&self.link);
        let begun = std::time::Instant::now();
        while begun.elapsed() < LOG_FIRST {
            if known(&state) != before {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
        }
        // no exception in the device's log: React Native gave up, or Android ended the process
        let d = told_crash(text);
        state
            .diag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .problem(d);
    }
}

/// A crash as Mate itself tells it: the exception, then its stack. Over Wi-Fi this is all there is,
/// as the phone's log is not read there; a stack gives the file and line as the log would.
fn told_crash(text: &str) -> tumr_diagnostics::Diagnostic {
    let mut lines = text.lines().map(|l| l.trim().to_string());
    let message = lines
        .next()
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| "it crashed".into());
    let stack: Vec<String> = lines.filter(|l| !l.is_empty()).collect();
    if !stack.iter().any(|l| l.starts_with("at ")) {
        let mut d = tumr_diagnostics::from_message("mate", &message, Category::Crash);
        d.stack = stack;
        return d;
    }
    let mut d = tumr_diagnostics::from_crash(&tumr_diagnostics::crash::CrashEvent {
        kind: tumr_diagnostics::crash::CrashKind::Fatal,
        package: None,
        pid: None,
        message,
        stack,
        file: None,
        line: None,
        epoch_ms: None,
    });
    d.source = "mate".into();
    d
}

/// The folder's name: what the list in Mate shows.
fn shown_name(project: &std::path::Path) -> String {
    project
        .file_name()
        .map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned())
}

/// Brings Mate back when the end of a project has left the device at its home screen.
pub(crate) fn back_from_home(link: &Link) {
    if at_home(link.adb_port, &link.serial) {
        let _ = crate::mate_api::bring_to_front(link.adb_port, &link.serial, &link.package);
    }
}

/// Whether the device shows its home screen. Mate never jumps in front of another app.
fn at_home(port: u16, serial: &str) -> bool {
    let sh = |cmd: &str| tumr_device::adb::shell(port, serial, cmd).unwrap_or_default();
    let home = sh("cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME | tail -1");
    let home = home
        .trim()
        .split('/')
        .next()
        .unwrap_or_default()
        .to_string();
    !home.is_empty() && sh("dumpsys window | grep mCurrentFocus").contains(&format!("{home}/"))
}

impl PreviewHost for MateHost {
    fn package(&self) -> &str {
        &self.link.package
    }

    fn wake(&self) {
        // it would close the project that is open; that one stays until its new version is ready
        if self.is_open() {
            return;
        }
        let link = self.link.clone();
        let waking = std::thread::spawn(move || {
            // whatever fails here is said when the project is opened
            let _ = crate::mate_api::bring_to_front(link.adb_port, &link.serial, &link.package);
        });
        *self
            .flags
            .waking
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(waking);
    }

    fn open(&self, p: &PreviewProject, sink: &Sink) -> Result<(), AdapterError> {
        // MATE-159: a start that was cancelled opened its project and closed it again, which looked
        // like a crash
        let cancelled = || {
            let state = self.state.upgrade();
            state.is_some_and(|s| crate::run_api::is_cancelled(&s))
        };
        if cancelled() {
            return Err(AdapterError::Stopped);
        }
        // a late one would close the project again
        let waking = self
            .flags
            .waking
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some(w) = waking {
            let _ = w.join();
        }
        sink(tumr_adapter::Event::Phase {
            phase: tumr_adapter::Phase::Launching,
            message: format!("open {} in TUMR Mate", self.name),
        });
        let project = Project {
            id: self.id.clone(),
            name: self.name.clone(),
            engine: self.engine,
            url: p.url.clone(),
            component: p.component.clone(),
            entry: p.entry.clone(),
            config: p.config.clone(),
            activity: self.first_screen(p),
            demo: false,
            sdk: self.sdk.clone(),
            icon: crate::icon::of(std::path::Path::new(&self.folder))
                .map(|i| crate::icon::text(&i)),
        };
        self.flags.busy.store(true, Ordering::SeqCst);
        self.flags.shown.store(false, Ordering::SeqCst);
        self.follow();
        let front = || {
            let l = &self.link;
            crate::mate_api::bring_to_front(l.adb_port, &l.serial, &l.package)
        };
        let mut there = front();
        // MATE-168: Mate shows a notification there; the devices beside are asked again later
        let begun = std::time::Instant::now();
        while self.beside.is_none()
            && there.as_ref().is_err_and(|e| e.contains(BEHIND))
            && begun.elapsed() < TAP
            && !cancelled()
        {
            sink(tumr_adapter::Event::Phase {
                phase: tumr_adapter::Phase::Launching,
                message: "tap the notification of TUMR Mate on the phone, or open TUMR Mate there"
                    .into(),
            });
            there = front();
        }
        let sent = there.map_err(AdapterError::LaunchFailed).and_then(|()| {
            self.link
                .wait_ready(crate::mate_api::READY, || {
                    sink(tumr_adapter::Event::Log {
                        line: "TUMR Mate is starting".into(),
                    });
                })
                .and_then(|hello| {
                    self.link
                        .with_token(hello, |h| self.link.open(h, &project, p.file.as_deref()))
                })
                .map_err(|e| match e {
                    LinkError::Local(e) => AdapterError::Failed(e),
                    e => AdapterError::LaunchFailed(e.to_string()),
                })
        });
        self.flags.open.store(sent.is_ok(), Ordering::SeqCst);
        if let Some(state) = self.state.upgrade().filter(|_| sent.is_ok()) {
            crate::mate_space::used(&state, &self.link.package);
        }
        self.flags.busy.store(false, Ordering::SeqCst);
        // also when it failed: the project may have crashed at its start, and its crash is wanted
        sink(tumr_adapter::Event::AppStarted {
            package: self.link.package.clone(),
            pid: None,
        });
        sent.map(|_| ())
    }

    fn reload(&self) -> Result<(), AdapterError> {
        self.link
            .reload()
            .map_err(|e| AdapterError::Failed(e.to_string()))
    }

    fn close(&self) {
        self.flags.done.store(true, Ordering::SeqCst);
        if self.flags.open.swap(false, Ordering::SeqCst) {
            if let Err(e) = self.link.close() {
                tracing::warn!(error = %e, "closing the project in TUMR Mate");
            }
        }
    }

    fn is_open(&self) -> bool {
        self.flags.open.load(Ordering::SeqCst)
    }

    fn wait_shown(&self, limit: Duration) -> bool {
        let clock = "date '+%m-%d %H:%M:%S.000'";
        let from = tumr_device::adb::shell(self.link.adb_port, &self.link.serial, clock);
        let begun = std::time::Instant::now();
        let mut looked = begun;
        let since = tumr_device::cancel::since_now();
        while begun.elapsed() < limit
            && self.is_open()
            && !self.flags.done.load(Ordering::SeqCst)
            && !since.cancelled()
        {
            if self.flags.shown.load(Ordering::SeqCst) {
                return true;
            }
            if looked.elapsed() > Duration::from_secs(1) {
                looked = std::time::Instant::now();
                if from.as_ref().is_ok_and(|t| self.has_error(t)) {
                    return false;
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        false
    }

    fn still_open(&self) -> bool {
        let there = self
            .link
            .open_now()
            .is_ok_and(|id| id.as_deref() == Some(self.id.as_str()));
        self.flags.open.store(there, Ordering::SeqCst);
        there
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MATE-150: the text Mate sent over Wi-Fi from a phone.
    #[test]
    fn a_crash_told_by_mate_has_its_file_and_line() {
        let d = told_crash(
            "java.lang.IllegalStateException: The mainspring broke\n    at kotlin.coroutines.jvm.internal.BaseContinuationImpl.resumeWith(ContinuationImpl.kt:34)\n    at com.tumr.samples.halden.MainActivityKt$HaldenScreen$1$1.invokeSuspend(MainActivity.kt:98)\n    at android.os.Handler.handleCallback(Handler.java:1101)",
        );
        assert_eq!(d.category, Category::Crash);
        assert_eq!(d.file.as_deref(), Some("MainActivity.kt"));
        assert_eq!(d.line, Some(98));
        assert!(d.message.contains("The mainspring broke"), "{}", d.message);
        let d = told_crash("Android ended the process");
        assert_eq!(
            (d.message.as_str(), d.line),
            ("Android ended the process", None)
        );
        assert_eq!(told_crash("").message, "it crashed");
    }
}
