//! MATE-140: a tap in TUMR Mate's list on a project whose dev server is off. TUMR ends that server
//! when the project is closed, so Mate asks for the project with an event, and TUMR starts it as
//! after `tumr mate start`: only a folder the person has trusted, on the device that asked.

use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tumr_mate::link::{Event, EventKind, Link, LinkError};

use crate::api_server::ApiState;
use crate::run_api::{Route, Yes};

/// How soon a device that was plugged in, or a Mate that was started, is listened to.
const LOOK_EVERY: Duration = Duration::from_secs(2);

/// The same tap over the phone's other connection was 40 ms apart.
const OTHER_WAY: Duration = Duration::from_millis(250);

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

/// MATE-170: the projects as their owner sees them on Home.
fn looks(state: &ApiState) -> serde_json::Value {
    let mut room = 700_000; // Mate takes a line of a million
    let all = crate::home_api::load(&state.data_root);
    let one = all.into_iter().map(|r| {
        let folder = std::path::Path::new(&r.path);
        let icon = crate::icon::of(folder).map(|i| crate::icon::text(&i));
        let icon = icon.filter(|i| {
            room -= i64::try_from(i.len()).unwrap_or(i64::MAX);
            room > 0
        });
        let name = r.name.clone().or_else(|| {
            let n = folder.file_name()?;
            Some(n.to_string_lossy().into_owned())
        });
        serde_json::json!({ "id": tumr_mate::link::project_id(folder), "name": name.unwrap_or_default(),
            "icon": icon.unwrap_or_default() })
    });
    one.collect()
}

/// A project has another name: every Mate that is here hears it.
pub(crate) fn renamed(state: &ApiState) {
    let (known, serials, adb_port) = (looks(state), ready(state), state.adb_port);
    std::thread::spawn(move || {
        for serial in serials {
            let package = crate::mate_api::MATE.into();
            let _ = Link {
                adb_port,
                serial,
                package,
            }
            .looks(&known);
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
    let Some(known) = state.upgrade().map(|s| looks(&s)) else {
        return;
    };
    // an older Mate refuses it, which does not matter; without an answer there is nobody to listen to
    if let Err(LinkError::NoAnswer(_)) = link.looks(&known) {
        return;
    }
    let _ = link.taps(|e| {
        if e.kind != EventKind::Start {
            return state.strong_count() > 0;
        }
        let (weak, link) = (state.clone(), link.clone());
        // the next tap must not wait for this start
        std::thread::spawn(move || {
            let Some(state) = weak.upgrade() else { return };
            // the connection in use goes first, so that a tap does not change it
            let session = crate::session_api::current(&state);
            let used = session.and_then(|s| s.device_serial().map(str::to_string));
            if used.is_some_and(|s| s != link.serial) {
                std::thread::sleep(OTHER_WAY);
            }
            if !first_heard(&e) {
                return;
            }
            if let Err(why) = open(&state, &link, &e.project) {
                tracing::warn!(project = %e.project, error = %why, "a tap in Mate did not start it");
                let _ = link.starting(&e.project, Some(&why));
            }
        });
        true
    });
}

/// MATE-162: a phone on the cable that is also here over the network (USB tethering) is two devices
/// for adb, and both report the same tap. It counts once.
fn first_heard(e: &Event) -> bool {
    static LAST: Mutex<Vec<(u64, u64, String)>> = Mutex::new(Vec::new());
    let tap = (e.seq, e.at, e.project.clone());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if last.contains(&tap) {
        return false;
    }
    if last.len() >= 16 {
        last.remove(0);
    }
    last.push(tap);
    true
}

/// MATE-159: the start that a tap asked for, one per device.
#[derive(Default)]
struct Start {
    project: String,
    /// The same project was tapped again meanwhile.
    again: bool,
    /// Which tap on this device this is.
    turn: u64,
}

type Starts = Mutex<std::collections::HashMap<String, Start>>;

fn starts() -> std::sync::MutexGuard<'static, std::collections::HashMap<String, Start>> {
    static STARTS: std::sync::OnceLock<Starts> = std::sync::OnceLock::new();
    STARTS
        .get_or_init(Starts::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// What a tap means while an earlier one may still be on its way.
#[derive(Debug, PartialEq, Eq)]
enum Tap {
    /// Start it; the number says later whether another tap came after this one.
    Go(u64),
    /// It is starting already: that start goes on.
    Waits,
}

fn tapped(serial: &str, id: &str) -> Tap {
    let mut all = starts();
    let turn = match all.get_mut(serial) {
        Some(s) if s.project == id => {
            s.again = true;
            return Tap::Waits;
        }
        Some(s) => s.turn + 1,
        None => 1,
    };
    let project = id.to_string();
    let start = Start {
        project,
        again: false,
        turn,
    };
    all.insert(serial.to_string(), start);
    Tap::Go(turn)
}

/// After a start: whether it has to be done once more, because the project was tapped again and is
/// not open. The device is free for the next tap unless a later one has taken it.
fn once_more(serial: &str, turn: u64, open: bool) -> bool {
    let mut all = starts();
    let Some(s) = all.get_mut(serial).filter(|s| s.turn == turn) else {
        return false;
    };
    if std::mem::take(&mut s.again) && !open {
        return true;
    }
    all.remove(serial);
    false
}

fn latest(serial: &str, turn: u64) -> bool {
    starts().get(serial).is_some_and(|s| s.turn == turn)
}

fn open(state: &ApiState, link: &Link, id: &str) -> Result<(), String> {
    let turn = match tapped(&link.serial, id) {
        Tap::Go(turn) => turn,
        Tap::Waits => {
            tracing::info!(project = %id, "tapped again while it starts");
            return link.starting(id, None).map_err(|e| e.to_string());
        }
    };
    loop {
        let ran = closed_early(start_once(state, link, id, turn));
        let is_open = matches!(link.open_now(), Ok(Some(p)) if p == id);
        if !once_more(&link.serial, turn, is_open || ran.is_err()) {
            return ran;
        }
    }
}

/// Back while it was loading: nothing went wrong, and a tap after it starts it once more. A project
/// that crashed there has said so itself.
fn closed_early(ran: Result<(), String>) -> Result<(), String> {
    ran.or_else(|why| {
        if why.contains(tumr_adapter_react_native::CLOSED_EARLY) {
            Ok(())
        } else {
            Err(why)
        }
    })
}

/// One start after the other, and only the last tap counts: an older one must not open its project
/// over the newer one.
static TURN: Mutex<()> = Mutex::new(());

fn start_once(state: &ApiState, link: &Link, id: &str, turn: u64) -> Result<(), String> {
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
    let _turn = TURN.try_lock().or_else(|_| {
        crate::run_api::cancel_starting(state);
        TURN.lock()
    });
    if !latest(&link.serial, turn) {
        return Ok(());
    }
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
    (None, Some(crate::device_api::id_of(state, serial)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_tap_lets_the_start_go_on() {
        let Tap::Go(turn) = tapped("s1", "tern") else {
            panic!("the first tap starts it")
        };
        assert_eq!(tapped("s1", "tern"), Tap::Waits);
        assert_eq!(tapped("s1", "tern"), Tap::Waits);
        // open: that is what the taps wanted
        assert!(!once_more("s1", turn, true));
        assert!(matches!(tapped("s1", "tern"), Tap::Go(_)));
    }

    #[test]
    fn tapped_after_back_while_it_started() {
        let Tap::Go(turn) = tapped("s2", "tern") else {
            panic!("the first tap starts it")
        };
        assert_eq!(tapped("s2", "tern"), Tap::Waits);
        assert!(once_more("s2", turn, false), "closed, but wanted again");
        assert!(!once_more("s2", turn, false), "once, not for ever");
    }

    #[test]
    fn one_tap_heard_over_two_ways_counts_once() {
        let tap = |seq, at| Event {
            seq,
            at,
            kind: EventKind::Start,
            project: "heard-twice".into(),
            text: String::new(),
        };
        assert!(first_heard(&tap(7, 1000)));
        assert!(!first_heard(&tap(7, 1000)));
        assert!(first_heard(&tap(8, 2000)), "the next tap is a new one");
    }

    #[test]
    fn back_while_it_loads_is_no_failure() {
        let e = tumr_adapter::AdapterError::LaunchFailed(
            tumr_adapter_react_native::CLOSED_EARLY.into(),
        );
        assert_eq!(closed_early(Err(e.to_string())), Ok(()));
        let real = Err("Metro did not start".to_string());
        assert_eq!(closed_early(real.clone()), real);
    }

    #[test]
    fn another_project_wins() {
        let Tap::Go(first) = tapped("s3", "tern") else {
            panic!("the first tap starts it")
        };
        let Tap::Go(second) = tapped("s3", "maison") else {
            panic!("another project starts")
        };
        assert!(!latest("s3", first) && latest("s3", second));
        assert!(!once_more("s3", first, false));
        assert!(latest("s3", second), "the older one leaves the newer alone");
        assert!(!once_more("s3", second, true));
        // a tap on another device is its own
        assert!(matches!(tapped("s4", "maison"), Tap::Go(1)));
    }
}
