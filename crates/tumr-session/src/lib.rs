//! Runtime session state machine (Phase 2 step 2.6, architecture §4.7).
//!
//! A session binds a device profile (and later a project + framework adapter) to one running
//! emulator. Every state change goes through [`next`] (invalid ones are refused) and is written
//! to the recovery journal (`tumr-storage::sessions`) before it takes effect for clients.
//!
//! ```text
//! Idle ─start→ Preparing ─env_ready→ Booting ─device_online→ Building ─artifact_ready→ Launching ─app_foreground→ Running
//!              │ env_missing                  │ device_failed   │ build_failed          │ launch_failed            │ file_changed(hot) ⇄ Reloading
//!              ▼                              ▼                 ▼                       ▼                          │ process_died → Crashed ─restart→ Launching
//!          EnvBlocked                    DeviceError       BuildFailed            LaunchFailed                     │ device_failed → DeviceError ─recover→ Booting
//! Building ─nothing_to_launch→ Running (device-only session); any active state ─stop→ Stopped
//! ```
//!
//! Recovery: emulators live in the Core's Job Objects, so they end with the Core. On start the
//! Core moves every session that was still active to `DeviceError` ([`Event::CoreRestarted`]);
//! the next `session.start` for the same profile recovers it (`recover` → Booting).
//!
//! USB-106 (USB-D9): a session's [`Target`] is an AVD or a phone. A phone session stores only
//! TUMR's opaque device ID (`d-…`); the phone's adb serial lives in memory
//! ([`Session::adb_serial`]) and is never journaled or serialised. "Booting" on a phone means
//! attaching to it. After a Core restart a phone session waits in `DeviceError` until the same
//! phone is connected and `session.start` names it again.

use serde::{Deserialize, Serialize};
use tumr_storage::sessions::SessionRow;
use tumr_storage::{Db, StorageError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Idle,
    Preparing,
    EnvBlocked,
    Booting,
    Building,
    BuildFailed,
    Launching,
    LaunchFailed,
    Running,
    Reloading,
    Crashed,
    DeviceError,
    Stopped,
    /// USB-202-Q1: the user stopped the app (`app.stop`); the device stays up. Not a crash.
    AppStopped,
}

impl State {
    pub const ALL: [Self; 14] = [
        Self::Idle,
        Self::Preparing,
        Self::EnvBlocked,
        Self::Booting,
        Self::Building,
        Self::BuildFailed,
        Self::Launching,
        Self::LaunchFailed,
        Self::Running,
        Self::Reloading,
        Self::Crashed,
        Self::DeviceError,
        Self::Stopped,
        Self::AppStopped,
    ];

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Preparing => "preparing",
            Self::EnvBlocked => "env_blocked",
            Self::Booting => "booting",
            Self::Building => "building",
            Self::BuildFailed => "build_failed",
            Self::Launching => "launching",
            Self::LaunchFailed => "launch_failed",
            Self::Running => "running",
            Self::Reloading => "reloading",
            Self::Crashed => "crashed",
            Self::DeviceError => "device_error",
            Self::Stopped => "stopped",
            Self::AppStopped => "app_stopped",
        }
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|x| x.as_str() == s)
    }

    /// Not idle and not stopped.
    #[must_use]
    pub fn is_active(self) -> bool {
        !matches!(self, Self::Idle | Self::Stopped)
    }

    /// A device is (or should be) up: input, screenshots and app commands make sense.
    #[must_use]
    pub fn has_device(self) -> bool {
        matches!(
            self,
            Self::Building
                | Self::BuildFailed
                | Self::Launching
                | Self::LaunchFailed
                | Self::Running
                | Self::Reloading
                | Self::Crashed
                | Self::AppStopped
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    Start,
    EnvMissing,
    EnvReady,
    DeviceOnline,
    DeviceFailed,
    BuildFailed,
    /// A changed file needs a rebuild (also leaves `BuildFailed`).
    Rebuild,
    ArtifactReady,
    /// Device-only session: nothing to build or launch.
    NothingToLaunch,
    AppForeground,
    LaunchFailed,
    /// A changed file the framework can hot-reload.
    HotChange,
    Reloaded,
    ProcessDied,
    /// USB-202-Q1: the user stopped the app on purpose.
    AppStop,
    Restart,
    Recover,
    CoreRestarted,
    /// The session moves to another device profile (PRV-007): same session, new emulator.
    SwitchDevice,
    Stop,
}

impl Event {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::EnvMissing => "env_missing",
            Self::EnvReady => "env_ready",
            Self::DeviceOnline => "device_online",
            Self::DeviceFailed => "device_failed",
            Self::BuildFailed => "build_failed",
            Self::Rebuild => "rebuild",
            Self::ArtifactReady => "artifact_ready",
            Self::NothingToLaunch => "nothing_to_launch",
            Self::AppForeground => "app_foreground",
            Self::LaunchFailed => "launch_failed",
            Self::HotChange => "hot_change",
            Self::Reloaded => "reloaded",
            Self::ProcessDied => "process_died",
            Self::AppStop => "app_stop",
            Self::Restart => "restart",
            Self::Recover => "recover",
            Self::CoreRestarted => "core_restarted",
            Self::SwitchDevice => "switch_device",
            Self::Stop => "stop",
        }
    }
}

/// The transition table. `None` = the event is not valid in this state.
#[must_use]
#[allow(clippy::match_same_arms)] // one row per transition reads like the diagram
pub fn next(s: State, e: Event) -> Option<State> {
    use Event as E;
    use State as S;
    Some(match (s, e) {
        (S::Idle | S::Stopped, E::Start) => S::Preparing,
        (S::Preparing, E::EnvMissing) => S::EnvBlocked,
        (S::EnvBlocked, E::EnvReady) => S::Preparing,
        (S::Preparing, E::EnvReady) => S::Booting,
        (S::Booting, E::DeviceOnline) => S::Building,
        // a hot reload that does not compile: the app keeps running the previous code
        (S::Building | S::Reloading, E::BuildFailed) => S::BuildFailed,
        // AUD-P1-4: a new run or a full rebuild starts from whatever the app did last (crashed,
        // failed to launch, mid-reload); before, it was refused there and the session kept the
        // previous app and state
        (
            S::BuildFailed
            | S::Running
            | S::Crashed
            | S::LaunchFailed
            | S::Reloading
            | S::Launching
            | S::Building
            | S::AppStopped,
            E::Rebuild,
        ) => S::Building,
        // the next save after a failed hot reload reloads again; success means it compiles
        (S::BuildFailed, E::HotChange) => S::Reloading,
        (S::BuildFailed, E::Reloaded) => S::Running,
        (S::Building, E::ArtifactReady) => S::Launching,
        (S::Building, E::NothingToLaunch) => S::Running,
        (S::Launching, E::AppForeground) => S::Running,
        // TB-62: closed or crashed, and somebody has opened it again on the device
        (S::Crashed | S::AppStopped, E::AppForeground) => S::Running,
        (S::Launching, E::LaunchFailed) => S::LaunchFailed,
        (S::LaunchFailed | S::Crashed | S::Running | S::AppStopped, E::Restart) => S::Launching,
        (S::Running | S::Reloading | S::Crashed | S::LaunchFailed, E::AppStop) => S::AppStopped,
        (S::Running, E::HotChange) => S::Reloading,
        (S::Reloading, E::Reloaded) => S::Running,
        (S::Running | S::Reloading, E::ProcessDied) => S::Crashed,
        (S::DeviceError, E::Recover) => S::Booting,
        (s, E::DeviceFailed) if s.has_device() || s == S::Booting => S::DeviceError,
        (s, E::CoreRestarted) if s.is_active() => S::DeviceError,
        (s, E::SwitchDevice) if s.has_device() || s == S::DeviceError => S::Booting,
        (s, E::Stop) if s.is_active() => S::Stopped,
        _ => return None,
    })
}

fn now_unix() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

/// A new, unique session id (`s-<unix ms hex>-<counter>`).
#[must_use]
pub fn new_id() -> String {
    use std::sync::atomic::{AtomicU32, Ordering};
    static N: AtomicU32 = AtomicU32::new(0);
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    format!("s-{ms:x}-{}", N.fetch_add(1, Ordering::Relaxed))
}

#[derive(Debug)]
pub enum SessionError {
    Invalid { state: State, event: Event },
    Storage(StorageError),
}

impl std::fmt::Display for SessionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid { state, event } => write!(
                f,
                "'{}' is not possible while the session is {}",
                event.as_str(),
                state.as_str()
            ),
            Self::Storage(e) => write!(f, "session journal: {e}"),
        }
    }
}

impl std::error::Error for SessionError {}

impl From<StorageError> for SessionError {
    fn from(e: StorageError) -> Self {
        Self::Storage(e)
    }
}

/// What a session runs on (USB-D9).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    /// An emulator of a size class.
    Avd { profile: String, avd: String },
    /// A phone, by TUMR's opaque device ID.
    Phone { device_id: String },
}

/// A session and its journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub profile: String,
    pub avd: String,
    pub project: Option<String>,
    pub app: Option<String>,
    pub state: State,
    pub serial: Option<String>,
    pub detail: Option<String>,
    pub created_unix: i64,
    pub updated_unix: i64,
    /// USB-106: the phone's opaque ID for a phone session (`serial` then holds the same ID).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    /// USB-106: the phone's adb serial while it is attached; Core-internal, never stored or
    /// serialised (USB-D10).
    #[serde(skip)]
    pub adb_serial: Option<String>,
}

impl Session {
    /// The session's typed target.
    #[must_use]
    pub fn target(&self) -> Target {
        match &self.device_id {
            Some(d) => Target::Phone {
                device_id: d.clone(),
            },
            None => Target::Avd {
                profile: self.profile.clone(),
                avd: self.avd.clone(),
            },
        }
    }

    #[must_use]
    pub fn is_phone(&self) -> bool {
        self.device_id.is_some()
    }

    /// The adb serial to talk to the device (the phone's while attached, else the emulator's).
    #[must_use]
    pub fn device_serial(&self) -> Option<&str> {
        if self.is_phone() {
            self.adb_serial.as_deref()
        } else {
            self.serial.as_deref()
        }
    }

    /// USB-106: creates an `Idle` session on a phone and stores it.
    pub fn create_phone(
        db: &Db,
        device_id: &str,
        project: Option<&str>,
    ) -> Result<Self, SessionError> {
        let mut s = Self::create(db, "phone", "", project)?;
        db.set_session_phone(&s.id, device_id)?;
        s.device_id = Some(device_id.to_string());
        s.serial = Some(device_id.to_string());
        Ok(s)
    }

    /// USB-106: moves the session to a phone (with [`Event::SwitchDevice`]).
    pub fn set_phone(&mut self, db: &Db, device_id: &str) -> Result<(), SessionError> {
        db.set_session_phone(&self.id, device_id)?;
        self.profile = "phone".into();
        self.avd = String::new();
        self.app = None;
        self.device_id = Some(device_id.to_string());
        self.serial = Some(device_id.to_string());
        self.adb_serial = None;
        Ok(())
    }

    /// Creates an `Idle` session and stores it.
    pub fn create(
        db: &Db,
        profile: &str,
        avd: &str,
        project: Option<&str>,
    ) -> Result<Self, SessionError> {
        let at = now_unix();
        let s = Self {
            id: new_id(),
            profile: profile.into(),
            avd: avd.into(),
            project: project.map(Into::into),
            app: None,
            state: State::Idle,
            serial: None,
            detail: None,
            created_unix: at,
            updated_unix: at,
            device_id: None,
            adb_serial: None,
        };
        db.insert_session(&s.to_row())?;
        Ok(s)
    }

    #[must_use]
    pub fn to_row(&self) -> SessionRow {
        SessionRow {
            id: self.id.clone(),
            profile: self.profile.clone(),
            avd: self.avd.clone(),
            project: self.project.clone(),
            app: self.app.clone(),
            state: self.state.as_str().into(),
            serial: self.serial.clone(),
            detail: self.detail.clone(),
            created_unix: self.created_unix,
            updated_unix: self.updated_unix,
            device_id: self.device_id.clone(),
        }
    }

    /// From a journal row (unknown states read as `DeviceError`).
    #[must_use]
    pub fn from_row(r: SessionRow) -> Self {
        Self {
            state: State::parse(&r.state).unwrap_or(State::DeviceError),
            id: r.id,
            profile: r.profile,
            avd: r.avd,
            project: r.project,
            app: r.app,
            serial: r.serial,
            detail: r.detail,
            created_unix: r.created_unix,
            updated_unix: r.updated_unix,
            device_id: r.device_id,
            adb_serial: None,
        }
    }

    /// Moves the session to another device profile (with [`Event::SwitchDevice`]).
    pub fn set_device(&mut self, db: &Db, profile: &str, avd: &str) -> Result<(), SessionError> {
        db.set_session_device(&self.id, profile, avd)?;
        self.profile = profile.to_string();
        self.avd = avd.to_string();
        self.device_id = None;
        self.adb_serial = None;
        Ok(())
    }

    /// Binds the project this session runs.
    pub fn set_project(&mut self, db: &Db, project: &str) -> Result<(), SessionError> {
        db.set_session_project(&self.id, project)?;
        self.project = Some(project.to_string());
        Ok(())
    }

    /// Applies an event: validated, journaled, then applied.
    pub fn apply(
        &mut self,
        db: &mut Db,
        event: Event,
        detail: Option<&str>,
    ) -> Result<State, SessionError> {
        let to = next(self.state, event).ok_or(SessionError::Invalid {
            state: self.state,
            event,
        })?;
        let at = now_unix();
        db.record_transition(
            &self.id,
            self.state.as_str(),
            event.as_str(),
            to.as_str(),
            detail,
            self.serial.as_deref(),
            self.app.as_deref(),
            at,
        )?;
        self.state = to;
        self.detail = detail.map(Into::into);
        self.updated_unix = at;
        Ok(to)
    }
}

/// Core start: every session still active lost its device with the previous Core.
/// Returns the sessions that were settled.
pub fn recover_after_restart(db: &mut Db) -> Result<Vec<Session>, SessionError> {
    let mut out = Vec::new();
    for row in db.active_sessions()? {
        let mut s = Session::from_row(row);
        if s.state != State::DeviceError {
            let was = s.state.as_str();
            let detail = if s.is_phone() {
                format!(
                    "the Runtime Core stopped while the session was {was}; the phone is reattached when it is connected and the session is started again"
                )
            } else {
                format!(
                    "the Runtime Core stopped while the session was {was}; its emulator ended with it"
                )
            };
            s.apply(db, Event::CoreRestarted, Some(&detail))?;
        }
        out.push(s);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Event as E;
    use State as S;

    fn db(tag: &str) -> (Db, std::path::PathBuf) {
        let d = std::env::temp_dir().join(format!("tumr-session-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        (Db::open_in(&d).unwrap(), d)
    }

    #[test]
    fn happy_paths() {
        let mut s = S::Idle;
        for (e, want) in [
            (E::Start, S::Preparing),
            (E::EnvReady, S::Booting),
            (E::DeviceOnline, S::Building),
            (E::ArtifactReady, S::Launching),
            (E::AppForeground, S::Running),
            (E::HotChange, S::Reloading),
            (E::Reloaded, S::Running),
            (E::ProcessDied, S::Crashed),
            (E::Restart, S::Launching),
            (E::AppForeground, S::Running),
            (E::Stop, S::Stopped),
            (E::Start, S::Preparing),
        ] {
            s = next(s, e).unwrap_or_else(|| panic!("{s:?} + {e:?}"));
            assert_eq!(s, want);
        }
        // device-only session
        assert_eq!(next(S::Building, E::NothingToLaunch), Some(S::Running));
    }

    #[test]
    fn errors_and_recovery() {
        assert_eq!(next(S::Preparing, E::EnvMissing), Some(S::EnvBlocked));
        assert_eq!(next(S::EnvBlocked, E::EnvReady), Some(S::Preparing));
        assert_eq!(next(S::Booting, E::DeviceFailed), Some(S::DeviceError));
        assert_eq!(next(S::Running, E::DeviceFailed), Some(S::DeviceError));
        assert_eq!(next(S::DeviceError, E::Recover), Some(S::Booting));
        assert_eq!(next(S::Building, E::BuildFailed), Some(S::BuildFailed));
        assert_eq!(next(S::BuildFailed, E::Rebuild), Some(S::Building));
        assert_eq!(next(S::Launching, E::LaunchFailed), Some(S::LaunchFailed));
        assert_eq!(next(S::Running, E::SwitchDevice), Some(S::Booting));
        assert_eq!(next(S::Crashed, E::SwitchDevice), Some(S::Booting));
        assert_eq!(next(S::Idle, E::SwitchDevice), None);
    }

    #[test]
    fn a_new_run_starts_from_whatever_the_app_did_last() {
        // AUD-P1-4: a crashed or failed app no longer pins the session to the old run
        for st in [
            S::Crashed,
            S::LaunchFailed,
            S::Reloading,
            S::Launching,
            S::Building,
            S::Running,
            S::BuildFailed,
        ] {
            assert_eq!(next(st, E::Rebuild), Some(S::Building), "{st:?}");
        }
        assert_eq!(next(S::Idle, E::Rebuild), None);
        // a hot reload that does not compile is a failed build; the next good reload runs
        assert_eq!(next(S::Reloading, E::BuildFailed), Some(S::BuildFailed));
        assert_eq!(next(S::BuildFailed, E::HotChange), Some(S::Reloading));
        assert_eq!(next(S::BuildFailed, E::Reloaded), Some(S::Running));
        assert_eq!(next(S::Reloading, E::Reloaded), Some(S::Running));
    }

    #[test]
    fn invalid_transitions_are_refused() {
        assert_eq!(next(S::Idle, E::Stop), None, "nothing to stop");
        assert_eq!(next(S::Stopped, E::Stop), None);
        assert_eq!(next(S::Idle, E::DeviceOnline), None);
        assert_eq!(next(S::Preparing, E::DeviceFailed), None, "no device yet");
        assert_eq!(next(S::Running, E::Start), None);
        // every active state can be stopped
        for st in State::ALL.into_iter().filter(|s| s.is_active()) {
            assert_eq!(next(st, E::Stop), Some(S::Stopped), "{st:?}");
        }
        for st in State::ALL {
            assert_eq!(State::parse(st.as_str()), Some(st));
        }
    }

    #[test]
    fn journaled_session_and_restart_recovery() {
        let (mut db, dir) = db("journal");
        let mut a = Session::create(&db, "standard", "tumr_standard_api36", None).unwrap();
        a.apply(&mut db, E::Start, None).unwrap();
        a.apply(&mut db, E::EnvReady, None).unwrap();
        a.serial = Some("emulator-5554".into());
        a.apply(&mut db, E::DeviceOnline, Some("warm boot 7 s"))
            .unwrap();
        a.apply(&mut db, E::NothingToLaunch, None).unwrap();
        let err = a.apply(&mut db, E::Start, None).unwrap_err();
        assert!(err
            .to_string()
            .contains("not possible while the session is running"));

        let mut b = Session::create(&db, "fold", "tumr_fold_api36", None).unwrap();
        b.apply(&mut db, E::Start, None).unwrap();
        b.apply(&mut db, E::Stop, None).unwrap();

        // the Core restarts: only the running session is settled
        let rec = recover_after_restart(&mut db).unwrap();
        assert_eq!(rec.len(), 1);
        assert_eq!(
            (rec[0].id.as_str(), rec[0].state),
            (a.id.as_str(), S::DeviceError)
        );
        assert!(rec[0]
            .detail
            .as_deref()
            .unwrap()
            .contains("while the session was running"));
        let stored = Session::from_row(db.session(&a.id).unwrap().unwrap());
        assert_eq!(stored.state, S::DeviceError);
        assert_eq!(stored.serial.as_deref(), Some("emulator-5554"));
        let ev = db.session_events(&a.id, 10).unwrap();
        assert_eq!(
            ev.iter().map(|e| e.event.as_str()).collect::<Vec<_>>(),
            [
                "start",
                "env_ready",
                "device_online",
                "nothing_to_launch",
                "core_restarted"
            ]
        );
        // a second restart changes nothing more
        assert_eq!(
            recover_after_restart(&mut db).unwrap()[0].state,
            S::DeviceError
        );
        assert_eq!(db.session_events(&a.id, 10).unwrap().len(), 5);
        drop(db);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }

    /// USB-106: a phone session journals only the device ID, survives a Core restart as
    /// "waiting for the phone", and an old AVD row still reads as an AVD target.
    #[test]
    fn phone_sessions() {
        let (mut db, dir) = db("phone");
        let mut s = Session::create_phone(&db, "d-0123456789ab", None).unwrap();
        assert_eq!(
            s.target(),
            Target::Phone {
                device_id: "d-0123456789ab".into()
            }
        );
        s.adb_serial = Some("SECRETSERIAL".into());
        assert_eq!(s.device_serial(), Some("SECRETSERIAL"));
        for e in [E::Start, E::EnvReady, E::DeviceOnline, E::NothingToLaunch] {
            s.apply(&mut db, e, None).unwrap();
        }
        let json = serde_json::to_string(&s).unwrap();
        assert!(!json.contains("SECRETSERIAL"), "{json}");
        let row = db.session(&s.id).unwrap().unwrap();
        assert_eq!(row.serial.as_deref(), Some("d-0123456789ab"));
        // Core restart: waits for the phone
        let back = recover_after_restart(&mut db).unwrap();
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].state, S::DeviceError);
        assert!(back[0].is_phone() && back[0].adb_serial.is_none());
        assert_eq!(
            back[0].device_serial(),
            None,
            "not attached until the phone is back"
        );
        assert!(back[0]
            .detail
            .as_deref()
            .unwrap_or("")
            .contains("reattached"));
        // an AVD session reads as an AVD target
        let a = Session::create(&db, "standard", "tumr_standard_api36", None).unwrap();
        assert!(matches!(a.target(), Target::Avd { .. }));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// USB-202-Q1: stopping the app on purpose is not a crash; it can start or rebuild again.
    #[test]
    fn app_stop_is_not_a_crash() {
        assert_eq!(next(S::Running, E::AppStop), Some(S::AppStopped));
        assert_eq!(next(S::AppStopped, E::Restart), Some(S::Launching));
        assert_eq!(next(S::AppStopped, E::Rebuild), Some(S::Building));
        assert!(S::AppStopped.has_device() && S::AppStopped.is_active());
        assert_eq!(State::parse("app_stopped"), Some(S::AppStopped));
        assert_eq!(next(S::Idle, E::AppStop), None);
    }
}
