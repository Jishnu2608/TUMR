//! MATE-140: a tap in TUMR Mate's list on a project whose dev server is off. TUMR ends that server
//! when the project is closed, so Mate asks for the project with an event, and TUMR starts it as
//! after `tumr mate start`: only a folder the person has trusted, on the device that asked.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tumr_mate::link::{EventKind, Link};

use crate::api_server::ApiState;
use crate::run_api::{Route, Yes};

/// How soon a device that was plugged in, or a Mate that was started, is listened to.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// Listens to the Mate of every device that TUMR's adb has, whether a project runs or not.
pub(crate) fn start(state: &Arc<ApiState>) {
    let weak: Weak<ApiState> = Arc::downgrade(state);
    let _ = std::thread::Builder::new()
        .name("mate-taps".into())
        .spawn(move || {
            let heard: Arc<Mutex<HashSet<String>>> = Arc::default();
            loop {
                std::thread::sleep(LOOK_EVERY);
                let Some(state) = weak.upgrade() else { return };
                for serial in ready(&state) {
                    let mut now = heard.lock().unwrap_or_else(PoisonError::into_inner);
                    if !now.insert(serial.clone()) {
                        continue;
                    }
                    drop(now);
                    let link = Link {
                        adb_port: state.adb_port,
                        serial: serial.clone(),
                        package: crate::mate_api::MATE.into(),
                    };
                    let (weak, heard) = (weak.clone(), heard.clone());
                    std::thread::spawn(move || {
                        listen(&weak, &link);
                        heard
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .remove(&serial);
                    });
                }
            }
        });
}

/// The devices that TUMR's adb server has now. It is not started for this.
fn ready(state: &ApiState) -> Vec<String> {
    let adb = state.adb.lock().unwrap_or_else(PoisonError::into_inner);
    adb.as_ref().map_or_else(Vec::new, |t| {
        let now = t.snapshot();
        let usable = now.devices.into_iter().filter(|d| d.state == "device");
        usable.filter(|_| now.connected).map(|d| d.serial).collect()
    })
}

/// Until Mate or the device is gone. Mate that does not run ends it at once.
fn listen(state: &Weak<ApiState>, link: &Link) {
    let _ = link.taps(|e| {
        if e.kind != EventKind::Start {
            return state.strong_count() > 0;
        }
        let (weak, link) = (state.clone(), link.clone());
        // the next tap must not wait for this start
        std::thread::spawn(move || {
            let Some(state) = weak.upgrade() else { return };
            if let Err(why) = open(&state, &link, &e.project) {
                tracing::warn!(project = %e.project, error = %why, "a tap in Mate did not start it");
                let _ = link.starting(&e.project, Some(&why));
            }
        });
        true
    });
}

fn open(state: &ApiState, link: &Link, id: &str) -> Result<(), String> {
    let known = {
        let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        db.mate_project(id).ok().flatten()
    };
    let folder = known
        .map(|p| p.folder)
        .filter(|f| std::path::Path::new(f).is_dir())
        .ok_or("this PC does not have its folder any more")?;
    if crate::project_api::require_trusted(state, &folder).is_err() {
        return Err("its folder is not trusted there yet; run it once from the PC".into());
    }
    link.starting(id, None).map_err(|e| e.to_string())?;
    tracing::info!(project = %id, "started by a tap in Mate");
    let (profile, device) = place(state, &link.serial);
    let ran = crate::run_api::run_inner(
        state,
        &folder,
        profile.as_deref(),
        device.as_deref(),
        false,
        true,
        None,
        // limits the person has accepted before are remembered; a new one is asked on the PC
        (Route::Preview, Yes::Nothing),
    )
    .map_err(|e| e.message)?;
    match ran["status"].as_str() {
        Some("running" | "cancelled") => Ok(()),
        Some("needs_choice") => {
            let why = ran["error"].as_str().unwrap_or_default();
            let answer = format!("{why}. To answer: `tumr mate start \"{folder}\"`");
            crate::run_api::record_message(state, &answer);
            Err(format!("{why}. Your PC shows what to do"))
        }
        other => Err(ran["error"]
            .as_str()
            .or(other)
            .unwrap_or("it did not start")
            .to_string()),
    }
}

/// Where a run has to go to reach this device: an emulator by its size, a phone by its id.
fn place(state: &ApiState, serial: &str) -> (Option<String>, Option<String>) {
    let session = crate::session_api::current(state).filter(|s| s.device_serial() == Some(serial));
    if let Some(s) = session {
        return match s.device_id {
            Some(id) => (None, Some(id)),
            None => (Some(s.profile), None),
        };
    }
    if serial.starts_with("emulator-") {
        return (None, None);
    }
    let ids = state
        .device_registry
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    (None, ids.as_ref().map(|r| r.id_of(serial)))
}
