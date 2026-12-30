//! ADP-006: file watching for `project.run`.
//!
//! The project folder is watched recursively (`ReadDirectoryChangesW` via `notify`). Changes in
//! generated folders are dropped ([`tumr_adapter::ignored`]); after 300 ms without new changes
//! (150 ms for one file that needs only a hot reload) the adapter decides what the saved files need ([`tumr_adapter::Adapter::change_kind`]): the
//! strongest of them is run as one reload. React Native JS changes need nothing (Metro's Fast
//! Refresh applies them), so the watcher stays out of its way.
//!
//! OPT-110: when very much is written at once (`npm install`, a build), Windows drops events, and
//! the library does not say so. After such a burst, after every reload and after an error of the
//! watcher, the project's own files are compared with what was handled ([`Handled`]).

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use notify::{EventKind, RecursiveMode, Watcher};
use tumr_adapter::{Event, ReloadKind};

use crate::api_server::ApiState;

/// Quiet time after the last change before reloading (editors save in bursts).
pub const DEBOUNCE: Duration = Duration::from_millis(300);
/// OPT-120: the same for a single file that needs a hot reload: a second one costs very little.
pub const DEBOUNCE_HOT: Duration = Duration::from_millis(150);
/// OPT-110: so many changes in generated folders count as a burst that may have cost events.
const BURST: usize = 200;
/// The look at the files comes this long after the burst, or this often while it goes on.
const BURST_OVER: Duration = Duration::from_millis(500);
const BURST_LOOK: Duration = Duration::from_secs(3);
/// AUD-P2-25: how long a React Native Fast Refresh may take to report its errors.
const FAST_REFRESH_SETTLE: Duration = Duration::from_millis(2500);

/// A running watcher; dropping it stops it.
pub struct Watch {
    _watcher: notify::RecommendedWatcher,
    stop: Arc<AtomicBool>,
}

impl std::fmt::Debug for Watch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Watch")
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
    }
}

/// `C:\p\lib\main.dart` → `lib/main.dart`.
#[must_use]
pub fn relative(root: &Path, p: &Path) -> Option<String> {
    let rel = p.strip_prefix(root).ok()?;
    let s = rel.to_string_lossy().replace('\\', "/");
    (!s.is_empty()).then_some(s)
}

/// The reload a batch of saved files needs (`None`: nothing to do).
#[must_use]
pub fn decide(adapter: &dyn tumr_adapter::Adapter, rels: &BTreeSet<String>) -> Option<ReloadKind> {
    rels.iter()
        .filter(|r| !tumr_adapter::ignored(r))
        .fold(None, |k, r| {
            tumr_adapter::stronger(k, adapter.change_kind(r))
        })
}

/// Saved JavaScript / TypeScript sources: a running React Native app re-renders with them.
#[must_use]
pub fn fast_refreshed(rels: &BTreeSet<String>) -> bool {
    rels.iter().any(|r| {
        let r = r.to_ascii_lowercase();
        [".js", ".jsx", ".ts", ".tsx", ".mjs", ".cjs"]
            .iter()
            .any(|e| r.ends_with(e))
    })
}

/// OPT-110: which saves were handled, by path and change time.
#[derive(Debug)]
struct Handled {
    root: PathBuf,
    since: SystemTime,
    files: HashMap<String, SystemTime>,
}

impl Handled {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            since: SystemTime::now(),
            files: HashMap::new(),
        }
    }

    fn time(&self, rel: &str) -> Option<SystemTime> {
        self.root.join(rel).metadata().ok()?.modified().ok()
    }

    /// These are handled now, as they are on the disk.
    fn note(&mut self, rels: &BTreeSet<String>) {
        for r in rels {
            if let Some(t) = self.time(r) {
                self.files.insert(r.clone(), t);
            }
        }
    }

    /// Whether this very save was handled already (its event came late).
    fn knows(&self, rel: &str) -> bool {
        self.files
            .get(rel)
            .is_some_and(|t| self.time(rel) == Some(*t))
    }

    /// The project's own files saved since the watcher started that nobody handled.
    fn missed(&self) -> Vec<String> {
        let (mut found, mut left) = (Vec::new(), 60_000);
        self.look(&self.root, &mut found, &mut left);
        found
    }

    fn look(&self, dir: &Path, found: &mut Vec<String>, left: &mut usize) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            if *left == 0 {
                return;
            }
            *left -= 1;
            let path = e.path();
            let Some(rel) = relative(&self.root, &path) else {
                continue;
            };
            let Ok(kind) = e.file_type() else { continue };
            if tumr_adapter::ignored(&rel) || rel == ".git" {
                continue;
            }
            if kind.is_dir() {
                self.look(&path, found, left);
            } else if let Some(t) = e.metadata().ok().and_then(|m| m.modified().ok()) {
                if t > self.since && self.files.get(&rel) != Some(&t) {
                    found.push(rel);
                }
            }
        }
    }
}

fn kind_name(k: ReloadKind) -> &'static str {
    match k {
        ReloadKind::Hot => "hot",
        ReloadKind::Restart => "restart",
        ReloadKind::Full => "full",
    }
}

/// Starts watching `root` for the adapter `adapter_id`.
/// React Native applied the saves itself (Fast Refresh): the new code reports its own errors
/// again (AUD-P0-2). Metro gives no "done" signal and its errors arrive within about a second,
/// so the "checking the fix" mark ends shortly after (AUD-P2-25).
fn fast_refresh_check(state: &Arc<ApiState>, files: &BTreeSet<String>) {
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .reload_started(Some(files));
    let later = Arc::downgrade(state);
    std::thread::spawn(move || {
        std::thread::sleep(FAST_REFRESH_SETTLE);
        if let Some(s) = later.upgrade() {
            s.diag
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .reload_finished();
        }
    });
}

pub fn start(state: &ApiState, root: &Path, adapter_id: &str) -> Result<Watch, String> {
    spawn(state, root, adapter_id, None)
}

/// PLUG-003: watches the folder of a run that did not build; the next save runs it again.
pub fn start_retry(state: &ApiState, retry: crate::run_api::RetryRun) -> Result<Watch, String> {
    let root = PathBuf::from(&retry.project);
    let adapter = retry.adapter.clone();
    spawn(state, &root, &adapter, Some(retry))
}

#[allow(clippy::too_many_lines)] // one loop: collect saves, debounce, reload or run again
fn spawn(
    state: &ApiState,
    root: &Path,
    adapter_id: &str,
    retry: Option<crate::run_api::RetryRun>,
) -> Result<Watch, String> {
    let weak: Weak<ApiState> = state
        .self_ref
        .get()
        .cloned()
        .ok_or("the Core state is not shared yet")?;
    // `None`: the watcher reported an error, so something may be missing
    let (tx, rx) = channel::<Option<PathBuf>>();
    let mut watcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(ev) => {
                if matches!(
                    ev.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) {
                    for p in ev.paths {
                        let _ = tx.send(Some(p));
                    }
                }
            }
            Err(e) => {
                tracing::warn!(error = %e, "file watcher");
                let _ = tx.send(None);
            }
        })
        .map_err(|e| format!("cannot watch files: {e}"))?;
    watcher
        .watch(root, RecursiveMode::Recursive)
        .map_err(|e| format!("cannot watch {}: {e}", root.display()))?;
    let mut handled = Handled::new(root);
    let stop = Arc::new(AtomicBool::new(false));
    let (stop2, root2, id) = (stop.clone(), root.to_path_buf(), adapter_id.to_string());
    std::thread::Builder::new()
        .name("tumr-watch".into())
        .spawn(move || {
            // TB-20: however this watcher ends (stopped, replaced by a new run, its files gone),
            // the "busy" it set is cleared; else agents waited for a build that had long ended
            let _idle = IdleOnExit(weak.clone());
            let adapters = crate::run_api::adapters();
            let Some(adapter) = adapters.iter().find(|a| a.id() == id) else {
                return;
            };
            let mut pending = BTreeSet::new();
            let mut last_change = Instant::now();
            // OPT-110: changes in generated folders since the last look at the project's files
            let (mut burst, mut last_burst, mut last_look) = (0, Instant::now(), Instant::now());
            let save = |pending: &mut BTreeSet<String>, rel: String| {
                pending.insert(rel);
                if let Some(s) = weak.upgrade() {
                    s.saves.fetch_add(1, Ordering::SeqCst);
                    s.watch_busy.store(true, Ordering::SeqCst);
                }
            };
            loop {
                if stop2.load(Ordering::SeqCst) {
                    return;
                }
                if burst >= BURST
                    && last_look.elapsed() >= BURST_OVER
                    && (last_burst.elapsed() >= BURST_OVER || last_look.elapsed() >= BURST_LOOK)
                {
                    burst = 0;
                    let missed = handled.missed();
                    last_look = Instant::now();
                    for r in missed {
                        if !pending.contains(&r) {
                            tracing::info!(file = %r, "a save without an event from Windows");
                            save(&mut pending, r);
                            last_change = Instant::now();
                        }
                    }
                }
                let quiet = if pending.len() == 1
                    && decide(adapter.as_ref(), &pending) == Some(ReloadKind::Hot)
                {
                    DEBOUNCE_HOT
                } else {
                    DEBOUNCE
                };
                // OPT-120: exactly until the quiet time is over
                let wait = if pending.is_empty() {
                    Duration::from_millis(100)
                } else {
                    quiet
                        .saturating_sub(last_change.elapsed())
                        .min(Duration::from_millis(100))
                };
                match rx.recv_timeout(wait) {
                    Ok(Some(p)) => {
                        if let Some(r) = relative(&root2, &p) {
                            if tumr_adapter::ignored(&r) {
                                burst += 1;
                                last_burst = Instant::now();
                            } else if p.is_dir() {
                                // TB-132: a folder is no save (Flutter's tool touches some under
                                // `android/`); what is saved in it has an event of its own
                            } else if !handled.knows(&r) {
                                save(&mut pending, r);
                                last_change = Instant::now();
                            }
                        }
                        continue;
                    }
                    Ok(None) => {
                        (burst, last_burst) = (BURST, Instant::now());
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                if pending.is_empty() || last_change.elapsed() < quiet {
                    continue;
                }
                let files = std::mem::take(&mut pending);
                handled.note(&files);
                let Some(state) = weak.upgrade() else { return };
                if let Some(r) = &retry {
                    let list: Vec<&str> = files.iter().map(String::as_str).take(5).collect();
                    tracing::info!(files = ?list, "file change: running the project again");
                    // replaces this watcher (a new one starts if the build fails again)
                    match crate::run_api::run_inner(
                        &state,
                        &r.project,
                        r.profile.as_deref(),
                        r.device.as_deref(),
                        false,
                        true,
                        None,
                        (r.route, crate::run_api::Yes::Limits),
                    ) {
                        Ok(v) => tracing::info!(status = %v["status"], "retried run"),
                        Err(e) => tracing::warn!(error = %e.message, "retried run"),
                    }
                    state.watch_busy.store(false, Ordering::SeqCst);
                    return;
                }
                let Some(kind) = decide(adapter.as_ref(), &files) else {
                    // the framework applies these itself (React Native Fast Refresh): the new
                    // code reports its own errors again, the old ones are gone (AUD-P0-2)
                    if fast_refreshed(&files) {
                        fast_refresh_check(&state, &files);
                        crate::run_api::check_saved(&state, &files);
                    }
                    state.watch_busy.store(false, Ordering::SeqCst);
                    continue;
                };
                let list: Vec<&str> = files.iter().map(String::as_str).take(5).collect();
                state
                    .run_events
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(&Event::Log {
                        line: format!("saved {} → {} reload", list.join(", "), kind_name(kind)),
                    });
                tracing::info!(files = ?list, kind = kind_name(kind), "file change");
                match crate::run_api::reload_kind(&state, kind, Some(&files)) {
                    Ok(v) => tracing::info!(status = %v["status"], ms = %v["ms"], "watch reload"),
                    Err(e) => tracing::warn!(error = %e.message, "watch reload"),
                }
                // OPT-110: a build writes much: look whether a save got lost meanwhile
                (burst, last_burst) = (BURST, Instant::now());
                // files saved during the reload are already pending again
                state
                    .watch_busy
                    .store(!pending.is_empty(), Ordering::SeqCst);
                // changes made while reloading are handled in the next round
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Watch {
        _watcher: watcher,
        stop,
    })
}

/// Clears the watcher's "busy" flag when its thread ends (TB-20).
struct IdleOnExit(Weak<ApiState>);

impl Drop for IdleOnExit {
    fn drop(&mut self) {
        if let Some(s) = self.0.upgrade() {
            s.watch_busy.store(false, Ordering::SeqCst);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TB-20: a save marks the watcher busy; when the watcher is stopped before it handled the
    /// save (a new run replaces it), "busy" must not stay set.
    #[test]
    fn a_stopped_watcher_leaves_nothing_busy() {
        let tmp = crate::test_support::TempRoot::new("watch-busy");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = Arc::new(ApiState::new(tmp.path().to_path_buf(), auth, db));
        let _ = state.self_ref.set(Arc::downgrade(&state));
        let project = tmp.path().join("project");
        std::fs::create_dir_all(project.join("app/src")).unwrap();
        let w = start(&state, &project, "gradle-android").unwrap();
        std::fs::write(project.join("app/src/Main.kt"), "fun main() {}").unwrap();
        let t = Instant::now();
        while !state.watch_busy.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(state.watch_busy.load(Ordering::SeqCst), "the save was seen");
        assert!(state.saves.load(Ordering::SeqCst) > 0, "and counted");
        drop(w); // stopped before the debounce ran out
        let t = Instant::now();
        while state.watch_busy.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(
            !state.watch_busy.load(Ordering::SeqCst),
            "busy cleared after the stop"
        );
    }

    /// OPT-110: a save that Windows told nobody about is found, once.
    #[test]
    fn a_save_without_an_event_is_found_once() {
        let tmp = crate::test_support::TempRoot::new("watch-missed");
        let root = tmp.path().join("app");
        std::fs::create_dir_all(root.join("lib")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("lib/old.dart"), "1").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        let mut h = Handled::new(&root);
        assert!(h.missed().is_empty(), "nothing was saved since");
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(root.join("lib/main.dart"), "1").unwrap();
        std::fs::write(root.join("node_modules/x/i.js"), "1").unwrap();
        assert_eq!(h.missed(), ["lib/main.dart"]);
        let set: BTreeSet<String> = h.missed().into_iter().collect();
        h.note(&set);
        assert!(h.missed().is_empty() && h.knows("lib/main.dart"), "handled");
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(root.join("lib/main.dart"), "2").unwrap();
        assert!(!h.knows("lib/main.dart"), "saved again");
        assert_eq!(h.missed(), ["lib/main.dart"]);
    }

    /// OPT-110: thousands of files written into `node_modules`, a source file saved in the middle:
    /// each save is seen, whatever Windows drops. `TUMR_WATCH_ROUNDS` for a long run.
    #[test]
    fn a_save_in_the_middle_of_a_flood_is_seen() {
        let rounds: usize = std::env::var("TUMR_WATCH_ROUNDS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(1);
        let per_round = if rounds > 1 { 20_000 } else { 3_000 };
        let tmp = crate::test_support::TempRoot::new("watch-flood");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = Arc::new(ApiState::new(tmp.path().to_path_buf(), auth, db));
        let _ = state.self_ref.set(Arc::downgrade(&state));
        let project = tmp.path().join("project");
        std::fs::create_dir_all(project.join("app/src")).unwrap();
        std::fs::create_dir_all(project.join("node_modules")).unwrap();
        let _w = start(&state, &project, "gradle-android").unwrap();
        for round in 0..rounds {
            let before = state.saves.load(Ordering::SeqCst);
            let dir = project.join(format!("node_modules/r{round}"));
            std::fs::create_dir_all(&dir).unwrap();
            std::thread::scope(|s| {
                for part in 0..4 {
                    let dir = &dir;
                    s.spawn(move || {
                        for i in 0..per_round / 4 {
                            let _ = std::fs::write(dir.join(format!("{part}-{i}.js")), "x");
                        }
                    });
                }
                std::thread::sleep(Duration::from_millis(100));
                std::fs::write(project.join("app/src/Main.kt"), format!("// {round}")).unwrap();
            });
            let t = Instant::now();
            while state.saves.load(Ordering::SeqCst) == before
                && t.elapsed() < Duration::from_secs(20)
            {
                std::thread::sleep(Duration::from_millis(20));
            }
            assert!(
                state.saves.load(Ordering::SeqCst) > before,
                "the save of round {round} was lost"
            );
            // the next round begins with nothing pending
            while state.watch_busy.load(Ordering::SeqCst) && t.elapsed() < Duration::from_secs(25) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn decides_the_strongest_reload_and_skips_generated_files() {
        let flutter = tumr_adapter_flutter::Flutter;
        let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        assert_eq!(
            decide(&flutter, &set(&["lib/main.dart"])),
            Some(ReloadKind::Hot)
        );
        assert_eq!(
            decide(&flutter, &set(&["lib/main.dart", "pubspec.yaml"])),
            Some(ReloadKind::Full)
        );
        assert_eq!(
            decide(&flutter, &set(&["build/app/x.dex", ".dart_tool/a"])),
            None
        );
        let rn = tumr_adapter_react_native::ReactNative;
        assert_eq!(
            decide(&rn, &set(&["App.js"])),
            None,
            "Metro does Fast Refresh"
        );
        assert_eq!(
            relative(Path::new(r"C:\p"), Path::new(r"C:\p\lib\main.dart")).as_deref(),
            Some("lib/main.dart")
        );
        assert_eq!(relative(Path::new(r"C:\p"), Path::new(r"D:\x")), None);
    }

    #[test]
    fn only_saved_code_counts_as_fast_refreshed() {
        let set = |v: &[&str]| v.iter().map(|s| (*s).to_string()).collect::<BTreeSet<_>>();
        assert!(fast_refreshed(&set(&["App.tsx"])));
        assert!(fast_refreshed(&set(&["README.md", "src/calc.ts"])));
        assert!(!fast_refreshed(&set(&["README.md"])));
    }
}
