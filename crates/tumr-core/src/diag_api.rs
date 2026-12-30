//! Diagnostics of the current run (DIA-004): the per-run store, the device collector and the
//! `diagnostics.list`, `diagnostics.get` and `logs.tail` methods.
//!
//! Sources while a project runs:
//! * adapter events (`Problem`, log and phase lines) through the run's event sink;
//! * the adapter's error when a build, install or launch fails;
//! * the device ([`Collector`], every 1.5 s): crash buffer and ANR reports of the app's package,
//!   and the app process's own log lines (`logcat --pid`), all only from after the run started
//!   (`logcat -t <device time>`), so earlier crashes are not reported again.
//!
//! Everything a client reads is passed through the sanitiser first (DIA-005).

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tumr_adapter_react_native::logged::Logged;
use tumr_api::methods::{DiagnosticGetParams, DiagnosticsParams, LogsParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_diagnostics::{sanitize, sanitize_diagnostic, Category, Dedupe, Diagnostic, Entry};

use crate::api_server::{ok, ApiState};

#[must_use]
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0))
}

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub seq: u64,
    pub at_ms: u64,
    /// `tool` (build tool / framework CLI), `tumr` (progress) or `logcat` (the app on the device).
    pub source: &'static str,
    /// `V` `D` `I` `W` `E` `F`.
    pub level: char,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub text: String,
}

/// DEC-022: newest log lines kept across a Core restart (all problems are kept).
const SAVED_LOGS: usize = 1000;

/// DEC-022: what is kept of the current run when the Core restarts.
#[derive(Serialize, Deserialize)]
struct Snapshot {
    problems: Vec<tumr_diagnostics::Entry>,
    logs: Vec<SavedLine>,
    next_log: u64,
    #[serde(default)]
    context: Option<tumr_diagnostics::Context>,
}

#[derive(Serialize, Deserialize)]
struct SavedLine {
    seq: u64,
    at_ms: u64,
    source: String,
    level: char,
    #[serde(default)]
    tag: Option<String>,
    #[serde(default)]
    pid: Option<u32>,
    text: String,
}

/// A saved source name back as the `&'static str` [`LogLine`] holds.
fn source_name(s: &str) -> &'static str {
    match s {
        "tool" => "tool",
        "logcat" => "logcat",
        _ => "tumr",
    }
}

/// DEC-022: loads what the previous Core saved, then saves the run's problems and newest log
/// lines whenever they change (checked every 3 seconds), so a Core restart (an update, a crash)
/// keeps them. A new run clears them as before.
pub fn keep_across_restarts(state: &Arc<ApiState>) {
    let saved = state
        .db
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .load_diag_snapshot();
    match saved {
        Ok(Some((_, json))) => {
            let mut d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
            match d.restore_json(&json) {
                Ok(()) => tracing::info!(
                    problems = d.problems.len(),
                    "diagnostics of the last run restored"
                ),
                Err(e) => tracing::warn!(error = %e, "saved diagnostics could not be read"),
            }
        }
        Ok(None) => {}
        Err(e) => tracing::warn!(error = %e, "cannot read saved diagnostics"),
    }
    let weak = Arc::downgrade(state);
    let _ = std::thread::Builder::new()
        .name("tumr-diag-save".into())
        .spawn(move || {
            let mut last = None;
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let Some(state) = weak.upgrade() else { return };
                let (sig, json) = {
                    let d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
                    let sig = d.signature();
                    if last == Some(sig) {
                        continue;
                    }
                    (sig, d.snapshot_json())
                };
                #[allow(clippy::cast_possible_wrap)]
                let now = (now_ms() / 1000) as i64;
                let saved = state
                    .db
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .save_diag_snapshot(now, &json);
                match saved {
                    Ok(()) => last = Some(sig),
                    Err(e) => tracing::warn!(error = %e, "cannot save diagnostics"),
                }
            }
        });
}

/// Problems (deduplicated) and log lines of the current run.
#[derive(Debug)]
pub struct DiagStore {
    pub problems: Dedupe,
    logs: VecDeque<LogLine>,
    next_log: u64,
    /// AUD-P1-7: problems the user sent to the agent ("Send to agent"): its next stop hook
    /// reports them even when they were reported before.
    pub flagged: HashSet<String>,
    /// AUD-P3-24: problems the agent was told about (fingerprint → when, what), to notice when
    /// they are gone, and the feed of both for the home screen (newest last, survives runs).
    pub told: HashMap<String, (u64, String)>,
    pub feed: VecDeque<FeedEvent>,
    /// AUD-P2-25: build and runtime problems of the code before a reload or rebuild that is still
    /// running ("checking the fix"). They stay listed until that build ends; the ones it does
    /// not report again are dropped then. Fingerprint → when the check started.
    pub checking: HashMap<String, u64>,
    /// TB-82: whether the new app was started during this check, and the crashes repeated before
    /// that: Android restarts a crashed app by itself, so they come from the old build.
    launched: bool,
    old_app: HashSet<String>,
    /// TB-63: when the last reload or rebuild ended, and when the last look at the device that
    /// is finished had begun.
    pub reloaded: Option<std::time::Instant>,
    pub looked: Option<std::time::Instant>,
    /// TB-48: runtime errors from before the last reload whose file did not change.
    remaining: HashSet<String>,
    /// USB-402: the current run's context, attached to every problem it reports.
    pub context: Option<tumr_diagnostics::Context>,
    /// TB-78: kept over runs, as Mate keeps its open project.
    pub hosted: Option<Hosted>,
    /// Errors a web project's own server has printed, with their place; the last ones.
    server_errors: VecDeque<Diagnostic>,
}

/// TB-78: the project that TUMR Mate was last given while Mate itself is the running app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hosted {
    pub name: String,
    pub path: Option<String>,
}

/// Whose processes the collector reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    /// The app is the project.
    App,
    /// Mate is the project; what runs in its project processes is another one (TB-78).
    Mate,
    /// The project runs inside Mate (TMW-03).
    InMate,
}

/// Whether an exception in a project's process of Mate comes from Mate's own code: the first
/// frame that is no library's.
fn mates_own(stack: &[String]) -> bool {
    stack
        .iter()
        .find(|f| {
            f.trim_start().starts_with("at ")
                && tumr_diagnostics::classify::is_app_frame(f)
                && !LIBRARIES.iter().any(|l| f.trim().starts_with(l))
        })
        .is_some_and(|f| f.trim().starts_with("at com.tumr.mate."))
}

/// Libraries inside Mate that a project uses, next to the ones no app contains itself.
const LIBRARIES: [&str; 5] = [
    "at com.facebook.",
    "at expo.",
    "at okhttp3.",
    "at okio.",
    "at com.swmansion.",
];

/// One line of the agent-fix feed on the home screen.
#[derive(Debug, Clone, Serialize)]
pub struct FeedEvent {
    pub at_ms: u64,
    /// `told`: the agent got the problem at the end of a task; `fixed`: it was gone at a later
    /// check (with `seconds` since it was told).
    pub kind: &'static str,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seconds: Option<u64>,
}

/// Whether `d` is in a file of the project.
fn in_project(d: &Diagnostic) -> bool {
    d.file
        .as_deref()
        .is_some_and(tumr_diagnostics::classify::is_app_file)
}

/// TB-48: `d` is in a file of the project that is not among the `saved` ones.
fn untouched(d: &Diagnostic, saved: &BTreeSet<String>) -> bool {
    d.file.as_deref().is_some_and(|f| {
        let f = f.replace('\\', "/");
        tumr_diagnostics::classify::is_app_file(&f)
            && !saved.iter().any(|s| s.eq_ignore_ascii_case(&f))
    })
}

impl Default for DiagStore {
    fn default() -> Self {
        Self {
            problems: Dedupe::new(Self::KEEP_PROBLEMS),
            logs: VecDeque::new(),
            next_log: 0,
            flagged: HashSet::new(),
            told: HashMap::new(),
            feed: VecDeque::new(),
            checking: HashMap::new(),
            launched: false,
            old_app: HashSet::new(),
            remaining: HashSet::new(),
            reloaded: None,
            looked: None,
            context: None,
            hosted: None,
            server_errors: VecDeque::new(),
        }
    }
}

impl DiagStore {
    const KEEP_PROBLEMS: usize = 500;
    const KEEP_LOGS: usize = 5000;
    const KEEP_FEED: usize = 50;

    /// A new run starts empty. The log cursor keeps counting so a reader's old cursor never
    /// hides the new run's first lines. The feed stays: it is the history of the agent's work.
    pub fn reset(&mut self) {
        self.problems.clear();
        self.logs.clear();
        self.flagged.clear();
        self.told.clear();
        self.checking.clear();
        self.old_app.clear();
        self.remaining.clear();
        self.context = None;
        self.server_errors.clear();
    }

    /// Records what an agent check found: problems it reports now are "told"; problems told
    /// earlier and gone now are "fixed". `reported` holds (fingerprint, message).
    pub fn note_check(&mut self, reported: &[(String, String)]) {
        let now = now_ms();
        let present: HashSet<&String> = self
            .problems
            .entries()
            .iter()
            .map(|e| &e.diagnostic.fingerprint)
            .collect();
        let gone: Vec<String> = self
            .told
            .keys()
            .filter(|fp| !present.contains(fp))
            .cloned()
            .collect();
        for fp in gone {
            if let Some((at, message)) = self.told.remove(&fp) {
                self.push_feed(FeedEvent {
                    at_ms: now,
                    kind: "fixed",
                    message,
                    seconds: Some(now.saturating_sub(at) / 1000),
                });
            }
        }
        for (fp, message) in reported {
            self.flagged.remove(fp);
            if !self.told.contains_key(fp) {
                self.told.insert(fp.clone(), (now, message.clone()));
                self.push_feed(FeedEvent {
                    at_ms: now,
                    kind: "told",
                    message: message.clone(),
                    seconds: None,
                });
            }
        }
    }

    /// A `connected` / `gave_up` line from an agent (`agent.note`).
    pub fn note(&mut self, kind: &'static str, message: String) {
        self.push_feed(FeedEvent {
            at_ms: now_ms(),
            kind,
            message,
            seconds: None,
        });
    }

    fn push_feed(&mut self, e: FeedEvent) {
        self.feed.push_back(e);
        while self.feed.len() > Self::KEEP_FEED {
            self.feed.pop_front();
        }
    }

    pub fn problem(&mut self, mut d: Diagnostic) {
        // USB-403: a problem's text and stack are bounded too
        d.message = crate::device_logs::clip(&d.message, crate::device_logs::MAX_LINE);
        d.stack.truncate(200);
        // USB-402: device, session, operation, project and app of the run
        if d.context.is_none() {
            d.context.clone_from(&self.context);
        }
        if d.source == "web" && d.file.is_some() {
            // TB-126: one error of a server component, told by the browser (sometimes without its
            // line) and by the dev server: listed once, with the line
            let same = |a: &Diagnostic, b: &Diagnostic| {
                let bare = |m: &str| m.trim_start_matches("Uncaught ").to_string();
                a.source == b.source && a.file == b.file && bare(&a.message) == bare(&b.message)
            };
            let checking = &self.checking;
            if self.problems.entries().iter().any(|e| {
                let k = &e.diagnostic;
                let place = k.line.is_some() && (d.line.is_none() || d.line == k.line);
                let words = d.line.is_none() || d.message != k.message;
                place && words && same(k, &d) && !checking.contains_key(&k.fingerprint)
            }) {
                return;
            }
            if d.line.is_some() {
                self.problems
                    .retain(|e| e.diagnostic.line.is_some() || !same(&e.diagnostic, &d));
            }
            self.server_errors.push_back(d.clone());
            if self.server_errors.len() > 20 {
                self.server_errors.pop_front();
            }
        }
        // EXPO-006: a warning inside a dependency is not a problem of the project: Logs view only
        if tumr_diagnostics::is_dependency_warning(&d) {
            let at = d.file.as_deref().map(sanitize).unwrap_or_default();
            let line = d.line.map(|l| format!(":{l}")).unwrap_or_default();
            self.log(
                "tool",
                'W',
                Some("dependency".into()),
                None,
                &format!(
                    "warning in a dependency: {} ({at}{line})",
                    sanitize(&d.message)
                ),
            );
            return;
        }
        // the Core log is a file on disk: sanitised like everything else that leaves the store
        tracing::info!(category = ?d.category, origin = ?d.origin, line = ?d.line, "diagnostic: {} ({})", sanitize(&d.message), d.file.as_deref().map(sanitize).unwrap_or_default());
        // reported again by the new build: still a problem, no longer "checking"
        if d.category == Category::Crash
            && !self.launched
            && self.checking.contains_key(&d.fingerprint)
        {
            self.old_app.insert(d.fingerprint.clone());
        } else {
            self.checking.remove(&d.fingerprint);
        }
        self.remaining.remove(&d.fingerprint);
        self.problems.add(d, now_ms());
    }

    /// TB-78: a problem of the project that Mate hosts while Mate itself is developed: it carries
    /// that project's name and folder, so nobody looks for it in Mate's code.
    fn hosted_problem(&mut self, mut d: Diagnostic) {
        let (name, path) = self.hosted.as_ref().map_or_else(
            || ("a project".to_string(), None),
            |h| (h.name.clone(), h.path.clone()),
        );
        let mut c = self.context.clone().unwrap_or_default();
        c.project = Some(path.unwrap_or_else(|| name.clone()));
        d.context = Some(c);
        d.message = format!("[{name}, open in TUMR Mate] {}", d.message);
        // the same crash in Mate's own process is another problem
        d.fingerprint = d.fingerprint.chars().rev().collect();
        self.problem(d);
    }

    /// An error from a script engine's log. Mate itself has no scripts: they are the hosted project's.
    fn log_problem(&mut self, whose: Whose, d: Diagnostic) {
        match whose {
            Whose::Mate => self.hosted_problem(d),
            _ => self.problem(d),
        }
    }

    /// TB-78: whether the problem belongs to the project that runs, not to one inside it.
    #[must_use]
    pub fn of_the_run(&self, d: &Diagnostic) -> bool {
        let project = |c: &Option<tumr_diagnostics::Context>| c.as_ref()?.project.clone();
        match (project(&d.context), project(&self.context)) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(&b),
            _ => true,
        }
    }

    /// Adds `d` unless that problem is already known (an adapter error repeats what its events
    /// reported; counting it twice would be wrong).
    pub fn problem_once(&mut self, d: Diagnostic) {
        if !self.problems.contains(&d.fingerprint) {
            self.problem(d);
        }
    }

    /// A reload or rebuild starts: the new code reports its own compile errors and, when it runs,
    /// its own runtime errors again. Earlier ones (at old lines, or already fixed) would
    /// otherwise stay listed after the fix (AUD-P0-1). Crashes stay: they are history.
    ///
    /// AUD-P2-25: they are not dropped at once (a problem vanished 5 s after the fix was saved,
    /// while the rebuild still ran): they are marked as checking and dropped by
    /// [`Self::reload_finished`] unless the new build reports them again.
    ///
    /// TB-48: `saved` are the project's files whose save caused it. A runtime error in another
    /// file of the project is still in the code, even when it needs a tap to show again: it stays,
    /// marked as [`Self::may_remain`]. Without `saved` (the user asked for the reload) every
    /// earlier error is checked, so an error whose cause was elsewhere can be cleared.
    pub fn reload_started(&mut self, saved: Option<&BTreeSet<String>>) {
        let now = now_ms();
        self.launched = false;
        self.old_app.clear();
        let saved_at = saved.and_then(|s| self.saved_at(s));
        for e in self.problems.entries() {
            let d = &e.diagnostic;
            // TB-126: a dev server is faster than TUMR's look at the folder: the error of the new
            // code was there 44 ms before the save was noticed, and went with the old ones
            if of_page(d) && saved_at.is_some_and(|at| e.last_seen_ms >= at) {
                continue;
            }
            // TB-64: a crash is history, until the file it happened in was saved: then the new
            // code shows whether it is fixed, as for other errors
            let crash_edited = d.category == Category::Crash
                && saved.is_some_and(|s| d.file.is_some() && !untouched(d, s) && in_project(d));
            // a web page asks again for what failed, such as itself (HTTP 500 of its dev server)
            let asked_again = d.category == Category::Network && of_page(d);
            if !matches!(d.category, Category::Build | Category::Runtime)
                && !crash_edited
                && !asked_again
            {
                continue;
            }
            if d.category == Category::Runtime && saved.is_some_and(|s| untouched(d, s)) {
                self.remaining.insert(d.fingerprint.clone());
            } else {
                self.remaining.remove(&d.fingerprint);
                self.checking.entry(d.fingerprint.clone()).or_insert(now);
            }
        }
    }

    /// When the newest of the project's `saved` files was written (Unix time in ms).
    fn saved_at(&self, saved: &BTreeSet<String>) -> Option<u64> {
        let project = PathBuf::from(self.context.as_ref()?.project.as_ref()?);
        saved
            .iter()
            .filter_map(|f| std::fs::metadata(project.join(f)).ok()?.modified().ok())
            .filter_map(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .filter_map(|d| u64::try_from(d.as_millis()).ok())
            .max()
    }

    /// TB-110: an error that appeared in the moment its repair was saved reached the list after the
    /// repair. The runtime errors in the `saved` files go; the app has run the new code since.
    pub fn repaired(&mut self, saved: &BTreeSet<String>) {
        self.problems.retain(|e| {
            let d = &e.diagnostic;
            d.category != Category::Runtime || d.file.is_none() || untouched(d, saved)
        });
    }

    /// TB-82: the adapter starts the app: from now on a crash is the new build's.
    pub fn app_starts(&mut self) {
        self.launched = true;
    }

    /// The reload or rebuild ended (well or not): what it did not report again is fixed.
    pub fn reload_finished(&mut self) {
        self.reloaded = Some(std::time::Instant::now());
        let mut gone = std::mem::take(&mut self.checking);
        let old_app = std::mem::take(&mut self.old_app);
        if !self.launched {
            // a hot reload or a failed build: the app that crashed is still the one there is
            gone.retain(|fp, _| !old_app.contains(fp));
        }
        if !gone.is_empty() {
            self.problems
                .retain(|e| !gone.contains_key(&e.diagnostic.fingerprint));
        }
    }

    /// TB-48: whether `fingerprint` was seen before the last reload, in a file that did not
    /// change: nobody has seen it since, but its code is the same.
    #[must_use]
    pub fn may_remain(&self, fingerprint: &str) -> bool {
        self.remaining.contains(fingerprint)
    }

    /// TB-63: the last reload is over, but nobody has looked at the device since: a crash right
    /// after the start is not known yet. An app needs a moment to fail, so a look counts from
    /// `AFTER_START` after the reload on.
    #[must_use]
    pub fn unseen(&self) -> bool {
        const AFTER_START: Duration = Duration::from_secs(1);
        self.reloaded
            .is_some_and(|end| self.looked.is_none_or(|look| look < end + AFTER_START))
    }

    /// Whether `fingerprint` belongs to the code before a build that is still running.
    #[must_use]
    pub fn is_checking(&self, fingerprint: &str) -> bool {
        self.checking.contains_key(fingerprint)
    }

    /// The app was started anew with other code: its earlier crashes are over.
    pub fn started_again(&mut self) {
        self.problems
            .retain(|e| e.diagnostic.category != Category::Crash);
    }

    /// A successful reload or rebuild compiled the code: its earlier build problems are fixed.
    pub fn build_fixed(&mut self) {
        self.problems
            .retain(|e| e.diagnostic.category != Category::Build);
    }

    /// DEC-022: changes whenever problems or log lines change (a new run, a new problem or
    /// repeat, a dropped problem, a new line).
    #[must_use]
    pub fn signature(&self) -> (u64, u64, usize) {
        (self.problems.cursor(), self.next_log, self.problems.len())
    }

    /// DEC-022: the problems, the newest log lines and the run's context as JSON.
    #[must_use]
    pub fn snapshot_json(&self) -> String {
        let skip = self.logs.len().saturating_sub(SAVED_LOGS);
        let s = Snapshot {
            problems: self.problems.entries().to_vec(),
            logs: self
                .logs
                .iter()
                .skip(skip)
                .map(|l| SavedLine {
                    seq: l.seq,
                    at_ms: l.at_ms,
                    source: l.source.into(),
                    level: l.level,
                    tag: l.tag.clone(),
                    pid: l.pid,
                    text: l.text.clone(),
                })
                .collect(),
            next_log: self.next_log,
            context: self.context.clone(),
        };
        serde_json::to_string(&s).unwrap_or_default()
    }

    /// DEC-022: puts back what [`Self::snapshot_json`] saved.
    ///
    /// # Errors
    /// The text is not a saved snapshot.
    pub fn restore_json(&mut self, json: &str) -> Result<(), serde_json::Error> {
        let s: Snapshot = serde_json::from_str(json)?;
        self.problems.restore(s.problems);
        self.logs = s
            .logs
            .into_iter()
            .map(|l| LogLine {
                seq: l.seq,
                at_ms: l.at_ms,
                source: source_name(&l.source),
                level: l.level,
                tag: l.tag,
                pid: l.pid,
                text: l.text,
            })
            .collect();
        self.next_log = self.next_log.max(s.next_log);
        self.context = s.context;
        Ok(())
    }

    pub fn log(
        &mut self,
        source: &'static str,
        level: char,
        tag: Option<String>,
        pid: Option<u32>,
        text: &str,
    ) {
        self.next_log += 1;
        // USB-403: a tool that prints a huge line (a minified bundle, a base64 blob) cannot make
        // the run's log big: lines and tags are cut
        self.logs.push_back(LogLine {
            seq: self.next_log,
            at_ms: now_ms(),
            source,
            level,
            tag: tag.map(|t| crate::device_logs::clip(&t, crate::device_logs::MAX_TAG)),
            pid,
            text: crate::device_logs::clip(text, crate::device_logs::MAX_LINE),
        });
        while self.logs.len() > Self::KEEP_LOGS {
            self.logs.pop_front();
        }
    }

    #[must_use]
    pub fn log_cursor(&self) -> u64 {
        self.next_log
    }
}

fn lock(s: &Mutex<DiagStore>) -> std::sync::MutexGuard<'_, DiagStore> {
    s.lock().unwrap_or_else(PoisonError::into_inner)
}

/// AUD-P1-9: dismisses Android's own "isn't responding" dialog (System UI, launcher) by choosing
/// "Wait" and records a device warning; true when there was one. The app's own ANR is left alone.
pub fn clear_system_anr(store: &Mutex<DiagStore>, port: u16, serial: &str) -> bool {
    let Some(pkg) = tumr_device::anr::system_anr(port, serial) else {
        return false;
    };
    let gone = tumr_device::anr::dismiss(port, serial);
    let msg = if gone {
        format!("Android's {pkg} was not responding (common right after the emulator starts); the runtime chose Wait and the dialog is gone")
    } else {
        format!("Android's {pkg} is not responding; choose Wait on the phone")
    };
    let mut d = tumr_diagnostics::from_message("device", &msg, Category::Device);
    d.severity = tumr_diagnostics::Severity::Warning;
    lock(store).problem(d);
    tracing::info!(package = %pkg, dismissed = gone, "system ANR dialog");
    true
}

/// Severity order of logcat levels.
fn level_rank(c: char) -> u8 {
    match c.to_ascii_uppercase() {
        'V' => 0,
        'D' => 1,
        'W' => 3,
        'E' => 4,
        'F' | 'A' => 5,
        _ => 2,
    }
}

/// `1731500000.123  1835  1835 E Tag     : message` (`logcat -v epoch`).
#[must_use]
pub fn parse_epoch_line(line: &str) -> Option<(u64, u32, char, String, String)> {
    let ms = tumr_diagnostics::crash::epoch_of(line)?;
    let mut it = line.split_whitespace();
    it.next()?;
    let pid = it.next()?.parse().ok()?;
    it.next()?; // tid
    let level = it.next()?.chars().next()?;
    // the tag runs to the first ": " after the level letter
    let after_level = line.find(&format!(" {level} "))? + 3;
    let tail = &line[after_level..];
    let (tag, msg) = tail.split_once(": ").unwrap_or((tail, ""));
    Some((ms, pid, level, tag.trim().to_string(), msg.to_string()))
}

/// Reads the device for the running app until dropped.
#[derive(Debug)]
pub struct Collector {
    stop: Arc<AtomicBool>,
}

impl Drop for Collector {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// Device time in ms. The run asks after the old app was stopped and before the new one starts, so
/// it is the exact border between the two (TB-65: two seconds earlier, a crash of the run before
/// was listed again).
#[must_use]
pub fn device_now_ms(port: u16, serial: &str) -> Option<u64> {
    parse_now_ms(&tumr_device::adb::shell(port, serial, "date +%s.%N").ok()?)
}

/// `1798041405.123456789` → ms; a `date` without `%N` gives whole seconds.
fn parse_now_ms(text: &str) -> Option<u64> {
    let (secs, frac) = text.trim().split_once('.').unwrap_or((text.trim(), ""));
    let digits: String = frac
        .chars()
        .take_while(char::is_ascii_digit)
        .take(3)
        .collect();
    let ms = if digits.len() == 3 {
        digits.parse().ok()?
    } else {
        0
    };
    Some(secs.parse::<u64>().ok()? * 1000 + ms)
}

fn since_arg(ms: u64) -> String {
    format!("{}.{:03}", ms / 1000, ms % 1000)
}

/// Told by the web page: its own errors, and its requests that failed.
fn of_page(d: &Diagnostic) -> bool {
    matches!(d.source.as_str(), "web" | "web-network")
}

/// A file with its line and column, as far as they are known.
type Place = (String, Option<u32>, Option<u32>);

struct Poll {
    port: u16,
    serial: String,
    package: String,
    since_ms: u64,
    crashes: usize,
    anrs: usize,
    pid: Option<u32>,
    last_ms: u64,
    seen_at_last: HashSet<String>,
    /// The project folder: React Native errors are located inside it (AUD-P0-2).
    project: PathBuf,
    /// Metro's port (TB-49); it stays the same while the app runs.
    bundler: Option<u16>,
    /// When Android's own "isn't responding" dialog was looked for.
    anr_looked: Option<std::time::Instant>,
    /// The app's processes at the last look (OPT-113).
    pids: HashSet<u32>,
    /// MATE-115: React Native has given up its live changes since the last look.
    lost_changes: bool,
    whose: Whose,
    /// Metro's answers per bundle position (`None`: not in the project / no answer), so an error
    /// that repeats on every render is mapped once.
    mapped: HashMap<tumr_diagnostics::JsFrame, Option<Place>>,
    /// TB-120: where each file stands in the code the app started with.
    moves: Arc<Mutex<tumr_adapter_react_native::places::Moves>>,
}

/// One `POST` to a server on this PC; the body of a 200 answer. Plain HTTP/1.1 with
/// `Connection: close` (Metro is the only caller's peer), chunked answers decoded.
fn post_local(port: u16, path: &str, body: &str, timeout: Duration) -> Option<String> {
    use std::io::{Read, Write};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let mut s = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(timeout)).ok()?;
    s.set_write_timeout(Some(timeout)).ok()?;
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).ok()?;
    let mut raw = Vec::new();
    let _ = s.take(4 << 20).read_to_end(&mut raw); // a timeout still leaves what arrived
    let text = String::from_utf8_lossy(&raw);
    let (head, rest) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        Some(dechunk(rest))
    } else {
        Some(rest.to_string())
    }
}

/// A chunked HTTP body → its content.
fn dechunk(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size, tail)) = rest.split_once("\r\n") {
        let Ok(n) = usize::from_str_radix(size.trim(), 16) else {
            break;
        };
        if n == 0 || tail.len() < n {
            break;
        }
        out.push_str(&tail[..n]);
        rest = tail[n..].strip_prefix("\r\n").unwrap_or(&tail[n..]);
    }
    out
}

/// TB-49: frames of one error that Metro is asked about; the app's own are among the innermost.
const MAPPED_FRAMES: usize = 50;
/// The app logs an error and keeps it at nearly the same moment.
const SAME_MOMENT_MS: u64 = 2000;

/// The kept error that is the one logged at `at` with `message`: the nearest in time.
fn same_error(logged: &[Logged], at: u64, message: &str) -> Option<usize> {
    logged
        .iter()
        .enumerate()
        .filter(|(_, l)| l.message == message && l.at_ms.abs_diff(at) <= SAME_MOMENT_MS)
        .min_by_key(|(_, l)| l.at_ms.abs_diff(at))
        .map(|(i, _)| i)
}

/// Metro's `/symbolicate` answer: the frames in the project, as function, file, line and
/// 1-based column.
fn own_places(answer: &str, project: &Path) -> Vec<(String, String, u32, Option<u32>)> {
    let v: Value = serde_json::from_str(answer).unwrap_or_default();
    let num = |v: &Value| u32::try_from(v.as_u64()?).ok();
    v["stack"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            // a frame Metro cannot map comes back with the bundle's address
            let file = f["file"].as_str().filter(|f| !f.starts_with("http"))?;
            let method = f["methodName"].as_str().filter(|m| !m.is_empty());
            Some((
                method.unwrap_or("anonymous").to_string(),
                project_file(file, project)?,
                num(&f["lineNumber"])?,
                num(&f["column"]).map(|c| c + 1),
            ))
        })
        .collect()
}

/// TB-127: Expo 54 names the file and leaves out the line (`"lineNumber":null`). The source map
/// has it; without the map the file alone is better than nothing.
fn from_map(f: &tumr_diagnostics::JsFrame, answer: &str) -> Option<Place> {
    let v: Value = serde_json::from_str(answer).ok()?;
    let frame = &v["stack"][0];
    let file = frame["file"].as_str().filter(|f| !f.starts_with("http"))?;
    if !frame["lineNumber"].is_null() {
        return None;
    }
    let place = tumr_diagnostics::metro_port(&f.url)
        .and_then(|port| tumr_adapter_react_native::places::map(port, &f.url))
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .and_then(|map| tumr_adapter_web::sourcemap::SourceMap::parse(&map))
        .and_then(|map| {
            let (_, line, column) = map.lookup(f.line.checked_sub(1)?, f.column)?;
            Some((line + 1, column + 1))
        });
    Some((file.to_string(), place.map(|p| p.0), place.map(|p| p.1)))
}

/// A path Metro reported, relative to the project when inside it and outside `node_modules`.
fn project_file(file: &str, project: &Path) -> Option<String> {
    let rel = tumr_adapter::problems::relative(file, project);
    tumr_diagnostics::classify::is_app_file(&rel).then_some(rel)
}

/// React Native has loaded its code: `Running "app" with {"rootTag":11,…}`.
fn app_loaded(tag: &str, message: &str) -> bool {
    tag == "ReactNativeJS" && message.starts_with("Running \"")
}

impl Poll {
    /// TB-120: beside the reading, as Metro may be busy.
    fn note_places(&self) {
        let Some(port) = self.bundler else { return };
        let (moves, package) = (self.moves.clone(), self.package.clone());
        std::thread::spawn(move || {
            let places = tumr_adapter_react_native::places::Places::of_app(port, &package);
            if places.is_none() {
                tracing::debug!(%package, "the places of its files are not known");
            }
            let mut moves = moves.lock().unwrap_or_else(PoisonError::into_inner);
            moves.started(places);
        });
    }

    fn moved(&self, port: u16, url: &str, line: u32) -> u32 {
        let mut moves = self.moves.lock().unwrap_or_else(PoisonError::into_inner);
        moves.line(port, url, line)
    }

    /// AUD-P0-2: React Native 0.77+ logs JS errors only here (`ReactNativeJS` at E), not
    /// through Metro, so they are read from the app's device log and mapped to their source
    /// line through Metro (outside the store's lock: that asks Metro over HTTP)
    fn js_errors(&mut self, store: &Mutex<DiagStore>, fresh: &[(u64, char, String, String)]) {
        let texts = tumr_diagnostics::group_js_errors(fresh);
        let mut logged = self.logged_errors(&texts);
        for (at, text) in texts {
            if let Some(p) = tumr_diagnostics::transform_error(&text, &self.project) {
                // Metro was asked about the saved file already (TB-47)
                lock(store).problem_once(tumr_diagnostics::from_problem(&p));
            } else if let Some(mut e) = tumr_diagnostics::parse_js_error(&text) {
                if !self.locate_thrown(at, &mut e, &mut logged) {
                    self.locate_js(&mut e);
                }
                lock(store).log_problem(self.whose, tumr_diagnostics::from_js_error(&e));
            }
        }
    }

    /// TB-49: what the app itself keeps of the errors in its log: with their own stacks. Asked
    /// only when there is an error.
    fn logged_errors(&self, texts: &[(u64, String)]) -> Vec<Logged> {
        let real = |t: &str| {
            tumr_diagnostics::transform_error(t, &self.project).is_none()
                && tumr_diagnostics::parse_js_error(t).is_some_and(|e| !e.warning)
        };
        match self.bundler {
            Some(port) if texts.iter().any(|(_, t)| real(t)) => {
                tumr_adapter_react_native::logged::errors(port, &self.package)
            }
            _ => Vec::new(),
        }
    }

    /// TB-49: places `e`, logged at `at`, on the innermost line of the project in the error's
    /// own stack. `false`: the app kept no such error, or none of its lines is the project's.
    fn locate_thrown(
        &self,
        at: u64,
        e: &mut tumr_diagnostics::JsError,
        logged: &mut Vec<Logged>,
    ) -> bool {
        let Some(port) = self.bundler else {
            return false;
        };
        let Some(i) = same_error(logged, at, &e.message) else {
            return false;
        };
        let own = logged.remove(i);
        let stack: Vec<Value> = own
            .frames
            .iter()
            .take(MAPPED_FRAMES)
            .map(|f| {
                json!({ "file": f.url, "lineNumber": self.moved(port, &f.url, f.line),
                    "column": f.column, "methodName": f.method })
            })
            .collect();
        let body = json!({ "stack": stack }).to_string();
        let answer = post_local(port, "/symbolicate", &body, Duration::from_secs(3));
        let places = own_places(answer.as_deref().unwrap_or(""), &self.project);
        let Some((_, file, line, column)) = places.first().cloned() else {
            return false;
        };
        let lines = places
            .iter()
            .map(|(method, file, line, _)| format!("at {method} ({file}:{line})"));
        e.stack.splice(0..0, lines);
        e.file = Some(file);
        e.line = Some(line);
        e.column = column;
        true
    }

    /// Maps the error's innermost app frame in a Metro bundle to its source line (at most three
    /// frames, each asked once). Without an answer the error keeps its component name only.
    fn locate_js(&mut self, e: &mut tumr_diagnostics::JsError) {
        for mut f in tumr_diagnostics::bundle_frames(e).into_iter().take(3) {
            if let Some(port) = tumr_diagnostics::metro_port(&f.url) {
                f.line = self.moved(port, &f.url, f.line);
            }
            let found = if let Some(v) = self.mapped.get(&f) {
                v.clone()
            } else {
                let v = tumr_diagnostics::metro_port(&f.url)
                    .and_then(|port| {
                        post_local(
                            port,
                            "/symbolicate",
                            &tumr_diagnostics::symbolicate_body(&f),
                            Duration::from_secs(3),
                        )
                    })
                    .and_then(|b| {
                        tumr_diagnostics::parse_symbolicated(&b).map_or_else(
                            || from_map(&f, &b),
                            |(file, l, c)| Some((file, Some(l), c)),
                        )
                    })
                    .and_then(|(file, l, c)| {
                        project_file(&file, &self.project).map(|rel| (rel, l, c))
                    });
                self.mapped.insert(f, v.clone());
                v
            };
            if let Some((file, line, column)) = found {
                e.file = Some(file);
                e.line = line;
                e.column = column;
                return;
            }
        }
    }

    fn shell(&self, cmd: &str) -> String {
        self.try_shell(cmd).unwrap_or_default()
    }

    /// `None` when adb could not ask the device (unplugged, rebooting): not "nothing there".
    fn try_shell(&self, cmd: &str) -> Option<String> {
        tumr_device::adb::shell_bytes(self.port, &self.serial, cmd, Duration::from_secs(10))
            .ok()
            .map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// One crash from the device: whose it is, and where in the source.
    fn crash(&self, store: &Mutex<DiagStore>, c: &tumr_diagnostics::CrashEvent) {
        let mut d = tumr_diagnostics::from_crash(c);
        let in_project = c.package.as_deref().is_some_and(|p| p.contains(':'));
        let hosted = self.whose == Whose::Mate && in_project && !mates_own(&c.stack);
        // TB-07: after the fingerprint, so a crash known from before stays the same problem
        let place = (!hosted)
            .then(|| crate::source_path::of_stack(&self.project, &c.stack))
            .flatten();
        if let Some((file, line)) = place {
            d.file = Some(file);
            d.line = Some(line);
        }
        let mut s = lock(store);
        s.log("logcat", 'F', Some("crash".into()), c.pid, &c.message);
        match self.whose {
            _ if hosted => s.hosted_problem(d),
            Whose::InMate if !in_project || mates_own(&c.stack) => {
                // nothing the project's code could repair
                d.origin = tumr_diagnostics::Origin::Environment;
                d.message = format!("TUMR Mate itself crashed: {}", d.message);
                s.problem(d);
            }
            _ => s.problem(d),
        }
    }

    #[allow(clippy::too_many_lines)] // one look: crashes, ANRs, the app's lines
    fn run(&mut self, store: &Mutex<DiagStore>) {
        // AUD-P1-9: about every 15 s, Android's own "isn't responding" dialog
        if self
            .anr_looked
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(15))
        {
            self.anr_looked = Some(std::time::Instant::now());
            clear_system_anr(store, self.port, &self.serial);
        }
        let since = since_arg(self.since_ms);
        // crash buffer: count only this package's crashes after the run started
        // USB-402: an unreachable device is skipped, not read as an empty (cleared) buffer, or
        // its crashes would be counted again after a reconnect
        let Some(text) = self.try_shell(&format!("logcat -d -b crash -v epoch -t {since}")) else {
            return;
        };
        let crashes: Vec<_> = tumr_diagnostics::parse_crash_buffer(&text)
            .into_iter()
            // TB-12: a crash in one of the app's own processes (`com.example:rn1`) counts too
            .filter(|c| {
                c.package
                    .as_deref()
                    .is_some_and(|p| tumr_device::app::is_app_process(p, &self.package))
            })
            .collect();
        if crashes.len() < self.crashes {
            self.crashes = 0; // the buffer was cleared
        }
        for c in &crashes[self.crashes..] {
            self.crash(store, c);
        }
        self.crashes = crashes.len();
        // ANR reports
        let text = self.shell(&format!("logcat -d -v epoch -s ActivityManager -t {since}"));
        let all = tumr_diagnostics::parse_anr(&text);
        let anrs: Vec<_> = all
            .iter()
            .filter(|a| tumr_device::app::is_app_process(&a.package, &self.package))
            .collect();
        if anrs.len() < self.anrs {
            self.anrs = 0;
        }
        for a in &anrs[self.anrs..] {
            let mut d = tumr_diagnostics::from_anr(a);
            if tumr_diagnostics::device_was_busy(a, &all) {
                d.origin = tumr_diagnostics::Origin::Environment;
                d.message = format!(
                    "{}; Android's own apps did not respond at that moment either: the device was overloaded, not the app at fault. Run it again when the device is calm",
                    d.message
                );
            }
            lock(store).problem(d);
        }
        self.anrs = anrs.len();
        // the app's own log lines, from every process of the app (TB-12: `:rn1`, `:apk`, …)
        let procs = tumr_device::app::pids(self.port, &self.serial, &self.package);
        let Some(&(main, _)) = procs.first() else {
            return;
        };
        if Some(main) != self.pid {
            self.pid = Some(main);
            self.last_ms = self.since_ms;
            self.seen_at_last.clear();
        }
        let ids: HashSet<u32> = procs.iter().map(|(p, _)| *p).collect();
        self.pids.clone_from(&ids);
        let text = if ids.len() == 1 {
            self.shell(&format!(
                "logcat -d -v epoch --pid={main} -t {}",
                since_arg(self.last_ms)
            ))
        } else {
            self.shell(&format!(
                "logcat -d -v epoch -t {}",
                since_arg(self.last_ms)
            ))
        };
        let mut s = lock(store);
        // new lines, kept for the React Native error reader below
        let mut fresh: Vec<(u64, char, String, String)> = Vec::new();
        for line in text.lines() {
            let Some((ms, lpid, level, tag, msg)) = parse_epoch_line(line) else {
                continue;
            };
            if !ids.contains(&lpid) {
                continue;
            }
            if ms < self.last_ms || (ms == self.last_ms && self.seen_at_last.contains(line)) {
                continue;
            }
            if ms > self.last_ms {
                self.last_ms = ms;
                self.seen_at_last.clear();
            }
            self.seen_at_last.insert(line.to_string());
            s.log("logcat", level, Some(tag.clone()), Some(lpid), &msg);
            fresh.push((ms, level, tag, msg));
        }
        drop(s);
        self.lost_changes |= fresh
            .iter()
            .any(|(_, _, tag, msg)| gave_up_changes(tag, msg));
        if fresh.iter().any(|(_, _, tag, msg)| app_loaded(tag, msg)) {
            self.note_places();
        }
        self.js_errors(store, &fresh);
        embedded_errors(store, &fresh, self.whose, &self.project);
        // EXPO-003: an Expo native module missing from the build (once per module)
        for (_, level, _, msg) in &fresh {
            if matches!(level, 'E' | 'W' | 'F') {
                if let Some(d) = tumr_diagnostics::missing_expo_module(msg) {
                    lock(store).problem_once(d);
                }
            }
        }
    }
}

/// MATE-115: React Native's own words when it takes no saved change any more: Metro does not know the
/// app's version of the code (two saves in quick succession), or was started again. The error screen
/// of the first save then stays for good. Only a reload helps, as the words say.
fn gave_up_changes(tag: &str, message: &str) -> bool {
    tag == "ReactNativeJS" && message.contains("Reload to reconnect.")
}

/// TB-09: errors of a web page in a `WebView` (Android logs them as `chromium`), placed on the
/// source line through the page's dev server source map; and Flutter errors.
fn embedded_errors(
    store: &Mutex<DiagStore>,
    fresh: &[(u64, char, String, String)],
    whose: Whose,
    project: &Path,
) {
    for (_, _, tag, msg) in fresh {
        if let Some(e) = tumr_diagnostics::embedded::parse_page_error(tag, msg) {
            // React shows an error of the server in the page too, with an address inside the
            // server. The server's own output has named the project's file; it came before the
            // save was counted, so its problem may be off the list again
            if e.url.starts_with("about://React/") {
                let bare = e.message.trim_start_matches("Uncaught ");
                let mut d = lock(store);
                let mut known = d.server_errors.iter().rev();
                if let Some(k) = known.find(|p| p.message.contains(bare)).cloned() {
                    d.problem(k);
                    continue;
                }
            }
            let (file, line) = page_source(&e, project)
                .map_or((Some(e.url.clone()), Some(e.line)), |(f, l)| {
                    (Some(f), Some(l))
                });
            lock(store).log_problem(
                whose,
                tumr_diagnostics::from_embedded_error(
                    "webview",
                    &e.message,
                    file,
                    line,
                    None,
                    Vec::new(),
                ),
            );
        }
    }
    for e in tumr_diagnostics::embedded::flutter_errors(fresh) {
        lock(store).log_problem(
            whose,
            tumr_diagnostics::from_embedded_error(
                "flutter", &e.message, e.file, e.line, e.column, e.stack,
            ),
        );
    }
}

/// TB-09: the source file and line of a page error, from the dev server's source map (the page's
/// URL names the port; on a phone it is the PC's port through `adb reverse`).
fn page_source(e: &tumr_diagnostics::embedded::PageError, project: &Path) -> Option<(String, u32)> {
    use tumr_adapter_web::sourcemap::{map_ref, source_path, MapRef, SourceMap};
    let port = tumr_diagnostics::embedded::dev_port(&e.url)?;
    let path = e.url.splitn(4, '/').nth(3).map(|p| format!("/{p}"))?;
    let plain = path.split('?').next().unwrap_or(&path);
    let script = tumr_adapter_web::cdp::http_get(port, &path)?;
    let Some(map) = map_ref(&script, plain) else {
        // served as it is
        let rel = plain.trim_matches('/');
        let rel = if rel.is_empty() { "index.html" } else { rel };
        return (!rel.contains("..") && project.join(rel).is_file())
            .then(|| (rel.to_string(), e.line));
    };
    let text = match map {
        MapRef::Inline(t) => t,
        MapRef::Url(u) => tumr_adapter_web::cdp::http_get(port, &u)?,
    };
    let map = SourceMap::parse(&serde_json::from_str(&text).ok()?)?;
    let row = e.line.checked_sub(1)?;
    let served = script.lines().nth(usize::try_from(row).ok()?).unwrap_or("");
    let (src, line, _) = map.lookup(row, column_of(&e.message, served))?;
    let src = source_path(src)?.trim_start_matches('/').to_string();
    // some servers (Vite) name the source as seen from the script's own folder
    let beside = plain
        .trim_start_matches('/')
        .rsplit_once('/')
        .map(|(folder, _)| format!("{folder}/{src}"))
        .filter(|p| !project.join(&src).is_file() && project.join(p).is_file());
    Some((beside.unwrap_or(src), line + 1))
}

/// Android's log names only the line of a page error, and one served line often comes from several
/// lines of the source (Vite: 18 instead of 19). The longest word of the message that stands in
/// that line (`x is not defined`, `reading 'name'`) tells where; else where its code begins.
fn column_of(message: &str, served: &str) -> u32 {
    let words = message.split(|c: char| !c.is_alphanumeric() && c != '_' && c != '$');
    let at = words
        .filter(|w| w.len() > 1 && !w.ends_with("Error"))
        .filter_map(|w| Some((w.len(), served.find(w)?)))
        .max_by_key(|(len, at)| (*len, std::cmp::Reverse(*at)))
        .map_or_else(|| served.len() - served.trim_start().len(), |(_, at)| at);
    u32::try_from(at).unwrap_or(0)
}

/// TB-50: the crashes of an app that was started by a run which then failed (no [`Collector`]
/// was running yet). Whether there was one.
pub fn collect_crash(
    store: &Mutex<DiagStore>,
    port: u16,
    serial: &str,
    package: &str,
    since_ms: u64,
    project: &Path,
) -> bool {
    let mut poll = Poll {
        port,
        serial: serial.to_string(),
        package: package.to_string(),
        since_ms,
        crashes: 0,
        anrs: 0,
        pid: None,
        last_ms: since_ms,
        seen_at_last: HashSet::new(),
        project: project.to_path_buf(),
        bundler: None,
        mapped: HashMap::new(),
        moves: Arc::default(),
        anr_looked: None,
        pids: HashSet::new(),
        lost_changes: false,
        whose: Whose::App,
    };
    poll.run(store);
    lock(store)
        .problems
        .entries()
        .iter()
        .any(|e| e.diagnostic.category == Category::Crash)
}

/// OPT-113: how long the device is left alone while its live log says nothing about the app; then
/// it is asked all the same, in case the live log missed something.
const ASK_ANYWAY: Duration = Duration::from_secs(10);

/// OPT-113: where the live log of the run's device is, if it is followed.
pub type LiveLog = Box<dyn Fn() -> Option<Arc<Mutex<crate::device_logs::Buffer>>> + Send>;

/// MATE-115: what to do when the app has given up its live changes.
pub type LostChanges = Box<dyn Fn() + Send>;

/// It is loaded again at most this often: a project may break the connection each time.
const RELOAD_AGAIN: Duration = Duration::from_secs(15);

/// Starts reading `package`'s crashes, ANRs and log lines on the device: every 1.5 s while the
/// device's live log has news about the app, else every 10 s.
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn start_collector(
    store: Arc<Mutex<DiagStore>>,
    port: u16,
    serial: &str,
    package: &str,
    since_ms: u64,
    project: &Path,
    bundler: Option<u16>,
    route: crate::run_api::Route,
    live: LiveLog,
    lost: LostChanges,
) -> Collector {
    // TB-63: the first start counts like a reload
    lock(&store).reloaded = Some(std::time::Instant::now());
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let mut poll = Poll {
        port,
        serial: serial.to_string(),
        package: package.to_string(),
        since_ms,
        crashes: 0,
        anrs: 0,
        pid: None,
        last_ms: since_ms,
        seen_at_last: HashSet::new(),
        project: project.to_path_buf(),
        bundler,
        mapped: HashMap::new(),
        moves: Arc::default(),
        anr_looked: None,
        pids: HashSet::new(),
        lost_changes: false,
        whose: match route {
            crate::run_api::Route::Preview => Whose::InMate,
            _ if crate::mate_api::is_mate(package) => Whose::Mate,
            _ => Whose::App,
        },
    };
    let _ = std::thread::Builder::new()
        .name("tumr-diagnostics".into())
        .spawn(move || {
            let (mut seen, mut asked) = (0, None::<std::time::Instant>);
            let mut reloaded = None::<std::time::Instant>;
            while !flag.load(Ordering::SeqCst) {
                let begun = std::time::Instant::now();
                // without a live log every look goes to the device, as before
                let news = live().is_none_or(|b| {
                    let b = b.lock().unwrap_or_else(PoisonError::into_inner);
                    let (news, next) = b.news(seen, &poll.pids);
                    seen = next;
                    news
                });
                if news || asked.is_none_or(|t| t.elapsed() >= ASK_ANYWAY) {
                    asked = Some(begun);
                    poll.run(&store);
                }
                if std::mem::take(&mut poll.lost_changes)
                    && reloaded.is_none_or(|t| t.elapsed() >= RELOAD_AGAIN)
                {
                    reloaded = Some(begun);
                    lost();
                }
                lock(&store).looked = Some(begun);
                for _ in 0..15 {
                    if flag.load(Ordering::SeqCst) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
    Collector { stop }
}

fn parse_category(s: &str) -> Result<Category, RpcError> {
    Ok(match s {
        "environment" => Category::Environment,
        "build" => Category::Build,
        "runtime" => Category::Runtime,
        "crash" => Category::Crash,
        "device" => Category::Device,
        "network" => Category::Network,
        other => {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                "unknown category '{other}': environment, build, runtime, crash, device or network"
            ),
            ))
        }
    })
}

/// An entry as clients see it: sanitised, and without the stack unless asked. `checking`: listed
/// from before a reload or rebuild that is still running (AUD-P2-25); `remains`: from before the
/// last reload, in a file that did not change (TB-48).
fn entry_json_with(e: &Entry, stack: bool, checking: bool, remains: bool) -> Value {
    let mut d = sanitize_diagnostic(&e.diagnostic);
    let frames = d.stack.len();
    if !stack {
        d.stack.clear();
    }
    let mut v = serde_json::to_value(&d).unwrap_or(Value::Null);
    v["count"] = json!(e.count);
    v["first_seen_ms"] = json!(e.first_seen_ms);
    v["last_seen_ms"] = json!(e.last_seen_ms);
    v["seq"] = json!(e.seq);
    v["stack_frames"] = json!(frames);
    if checking {
        v["checking"] = json!(true);
    }
    if remains {
        v["may_remain"] = json!(true);
    }
    v
}

/// `diagnostics.flag` (AUD-P1-7, "Send to agent"): the agent's next stop hook reports this
/// problem even if it was reported before.
pub fn flag(state: &ApiState, id: Id, p: &DiagnosticGetParams) -> Response {
    let mut s = lock(&state.diag);
    if !s.problems.contains(&p.fingerprint) {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("no diagnostic {} in the current run", p.fingerprint),
            ),
        );
    }
    s.flagged.insert(p.fingerprint.clone());
    ok(id, &json!({ "flagged": p.fingerprint }))
}

/// The source lines around a problem (AUD-P1-11), for "Copy" and agents: `around` lines before
/// and after `line`, sanitised like every other text that leaves the Core. Only a file inside
/// `project` (after resolving `..` and links) and at most 2 MB is read.
#[must_use]
pub fn code_context(project: &Path, file: &str, line: u32, around: u32) -> Option<Value> {
    if line == 0 {
        return None;
    }
    let root = std::fs::canonicalize(project).ok()?;
    let path = Path::new(file);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        project.join(path)
    };
    let full = std::fs::canonicalize(full).ok()?;
    if !full.starts_with(&root) || std::fs::metadata(&full).ok()?.len() > 2 << 20 {
        return None;
    }
    let text = String::from_utf8_lossy(&std::fs::read(&full).ok()?).into_owned();
    let first = line.saturating_sub(around).max(1);
    let lines: Vec<String> = text
        .lines()
        .skip(usize::try_from(first - 1).ok()?)
        .take(usize::try_from(line - first + around + 1).ok()?)
        .map(|l| sanitize(l.trim_end()))
        .collect();
    (!lines.is_empty()).then(|| json!({ "first": first, "line": line, "lines": lines }))
}

/// `diagnostics.list`.
pub fn list(state: &ApiState, id: Id, p: &DiagnosticsParams) -> Response {
    let cat = match p.category.as_deref().map(parse_category).transpose() {
        Ok(c) => c,
        Err(e) => return Response::err(Some(id), e),
    };
    let s = lock(&state.diag);
    let mut counts = serde_json::Map::new();
    for e in s.problems.entries() {
        let k = serde_json::to_value(e.diagnostic.category)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let n = counts.get(&k).and_then(Value::as_u64).unwrap_or(0);
        counts.insert(k, json!(n + 1));
    }
    let mut picked: Vec<&Entry> = s
        .problems
        .since(p.since.unwrap_or(0))
        .filter(|e| cat.is_none_or(|c| e.diagnostic.category == c))
        .collect();
    let limit = p.limit.unwrap_or(50).clamp(1, 500);
    if picked.len() > limit {
        // keep the most recently seen
        picked.sort_by_key(|e| std::cmp::Reverse(e.seq));
        picked.truncate(limit);
        picked.sort_by_key(|e| e.first_seen_ms);
    }
    let entries: Vec<Value> = picked
        .iter()
        .map(|e| {
            let fp = &e.diagnostic.fingerprint;
            entry_json_with(e, p.stack, s.is_checking(fp), s.may_remain(fp))
        })
        .collect();
    ok(
        id,
        &json!({
            "entries": entries,
            "counts": counts,
            "total": s.problems.len(),
            "cursor": s.problems.cursor(),
            "run": state.run_info.lock().unwrap_or_else(PoisonError::into_inner).clone(),
        }),
    )
}

/// `diagnostics.get`.
pub fn get(state: &ApiState, id: Id, p: &DiagnosticGetParams) -> Response {
    let project = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|r| PathBuf::from(&r.project));
    let s = lock(&state.diag);
    match s.problems.get(&p.fingerprint) {
        Some(e) => {
            let fp = &e.diagnostic.fingerprint;
            let mut v = entry_json_with(e, true, s.is_checking(fp), s.may_remain(fp));
            if let (Some(root), Some(file), Some(line)) =
                (&project, &e.diagnostic.file, e.diagnostic.line)
            {
                if let Some(code) = code_context(root, file, line, 3) {
                    v["code"] = code;
                }
            }
            ok(id, &v)
        }
        None => Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("no diagnostic {} in the current run", p.fingerprint),
            ),
        ),
    }
}

/// `logs.tail`.
pub fn logs(state: &ApiState, id: Id, p: &LogsParams) -> Response {
    let min = p
        .level
        .as_deref()
        .and_then(|l| l.chars().next())
        .map(level_rank);
    let grep = p.grep.as_deref().map(str::to_lowercase);
    let s = lock(&state.diag);
    let mut lines: Vec<Value> = s
        .logs
        .iter()
        .filter(|l| l.seq > p.since.unwrap_or(0))
        .filter(|l| p.source.as_deref().is_none_or(|src| src == l.source))
        .filter(|l| min.is_none_or(|m| level_rank(l.level) >= m))
        .filter_map(|l| {
            let mut l = l.clone();
            l.text = sanitize(&l.text);
            if grep.as_deref().is_some_and(|g| {
                !l.text.to_lowercase().contains(g)
                    && !l.tag.as_deref().unwrap_or("").to_lowercase().contains(g)
            }) {
                return None;
            }
            serde_json::to_value(l).ok()
        })
        .collect();
    let limit = p.limit.unwrap_or(200).clamp(1, 5000);
    let skip = lines.len().saturating_sub(limit);
    lines.drain(..skip);
    ok(id, &json!({ "lines": lines, "cursor": s.log_cursor() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_react_native_that_wants_a_reload_is_heard() {
        for m in [
            "Metro and the client are out of sync. Reload to reconnect.",
            "Metro has restarted since the last edit. Reload to reconnect.",
        ] {
            assert!(super::gave_up_changes("ReactNativeJS", m));
        }
        assert!(!super::gave_up_changes("ReactNativeJS", "Reload the list"));
        assert!(!super::gave_up_changes("Chat", "Reload to reconnect."));
    }

    #[test]
    fn epoch_lines_are_split() {
        let (ms, pid, level, tag, msg) =
            parse_epoch_line("  1731500000.123  1835  1840 E flutter : boom: x").unwrap();
        assert_eq!((ms, pid, level), (1_731_500_000_123, 1835, 'E'));
        assert_eq!((tag.as_str(), msg.as_str()), ("flutter", "boom: x"));
        assert!(parse_epoch_line("--------- beginning of main").is_none());
    }

    #[test]
    fn dependency_warnings_go_to_the_logs_not_the_problems() {
        // EXPO-006: 51 Kotlin deprecation warnings inside node_modules buried real problems
        let mut s = DiagStore::default();
        let warning = |file: &str| {
            tumr_diagnostics::from_problem(&tumr_adapter::Problem {
                severity: tumr_adapter::Severity::Warning,
                message: "'class NativeArrayBuffer : Destructible' is deprecated.".into(),
                file: Some(file.into()),
                line: Some(42),
                column: None,
                source: "kotlinc".into(),
            })
        };
        s.problem(warning(
            "D:/p/node_modules/expo-modules-core/android/src/main/java/A.kt",
        ));
        assert_eq!(s.problems.len(), 0, "not a problem of the project");
        assert_eq!(s.log_cursor(), 1, "kept in the logs");
        assert!(s.logs[0].text.starts_with("warning in a dependency:"));
        s.problem(warning("app/src/main/java/com/x/MainActivity.kt"));
        assert_eq!(s.problems.len(), 1, "the project's own warning stays");
    }

    #[test]
    fn problems_and_logs_survive_a_core_restart() {
        // DEC-022: saved by one Core, read back by the next
        let mut s = DiagStore::default();
        s.log("tool", 'I', None, None, "building");
        s.log(
            "logcat",
            'E',
            Some("AndroidRuntime".into()),
            Some(42),
            "FATAL EXCEPTION",
        );
        s.problem(tumr_diagnostics::from_message(
            "kotlinc",
            "Unresolved reference: foo",
            Category::Build,
        ));
        s.problem(tumr_diagnostics::from_message(
            "kotlinc",
            "Unresolved reference: foo",
            Category::Build,
        ));
        let before = s.signature();
        let json = s.snapshot_json();
        let mut next = DiagStore::default();
        next.restore_json(&json).unwrap();
        assert_eq!(next.problems.len(), 1);
        assert_eq!(next.problems.entries()[0].count, 2);
        assert_eq!(next.signature(), before, "cursors continue where they were");
        assert_eq!(next.logs.len(), 2);
        assert_eq!(next.logs[1].source, "logcat");
        assert_eq!(next.logs[1].tag.as_deref(), Some("AndroidRuntime"));
        next.problem(tumr_diagnostics::from_message("x", "new", Category::Build));
        assert!(
            next.problems.cursor() > before.0,
            "a new problem gets a newer cursor"
        );
        assert!(next.restore_json("not json").is_err());
    }

    #[test]
    fn store_counts_and_keeps_the_cursor_across_runs() {
        let mut s = DiagStore::default();
        s.log("tool", 'I', None, None, "a");
        s.problem(tumr_diagnostics::from_message("x", "one", Category::Build));
        let d = tumr_diagnostics::from_message("x", "one", Category::Build);
        s.problem_once(d);
        assert_eq!(
            s.problems.entries()[0].count,
            1,
            "problem_once does not count twice"
        );
        s.reset();
        s.log("tool", 'I', None, None, "b");
        assert_eq!(s.log_cursor(), 2);
        assert_eq!(s.problems.len(), 0);
    }

    #[test]
    fn an_error_told_twice_is_listed_once_with_its_line() {
        let error = |message: &str, line: Option<u32>| {
            let mut d = tumr_diagnostics::from_message("web", message, Category::Runtime);
            (d.file, d.line) = (Some("app/page.js".into()), line);
            d.fingerprint = format!("{message}{line:?}");
            d
        };
        let (browser, server) = ("Uncaught ReferenceError: x", "ReferenceError: x");
        for server_first in [true, false] {
            let mut s = DiagStore::default();
            if server_first {
                s.problem(error(server, Some(18)));
            }
            s.problem(error(browser, None));
            if !server_first {
                s.problem(error(server, Some(18)));
            }
            let lines: Vec<_> = s
                .problems
                .entries()
                .iter()
                .map(|e| e.diagnostic.line)
                .collect();
            assert_eq!(lines, [Some(18)], "server first: {server_first}");
        }
        // both know the line
        for (first, second) in [(server, browser), (browser, server)] {
            let mut s = DiagStore::default();
            s.problem(error(first, Some(18)));
            s.problem(error(second, Some(18)));
            s.problem(error(second, Some(40)));
            assert_eq!(s.problems.len(), 2, "the same words elsewhere are another");
        }
    }

    #[test]
    fn a_page_error_is_looked_up_where_its_word_stands() {
        let line = r#"    }, this), jsxDEV("h1", { children: missing.name })"#;
        let at = |m: &str| column_of(m, line) as usize;
        assert_eq!(
            at("Uncaught ReferenceError: missing is not defined"),
            line.find("missing").unwrap()
        );
        assert_eq!(
            at("Uncaught TypeError: Cannot read properties of undefined (reading 'name')"),
            line.find("name").unwrap()
        );
        assert_eq!(at("Uncaught Error: 42!"), 4);
    }

    /// TB-126: the browser reported the new code's error before TUMR noticed the save.
    #[test]
    fn an_error_newer_than_the_save_stays() {
        let tmp = crate::test_support::TempRoot::new("diag-newer");
        let file = tmp.path().join("App.jsx");
        let mut s = DiagStore {
            context: Some(tumr_diagnostics::Context {
                project: Some(tmp.path().display().to_string()),
                ..tumr_diagnostics::Context::default()
            }),
            ..DiagStore::default()
        };
        let error = || {
            let mut d =
                tumr_diagnostics::from_message("web", "x is not defined", Category::Runtime);
            d.file = Some("App.jsx".into());
            d
        };
        let saved: BTreeSet<String> = ["App.jsx".to_string()].into();
        std::fs::write(&file, "x").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        s.problem(error());
        s.reload_started(Some(&saved));
        s.reload_finished();
        assert_eq!(
            s.problems.entries().len(),
            1,
            "it belongs to the saved code"
        );
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(&file, "y").unwrap();
        s.reload_started(Some(&saved));
        s.reload_finished();
        assert!(s.problems.entries().is_empty(), "older than the repair");
        // the page itself, asked for while its code was broken; it stayed in the list for good
        s.problem(tumr_diagnostics::from_message(
            "web-network",
            "HTTP 500 for http://localhost:8209/",
            Category::Runtime,
        ));
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(&file, "z").unwrap();
        s.reload_started(Some(&saved));
        s.reload_finished();
        assert!(s.problems.entries().is_empty(), "asked for again");
    }

    #[test]
    fn a_reload_drops_old_build_and_runtime_problems_but_keeps_crashes() {
        let mut s = DiagStore::default();
        s.problem(tumr_diagnostics::from_message(
            "dart",
            "old compile error",
            Category::Build,
        ));
        s.problem(tumr_diagnostics::from_message(
            "flutter",
            "old widget error",
            Category::Runtime,
        ));
        s.problem(tumr_diagnostics::from_message(
            "logcat",
            "crashed earlier",
            Category::Crash,
        ));
        s.reload_started(None);
        let left = |s: &DiagStore| -> Vec<String> {
            s.problems
                .entries()
                .iter()
                .map(|e| e.diagnostic.message.clone())
                .collect()
        };
        // AUD-P2-25: still listed while the build runs, marked as checking
        assert_eq!(left(&s).len(), 3);
        assert_eq!(s.checking.len(), 2, "build and runtime, not the crash");
        // the new build reports the runtime error again: it stays, the compile error is fixed
        s.problem(tumr_diagnostics::from_message(
            "flutter",
            "old widget error",
            Category::Runtime,
        ));
        s.reload_finished();
        assert_eq!(left(&s), ["old widget error", "crashed earlier"]);
        assert!(s.checking.is_empty());
    }

    /// TB-64: the agent fixed the crash in its file; it stayed listed and looked like a new one.
    #[test]
    fn a_crash_goes_when_its_own_file_was_saved() {
        let crash = |file: &str| {
            let mut d = tumr_diagnostics::from_message("logcat", file, Category::Crash);
            d.file = Some(file.into());
            d
        };
        let saved = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        let mut s = DiagStore::default();
        s.problem(crash("app/src/Names.kt"));
        s.problem(crash("app/src/Other.kt"));
        s.problem(crash("ActivityThread.java"));
        s.reload_started(Some(&saved(&["app/src/Names.kt"])));
        s.reload_finished();
        let left: Vec<_> = s
            .problems
            .entries()
            .iter()
            .map(|e| e.diagnostic.message.clone())
            .collect();
        assert_eq!(left, ["app/src/Other.kt", "ActivityThread.java"]);
        // the user's own reload keeps the history
        s.reload_started(None);
        s.reload_finished();
        assert_eq!(s.problems.len(), 2);
        // it crashed again: listed
        s.reload_started(Some(&saved(&["app/src/Other.kt"])));
        s.problem(crash("app/src/Other.kt"));
        s.reload_finished();
        assert_eq!(s.problems.len(), 2);
    }

    /// TB-78: working on Mate, a crash of the project in it is named and never sent to the agent.
    #[test]
    fn a_hosted_projects_crash_is_not_mates() {
        let own = |f: &[&str]| mates_own(&f.iter().map(|s| (*s).to_string()).collect::<Vec<_>>());
        assert!(own(&[
            "at android.app.Activity.performCreate(Activity.java:1)",
            "at com.tumr.mate.engine.ReactActivity.onCreate(ReactActivity.kt:40)",
        ]));
        assert!(!own(&[
            "at com.example.live.MainActivity.boom(MainActivity.kt:9)",
            "at com.tumr.mate.engine.HostedApk.start(HostedApk.kt:80)",
        ]));
        assert!(!own(&["at com.facebook.react.bridge.X.y(X.java:3)"]));
        let mut s = DiagStore {
            context: Some(tumr_diagnostics::Context {
                project: Some("D:\\mate".into()),
                ..Default::default()
            }),
            hosted: Some(Hosted {
                name: "shop".into(),
                path: Some("D:\\work\\shop".into()),
            }),
            ..Default::default()
        };
        s.hosted_problem(tumr_diagnostics::from_message(
            "logcat",
            "boom",
            Category::Crash,
        ));
        s.problem(tumr_diagnostics::from_message(
            "logcat",
            "boom",
            Category::Crash,
        ));
        let e = s.problems.entries();
        assert_eq!(e[0].diagnostic.message, "[shop, open in TUMR Mate] boom");
        assert!(!s.of_the_run(&e[0].diagnostic));
        assert!(s.of_the_run(&e[1].diagnostic));
    }

    /// TB-82: Android restarted the old app while the repair was built, and it crashed again.
    #[test]
    fn a_crash_of_the_old_app_does_not_outlive_the_repair() {
        let crash = || {
            let mut d = tumr_diagnostics::from_message("logcat", "boom", Category::Crash);
            d.file = Some("app/src/Main.kt".into());
            d
        };
        let saved: BTreeSet<_> = ["app/src/Main.kt".to_string()].into();
        let mut s = DiagStore::default();
        s.problem(crash());
        s.reload_started(Some(&saved));
        s.problem(crash());
        assert!(s.is_checking(&crash().fingerprint));
        s.app_starts();
        s.reload_finished();
        assert!(s.problems.is_empty());
        // the new app crashes too: listed, also when the old one had before
        s.problem(crash());
        s.reload_started(Some(&saved));
        s.problem(crash());
        s.app_starts();
        s.problem(crash());
        s.reload_finished();
        assert_eq!(s.problems.len(), 1);
    }

    /// TB-63: right after a reload nothing is known yet; one look a second later settles it.
    #[test]
    fn a_reload_is_unseen_until_the_device_was_looked_at() {
        let mut s = DiagStore::default();
        assert!(!s.unseen(), "nothing was reloaded");
        s.reload_started(None);
        s.reload_finished();
        assert!(s.unseen());
        let end = s.reloaded.unwrap();
        s.looked = Some(end); // this look had begun too early to see a crash
        assert!(s.unseen());
        s.looked = Some(end + Duration::from_millis(1100));
        assert!(!s.unseen());
        s.reload_finished();
        s.looked = Some(end);
        assert!(s.unseen());
    }

    /// TB-48: an error that needs a tap to show again stays when another file was saved, and
    /// goes when its own file was saved or the user asked for the reload.
    #[test]
    fn an_error_in_a_file_that_was_not_saved_stays_listed() {
        let error = |file: Option<&str>, message: &str| {
            tumr_diagnostics::from_embedded_error(
                "flutter",
                message,
                file.map(Into::into),
                Some(100),
                None,
                Vec::new(),
            )
        };
        let saved = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        let tap = error(Some(r"lib\calculator.dart"), "FormatException");
        let fp = tap.fingerprint.clone();
        let mut s = DiagStore::default();
        s.problem(tap.clone());
        s.problem(error(Some("lib/main.dart"), "in the saved file"));
        s.problem(error(None, "no place known"));
        s.problem(error(
            Some("C:/flutter/packages/x.dart"),
            "outside the project",
        ));
        s.problem(tumr_diagnostics::from_message("dart", "e", Category::Build));
        s.reload_started(Some(&saved(&["lib/main.dart"])));
        s.reload_finished();
        assert_eq!(s.problems.len(), 1);
        assert!(s.problems.contains(&fp) && s.may_remain(&fp) && !s.is_checking(&fp));
        // seen again: an ordinary problem
        s.problem(tap.clone());
        assert!(!s.may_remain(&fp));
        // its own file saved (Windows ignores the case): gone
        s.reload_started(Some(&saved(&["lib/Calculator.dart"])));
        s.reload_finished();
        assert_eq!(s.problems.len(), 0);
        // TB-110: they came into the list after the repair; only the saved file's error goes
        s.problem(tap.clone());
        s.problem(error(Some("lib/main.dart"), "late"));
        s.repaired(&saved(&["lib/main.dart"]));
        assert!(s.problems.len() == 1 && s.problems.contains(&fp));
        // the user's own reload checks everything
        s.problem(tap);
        s.reload_started(Some(&saved(&["lib/main.dart"])));
        s.reload_finished();
        s.reload_started(None);
        s.reload_finished();
        assert_eq!(s.problems.len(), 0);
        assert!(!s.may_remain(&fp));
    }

    #[test]
    fn chunked_bodies_are_joined() {
        assert_eq!(
            dechunk("5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n"),
            "hello world"
        );
        assert_eq!(dechunk("zz\r\n"), "");
    }

    #[test]
    fn only_files_inside_the_project_count() {
        let root = Path::new(r"D:\Work\my app");
        assert_eq!(
            project_file(r"D:\Work\my app\src\App.tsx", root).as_deref(),
            Some("src/App.tsx")
        );
        assert_eq!(
            project_file(r"D:\Work\my app\node_modules\react\x.js", root),
            None
        );
        assert_eq!(project_file(r"C:\elsewhere\x.js", root), None);
    }

    /// A stand-in Metro on a free local port answers `/symbolicate` once (chunked, like Node).
    fn fake_metro(answer: &'static str) -> u16 {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut c, _)) = l.accept() {
                let mut buf = [0u8; 4096];
                let _ = c.read(&mut buf);
                let r = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{answer}\r\n0\r\n\r\n",
                    answer.len()
                );
                let _ = c.write_all(r.as_bytes());
            }
        });
        port
    }

    fn poll_for(project: &str) -> Poll {
        Poll {
            port: 0,
            serial: String::new(),
            package: String::new(),
            since_ms: 0,
            crashes: 0,
            anrs: 0,
            pid: None,
            last_ms: 0,
            seen_at_last: HashSet::new(),
            project: PathBuf::from(project),
            bundler: None,
            mapped: HashMap::new(),
            moves: Arc::default(),
            anr_looked: None,
            pids: HashSet::new(),
            lost_changes: false,
            whose: Whose::App,
        }
    }

    #[test]
    fn a_react_native_error_is_mapped_through_metro() {
        let port = fake_metro(
            r#"{"stack":[{"file":"D:/Work/rn/src/Keypad.tsx","lineNumber":41,"column":6,"methodName":"Keypad"}]}"#,
        );
        let text = format!("{{ [Error: boom]\n  componentStack: '\n    at Keypad (http://10.0.2.2:{port}/src/Keypad.bundle//&platform=android:120:9)\n    at RCTView (<anonymous>)',\n  isComponentError: true }}");
        let mut e = tumr_diagnostics::parse_js_error(&text).unwrap();
        let mut poll = poll_for(r"D:\Work\rn");
        poll.locate_js(&mut e);
        assert_eq!(
            (e.file.as_deref(), e.line, e.column),
            (Some("src/Keypad.tsx"), Some(41), Some(7))
        );
        // asked once: the same position again is answered from memory (the fake is gone)
        let mut again = tumr_diagnostics::parse_js_error(&text).unwrap();
        poll.locate_js(&mut again);
        assert_eq!(again.line, Some(41));
    }

    /// TB-127: the answer of Expo 54, seen on 2026-12-30; here the map is not served either.
    #[test]
    fn a_file_without_its_line_is_still_named() {
        let port = fake_metro(
            r#"{"codeFrame":null,"stack":[{"file":"D:\\Work\\ex54\\App.js","lineNumber":null,"column":null,"methodName":"App","collapse":true}]}"#,
        );
        let text = format!("{{ [ReferenceError: Property 'x' doesn't exist]\n  componentStack: '\n    at App (http://localhost:{port}/App.bundle//&platform=android:21:19)',\n  isComponentError: true }}");
        let mut e = tumr_diagnostics::parse_js_error(&text).unwrap();
        poll_for(r"D:\Work\ex54").locate_js(&mut e);
        assert_eq!((e.file.as_deref(), e.line), (Some("App.js"), None));
    }

    /// TB-49: two errors with one message, thrown in two files, are two problems.
    #[test]
    fn an_error_is_placed_where_it_was_thrown() {
        use tumr_adapter_react_native::logged::Frame;
        let kept = |at_ms, method: &str, line| Logged {
            at_ms,
            message: "Error: boom".into(),
            frames: vec![Frame {
                method: method.into(),
                url: "http://localhost:8081/index.bundle//&platform=android".into(),
                line,
                column: 23,
            }],
        };
        let mut logged = vec![kept(5_010, "press", 86195), kept(9_002, "dot", 86339)];
        let mut poll = poll_for(r"D:\Work\rn");
        poll.bundler = Some(fake_metro(
            r#"{"stack":[{"file":"D:/Work/rn/node_modules/react/x.js","lineNumber":3,"column":0,"methodName":"run"},{"file":"D:/Work/rn/src/calculator.ts","lineNumber":26,"column":10,"methodName":"dot"},{"file":"D:/Work/rn/App.tsx","lineNumber":42,"column":13,"methodName":"press"}]}"#,
        ));
        let mut e = tumr_diagnostics::parse_js_error("[Error: boom]").unwrap();
        assert!(poll.locate_thrown(9_000, &mut e, &mut logged));
        let place = (e.file.as_deref(), e.line, e.column);
        assert_eq!(place, (Some("src/calculator.ts"), Some(26), Some(11)));
        assert_eq!(
            e.stack,
            ["at dot (src/calculator.ts:26)", "at press (App.tsx:42)"]
        );
        // the other one is left for its own log line; a later one was not kept
        assert_eq!(logged.len(), 1);
        assert_eq!(same_error(&logged, 5_000, "Error: boom"), Some(0));
        assert_eq!(same_error(&logged, 9_000, "Error: boom"), None);
        assert_eq!(same_error(&logged, 5_000, "Error: other"), None);
    }

    #[test]
    fn without_metro_the_error_keeps_its_component_only() {
        // a port nothing listens on
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let text = format!("{{ [Error: boom]\n  componentStack: '\n    at App (http://10.0.2.2:{port}/App.bundle//&platform=android:92:40)',\n  isComponentError: true }}");
        let mut e = tumr_diagnostics::parse_js_error(&text).unwrap();
        poll_for(r"D:\Work\rn").locate_js(&mut e);
        assert_eq!(e.file, None);
        let d = tumr_diagnostics::from_js_error(&e);
        assert_eq!(d.message, "Error: boom (in component <App>)");
    }

    #[test]
    fn agent_notes_go_into_the_feed() {
        let mut s = DiagStore::default();
        s.note(
            "connected",
            "Claude Code connected itself through its plugin".into(),
        );
        s.note("gave_up", "Stopped sending Grok Build back".into());
        let kinds: Vec<_> = s.feed.iter().map(|e| e.kind).collect();
        assert_eq!(kinds, ["connected", "gave_up"]);
        // a new run keeps the feed
        s.reset();
        assert_eq!(s.feed.len(), 2);
    }

    #[test]
    fn the_feed_records_what_the_agent_was_told_and_what_it_fixed() {
        let mut s = DiagStore::default();
        let d = tumr_diagnostics::from_message("dart", "Expected ';'", Category::Build);
        let fp = d.fingerprint.clone();
        s.problem(d);
        s.flagged.insert(fp.clone());
        s.note_check(&[(fp.clone(), "Expected ';'".into())]);
        assert!(
            s.flagged.is_empty(),
            "a reported problem is no longer flagged"
        );
        assert_eq!(s.feed.len(), 1);
        assert_eq!(s.feed[0].kind, "told");
        // reported again while it is still there: no second line
        s.note_check(&[(fp.clone(), "Expected ';'".into())]);
        assert_eq!(s.feed.len(), 1);
        // gone at the next check: fixed
        s.reload_started(None);
        s.reload_finished();
        s.note_check(&[]);
        assert_eq!(s.feed.len(), 2);
        assert_eq!(
            (s.feed[1].kind, s.feed[1].message.as_str()),
            ("fixed", "Expected ';'")
        );
        assert!(s.feed[1].seconds.is_some());
        // a new run keeps the history
        s.reset();
        assert_eq!(s.feed.len(), 2);
    }

    #[test]
    fn code_context_reads_only_inside_the_project() {
        let base = std::env::temp_dir().join(format!("tumr-code-{}", std::process::id()));
        let proj = base.join("app");
        std::fs::create_dir_all(proj.join("src")).unwrap();
        let body = (1..=10).fold(String::new(), |mut s, i| {
            use std::fmt::Write as _;
            let _ = writeln!(s, "line {i}");
            s
        });
        std::fs::write(proj.join("src").join("App.tsx"), &body).unwrap();
        std::fs::write(base.join("secret.txt"), "outside\n").unwrap();
        let c = code_context(&proj, "src/App.tsx", 5, 2).unwrap();
        assert_eq!(c["first"], 3);
        assert_eq!(c["line"], 5);
        assert_eq!(
            c["lines"],
            json!(["line 3", "line 4", "line 5", "line 6", "line 7"])
        );
        // near the top the window starts at line 1
        assert_eq!(
            code_context(&proj, "src/App.tsx", 1, 3).unwrap()["lines"][0],
            "line 1"
        );
        // an absolute path inside the project works too
        let abs = proj.join("src").join("App.tsx");
        assert!(code_context(&proj, &abs.display().to_string(), 2, 1).is_some());
        // never outside the project, never line 0, never a missing file
        assert_eq!(code_context(&proj, "../secret.txt", 1, 1), None);
        assert_eq!(
            code_context(&proj, &base.join("secret.txt").display().to_string(), 1, 1),
            None
        );
        assert_eq!(code_context(&proj, "src/App.tsx", 0, 1), None);
        assert_eq!(code_context(&proj, "MainActivity.kt", 3, 1), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// TB-65: the run's start to the millisecond.
    #[test]
    fn the_start_of_a_run_is_exact() {
        assert_eq!(
            parse_now_ms("1798041405.123456789\n"),
            Some(1_798_041_405_123)
        );
        assert_eq!(
            parse_now_ms("1798041405.007000000"),
            Some(1_798_041_405_007)
        );
        assert_eq!(parse_now_ms("1798041405.%N"), Some(1_798_041_405_000));
        assert_eq!(parse_now_ms("1798041405"), Some(1_798_041_405_000));
        assert_eq!(parse_now_ms("date: bad"), None);
    }
}
