//! TMW-09: watches the device's log while a project is open in TUMR Mate and has Mate show a card
//! when the project meets a limit. Each limit is told once per run. A person's choice comes back as
//! an event of Mate ([`crate::mate_host`]): "Run as its own app" starts the Full route.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tumr_mate::limits::{met, Met, Watched};
use tumr_mate::link::{Card, EventKind, Link};

use crate::api_server::ApiState;

/// A limit in the first screen can end the project: let that happen first, so that the card comes
/// where the person looks.
const SETTLES: Duration = Duration::from_millis(1500);

/// How long a project may take to open.
const OPENS: Duration = Duration::from_secs(40);

/// The project that is watched.
#[derive(Clone)]
pub(crate) struct Watch {
    pub state: Weak<ApiState>,
    pub link: Link,
    pub id: String,
    pub folder: String,
}

/// The watch of a project that `mate.send` opened: nobody else ends it.
static SENT: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

/// Watches from now on until `stop`. The project before is not open any more.
pub(crate) fn start(w: Watch, stop: Arc<AtomicBool>) {
    if let Some(b) = SENT.lock().unwrap_or_else(PoisonError::into_inner).take() {
        b.store(true, Ordering::SeqCst);
    }
    let _ = std::thread::Builder::new()
        .name("tumr-mate-limits".into())
        .spawn(move || w.run(&stop));
}

/// TB-13: the same for a project that `mate.send` opened, until the next one.
pub(crate) fn start_sent(w: Watch) {
    let stop = Arc::new(AtomicBool::new(false));
    start(w, stop.clone());
    *SENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(stop);
}

impl Watch {
    fn shell(&self, cmd: &str) -> String {
        tumr_device::adb::shell(self.link.adb_port, &self.link.serial, cmd).unwrap_or_default()
    }

    fn run(&self, stop: &AtomicBool) {
        let uid = self
            .shell(&format!("pm list packages -U {}", self.link.package))
            .lines()
            .find_map(|l| {
                let (p, uid) = l.trim().strip_prefix("package:")?.split_once(" uid:")?;
                (p == self.link.package).then(|| uid.trim().parse().ok())?
            });
        let mut mate = Watched {
            package: self.link.package.clone(),
            uid,
            asks: false,
        };
        let package = self.link.package.clone();
        let mut told = HashSet::new();
        let mut processes: HashMap<u32, bool> = HashMap::new();
        while !stop.load(Ordering::SeqCst) {
            // a line every few seconds is certain; a silent connection is a dead one
            let Ok(log) = tumr_device::adb::service(
                self.link.adb_port,
                &self.link.serial,
                "shell:logcat -v threadtime -T 1",
                Duration::from_secs(60),
            ) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            for line in BufReader::new(log).split(b'\n') {
                let Ok(line) = line else { break };
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                let line = String::from_utf8_lossy(&line);
                let found = met(&line, &mut mate, |pid| {
                    *processes.entry(pid).or_insert_with(|| {
                        let name = self.shell(&format!("cat /proc/{pid}/cmdline"));
                        name.trim_end_matches('\0').split(':').next() == Some(package.as_str())
                    })
                });
                if let Some(m) = found.filter(|m| told.insert(m.feature.clone())) {
                    let w = self.clone();
                    std::thread::spawn(move || w.tell(&m));
                }
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }

    fn tell(&self, m: &Met) {
        let text = m.text(&self.folder);
        tracing::info!(project = %self.id, limit = %m.feature, what = %m.what, "a limit in Mate");
        if let Some(state) = self.state.upgrade() {
            let warning = tumr_adapter::Event::Problem(tumr_adapter::Problem {
                severity: tumr_adapter::Severity::Warning,
                message: text.clone(),
                file: None,
                line: None,
                column: None,
                source: "mate".into(),
            });
            crate::run_api::events_sink(&state)(warning);
        }
        std::thread::sleep(SETTLES);
        let answer = self.answer(&m.feature);
        let begun = std::time::Instant::now();
        loop {
            match self.link.limit(&self.id, &m.feature, &text) {
                Ok(Card::Opening) if begun.elapsed() < OPENS => {
                    std::thread::sleep(Duration::from_secs(1));
                }
                Ok(Card::Shown) => break,
                Ok(Card::Ended) => {
                    crate::mate_host::back_from_home(&self.link);
                    break;
                }
                Ok(Card::None | Card::Opening) => return,
                Err(e) => {
                    tracing::warn!(error = %e, "the card of a limit");
                    return;
                }
            }
        }
        if answer.recv().is_ok_and(|own_app| own_app) {
            self.own_app();
        }
    }

    /// What the person chooses at the card (`true`: its own app), read from Mate from now on, as
    /// the run may be over by then. Nothing comes when another run begins first.
    fn answer(&self, limit: &str) -> std::sync::mpsc::Receiver<bool> {
        let (tx, rx) = std::sync::mpsc::channel();
        let (listens, ready) = std::sync::mpsc::channel();
        let (w, limit) = (self.clone(), limit.to_string());
        let runs = self.runs();
        std::thread::spawn(move || {
            let mut from = None;
            let mut chosen = None;
            while chosen.is_none() && w.runs() == runs {
                let read = w.link.events(
                    from.as_ref(),
                    |_| {
                        let _ = listens.send(());
                    },
                    |e| {
                        if e.kind == EventKind::Choice && e.project == w.id {
                            chosen = match e.text.split_once(' ') {
                                Some(("full", l)) if l == limit => Some(true),
                                Some(("stay", l)) if l == limit => Some(false),
                                _ => None,
                            };
                        }
                        chosen.is_none() && w.runs() == runs
                    },
                );
                if let Err((_, at)) = read {
                    from = at.or(from);
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            if let Some(c) = chosen {
                let _ = tx.send(c);
            }
        });
        let _ = ready.recv_timeout(Duration::from_secs(5));
        rx
    }

    fn runs(&self) -> Option<u64> {
        let s = self.state.upgrade()?;
        Some(s.runs.load(Ordering::SeqCst))
    }

    /// "Run as its own app": the same project, on the same device.
    fn own_app(&self) {
        let Some(state) = self.state.upgrade() else {
            return;
        };
        if !std::path::Path::new(&self.folder).is_dir() {
            tracing::warn!("a project without a folder on this PC has no app of its own");
            return;
        }
        // the card has said what happens to its data
        let mut p = crate::mate_full::project(&state, &self.folder);
        p.told = true;
        crate::mate_full::save(&state, &p);
        let session = crate::session_api::current(&state)
            .filter(|s| s.device_serial() == Some(self.link.serial.as_str()));
        let profile = session.as_ref().map(|s| s.profile.clone());
        let device = session.and_then(|s| s.device_id);
        tracing::info!(project = %self.id, "its own app was chosen at a limit");
        let ran = crate::run_api::run_inner(
            &state,
            &self.folder,
            profile.as_deref().filter(|_| device.is_none()),
            device.as_deref(),
            false,
            true,
            None,
            // only a person at the PC says yes to a change of the project
            (crate::run_api::Route::Full, crate::run_api::Yes::Nothing),
        );
        // MATE-126: a question for the person at the PC is no start either: the card must not wait
        let not = match &ran {
            Err(e) => Some(e.message.clone()),
            Ok(v) if v["status"] == "needs_choice" => {
                let why = v["error"].as_str().unwrap_or_default().to_string();
                // the card says that the PC shows the reason
                let answer = format!(
                    "{why}. To answer: `tumr mate start --full \"{}\"`",
                    self.folder
                );
                crate::run_api::record_message(&state, &answer);
                Some(why)
            }
            Ok(_) => None,
        };
        if let Some(why) = not {
            tracing::warn!(error = %why, "the own app after a limit");
            crate::mate_full::tell_mates(
                &state,
                &self.link.serial,
                Some(&crate::mate_full::News::Failed(self.folder.clone())),
            );
        }
    }
}
