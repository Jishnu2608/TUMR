//! TMW-04: the Full route: a project as its own app, started from the choice in TUMR Mate or from
//! `tumr mate start --full`. TUMR remembers which apps it installed and tells Mate, whose list then
//! opens them. Only those can be removed, one by one and after a person said yes.

use std::path::Path;
use std::sync::PoisonError;

use serde_json::{json, Value};
use tumr_api::methods::{MateCleanParams, MateListParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::link::{project_id, Engine, Link, OwnApp};
use tumr_storage::mate::{MatePlace, MateProject};

use crate::api_server::{ok, ApiState};

/// MATE-062, said once per project, before its first own app.
pub(crate) const DATA_STAYS: &str =
    "it starts empty: the data the project has in TUMR Mate stays there and does not move over";

/// What a run did to a project's own app; the folder.
#[derive(Debug, Clone)]
pub(crate) enum News {
    /// It runs: a tap in Mate's list opens it from now on.
    Started(String),
    Failed(String),
}

/// [`tell_later`] asks for ten minutes.
const TRIES: u32 = 60;
const AGAIN: std::time::Duration = std::time::Duration::from_secs(10);

fn now() -> i64 {
    tumr_installer::now_unix()
}

/// The device a record belongs to: an emulator's own name (its serial changes), a phone's opaque id.
pub(crate) fn device_key(state: &ApiState, serial: &str) -> String {
    crate::device_api::running(state)
        .into_iter()
        .find(|r| r.serial == serial)
        .map_or_else(|| crate::device_api::display_name(state, serial), |r| r.avd)
}

fn name_of(path: &str) -> String {
    Path::new(path)
        .file_name()
        .map_or_else(|| "project".into(), |n| n.to_string_lossy().into_owned())
}

/// Whether a project becomes an app of its own. An Expo project without its `android` folder runs
/// inside Expo Go, and a web project in the browser.
pub(crate) fn has_own_app(adapter: &str, folder: &Path) -> bool {
    match adapter {
        "web" => false,
        "react-native" => folder.join("android").is_dir(),
        _ => true,
    }
}

/// What is known about a folder, or a new record.
pub(crate) fn project(state: &ApiState, path: &str) -> MateProject {
    let id = project_id(Path::new(path));
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    db.mate_project(&id).ok().flatten().unwrap_or(MateProject {
        id,
        folder: path.into(),
        name: name_of(path),
        ..MateProject::default()
    })
}

pub(crate) fn save(state: &ApiState, p: &MateProject) {
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(e) = db.save_mate_project(p) {
        tracing::warn!(error = %e, "remembering a project of TUMR Mate");
    }
}

fn places(state: &ApiState, device: &str) -> Vec<MatePlace> {
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    db.mate_places(device).unwrap_or_default()
}

fn save_place(state: &ApiState, p: &MatePlace) {
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(e) = db.save_mate_place(p) {
        tracing::warn!(error = %e, "remembering where a project of TUMR Mate is");
    }
}

/// The project runs now: in Mate (`mate`), or as its own app (`app`: package and activity).
pub(crate) fn opened(
    state: &ApiState,
    path: &str,
    adapter: &str,
    serial: &str,
    mate: Option<&str>,
    app: Option<(&str, &str)>,
) {
    let mut p = project(state, path);
    p.kind = adapter.into();
    p.route = if mate.is_some() { "preview" } else { "full" }.into();
    p.last_unix = now();
    save(state, &p);
    let device = device_key(state, serial);
    let mut at = places(state, &device)
        .into_iter()
        .find(|x| x.id == p.id)
        .unwrap_or(MatePlace {
            id: p.id,
            device,
            ..MatePlace::default()
        });
    if let Some(m) = mate {
        at.mate = m.into();
    }
    if let Some((package, activity)) = app {
        at.package = package.into();
        at.activity = activity.into();
    }
    at.last_unix = now();
    save_place(state, &at);
}

/// The limits a person has accepted for this project.
pub(crate) fn accept(state: &ApiState, path: &str, met: &[&str]) {
    let mut p = project(state, path);
    let mut all: Vec<&str> = p.limits.split(',').filter(|l| !l.is_empty()).collect();
    all.extend(met);
    all.sort_unstable();
    all.dedup();
    let all = all.join(",");
    if all != p.limits {
        p.limits = all;
        save(state, &p);
    }
}

/// The project's own app is on the device: from here on TUMR knows it, also when the run is stopped
/// in the same moment.
pub(crate) fn installed_as(
    state: &ApiState,
    path: &str,
    adapter: &str,
    serial: &str,
    package: &str,
) {
    let found = tumr_device::app::launcher_activity(state.adb_port, serial, package);
    let activity = match found.as_deref().map(|c| c.split_once('/')) {
        Ok(Some((_, a))) if a.starts_with('.') => format!("{package}{a}"),
        Ok(Some((_, a))) => a.to_string(),
        _ => String::new(),
    };
    let app = Some((package, activity.as_str()));
    opened(state, path, adapter, serial, None, app);
}

/// A run has started: remembers it, tells Mate, and returns what a person should know.
pub(crate) fn after(state: &ApiState, run: &crate::run_api::RunInfo) -> Option<String> {
    use crate::run_api::Route;
    let note = match run.route {
        Route::App => return None,
        Route::Preview => {
            let mate = Some(run.package.as_str());
            opened(state, &run.project, &run.adapter, &run.serial, mate, None);
            None
        }
        Route::Full => {
            let id = project_id(Path::new(&run.project));
            let in_mate = places(state, &device_key(state, &run.serial))
                .iter()
                .any(|p| p.id == id && !p.mate.is_empty());
            installed_as(state, &run.project, &run.adapter, &run.serial, &run.package);
            in_mate.then(|| first_note(state, &run.project)).flatten()
        }
    };
    let news = (run.route == Route::Full).then(|| News::Started(run.project.clone()));
    tell_later(state, &run.serial, news);
    note
}

/// [`tell_mates`], without holding up a run.
pub(crate) fn tell_later(state: &ApiState, serial: &str, news: Option<News>) {
    let Some(state) = state.self_ref.get().and_then(std::sync::Weak::upgrade) else {
        return;
    };
    let serial = serial.to_string();
    let run = state.runs.load(std::sync::atomic::Ordering::SeqCst);
    std::thread::spawn(move || {
        // some phones freeze Mate as soon as the project's own app is in front: it answers when it
        // is looked at again. The next run tells it itself
        let runs = || state.runs.load(std::sync::atomic::Ordering::SeqCst);
        let mut told = Vec::new();
        for _ in 0..TRIES {
            if tell(&state, &serial, news.as_ref(), &mut told) || runs() != run {
                return;
            }
            std::thread::sleep(AGAIN);
        }
    });
}

/// MATE-062: the sentence for a project's first own app, once.
pub(crate) fn first_note(state: &ApiState, path: &str) -> Option<String> {
    let mut p = project(state, path);
    if p.told {
        return None;
    }
    p.told = true;
    let name = p.name.clone();
    save(state, &p);
    Some(format!("{name} is installed as its own app; {DATA_STAYS}"))
}

fn engine(adapter: &str) -> Engine {
    match adapter {
        "flutter" => Engine::Flutter,
        "react-native" => Engine::ReactNative,
        "web" => Engine::Web,
        _ => Engine::Apk,
    }
}

/// The packages on the device; `None`: it does not answer, which is not "nothing is there".
fn installed(state: &ApiState, serial: &str) -> Option<Vec<String>> {
    let out = tumr_device::adb::shell(state.adb_port, serial, "pm list packages").ok()?;
    let all: Vec<String> = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .map(str::to_string)
        .collect();
    (!all.is_empty()).then_some(all)
}

/// The records of a device, after dropping own apps that a person has removed there.
fn checked(state: &ApiState, serial: &str) -> (Vec<MatePlace>, Vec<String>) {
    let device = device_key(state, serial);
    let mut all = places(state, &device);
    let Some(there) = installed(state, serial) else {
        return (all, Vec::new());
    };
    for p in &mut all {
        if !p.package.is_empty() && !there.contains(&p.package) {
            p.package.clear();
            p.activity.clear();
            save_place(state, p);
        }
    }
    all.retain(|p| !p.mate.is_empty() || !p.package.is_empty());
    (all, there)
}

fn link(state: &ApiState, serial: &str, package: &str) -> Link {
    Link {
        adb_port: state.adb_port,
        serial: serial.into(),
        package: package.into(),
    }
}

/// Every Mate on the device that runs now gets the list of own apps. One that does not run gets it
/// the next time TUMR opens something in it.
pub(crate) fn tell_mates(state: &ApiState, serial: &str, news: Option<&News>) {
    tell(state, serial, news, &mut Vec::new());
}

/// Tells those that are not in `told` yet; whether all have answered.
fn tell(state: &ApiState, serial: &str, news: Option<&News>, told: &mut Vec<String>) -> bool {
    let (started, failed) = match news {
        Some(News::Started(f)) => (Some(project(state, f).id), None),
        Some(News::Failed(f)) => (None, Some(project(state, f).name)),
        None => (None, None),
    };
    let (places, there) = checked(state, serial);
    let mut apps = Vec::new();
    for p in places.iter().filter(|p| !p.package.is_empty()) {
        let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        if let Ok(Some(known)) = db.mate_project(&p.id) {
            apps.push(OwnApp {
                id: p.id.clone(),
                name: known.name,
                engine: engine(&known.kind),
                package: p.package.clone(),
                activity: p.activity.clone(),
            });
        }
    }
    let mut all = true;
    for m in there.iter().filter(|p| crate::mate_api::is_mate(p)) {
        if told.contains(m) {
            continue;
        }
        if tumr_device::app::pid(state.adb_port, serial, m).is_none() {
            continue;
        }
        let l = link(state, serial, m);
        if let Err(e) = l.hello().and_then(|h| {
            l.with_token(h, |h| {
                l.own_apps(h, &apps, started.as_deref(), failed.as_deref())
            })
        }) {
            tracing::debug!(mate = %m, error = %e, "Mate's list of own apps");
            all = false;
        } else {
            told.push(m.clone());
        }
    }
    all
}

/// MATE-094: a phone may ask its user before an install, and drops the question silently when
/// nobody looks. So Mate comes to the front first: the person has just chosen there. Without a Mate
/// nothing happens.
pub(crate) fn mate_to_front(state: &ApiState, path: &str, serial: &str) {
    let Some(there) = installed(state, serial) else {
        return;
    };
    let id = project_id(Path::new(path));
    let had = places(state, &device_key(state, serial))
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| p.mate);
    let mates: Vec<&String> = there
        .iter()
        .filter(|p| crate::mate_api::is_mate(p))
        .collect();
    let Some(m) = mates
        .iter()
        .find(|m| Some(m.as_str()) == had.as_deref())
        .or(mates.iter().min())
    else {
        return;
    };
    match crate::mate_api::bring_to_front(state.adb_port, serial, m) {
        Ok(()) => {
            let _ = link(state, serial, m).wait_ready(crate::mate_api::READY, || {});
        }
        Err(e) => tracing::warn!(error = %e, "bringing Mate to the front before the install"),
    }
}

/// MATE-066: projects were in this Mate, and it is not on the device any more: how many.
pub(crate) fn lost(state: &ApiState, serial: &str, there: &[String]) -> usize {
    places(state, &device_key(state, serial))
        .iter()
        .filter(|p| !p.mate.is_empty() && !there.contains(&p.mate))
        .count()
}

/// After a new Mate is on the device: what was in the lost one is gone.
pub(crate) fn mate_is_new(state: &ApiState, serial: &str, mate: &str) {
    for mut p in places(state, &device_key(state, serial)) {
        if p.mate == mate {
            p.mate.clear();
            save_place(state, &p);
        }
    }
}

/// `mate.list`.
pub fn list(state: &ApiState, id: Id, p: &MateListParams) -> Response {
    match list_inner(state, p.target.as_deref()) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn list_inner(state: &ApiState, target: Option<&str>) -> Result<Value, RpcError> {
    let t = crate::app_api::target(state, target)?;
    let (places, there) = checked(state, &t.serial);
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    let projects: Vec<Value> = places
        .iter()
        .filter_map(|at| {
            let p = db.mate_project(&at.id).ok().flatten()?;
            Some(json!({
                "id": p.id, "name": p.name, "folder": p.folder, "kind": p.kind,
                "route": p.route, "icon": p.icon, "last_unix": at.last_unix,
                "in_mate": (!at.mate.is_empty()).then_some(&at.mate),
                "mate_gone": !at.mate.is_empty() && !there.contains(&at.mate),
                "app": (!at.package.is_empty()).then_some(&at.package),
            }))
        })
        .collect();
    Ok(json!({ "device": t.shown, "projects": projects }))
}

/// `mate.clean`: looks first; removes only when `confirmed`.
pub fn clean(state: &ApiState, id: Id, p: &MateCleanParams) -> Response {
    match clean_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// Whether what a person typed names this project: its folder, its name or its id.
fn names(typed: &str, p: &MateProject) -> bool {
    let folder = tumr_storage::trust::path_key(&crate::run_api::normalise(typed));
    typed == p.id
        || typed.eq_ignore_ascii_case(&p.name)
        || folder == tumr_storage::trust::path_key(&p.folder)
}

fn clean_inner(state: &ApiState, p: &MateCleanParams) -> Result<Value, RpcError> {
    let t = crate::app_api::target(state, p.target.as_deref())?;
    let (places, _) = checked(state, &t.serial);
    let known: Vec<(MatePlace, MateProject)> = {
        let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        places
            .into_iter()
            .filter_map(|at| Some((at.clone(), db.mate_project(&at.id).ok().flatten()?)))
            .collect()
    };
    for typed in &p.projects {
        if !known.iter().any(|(_, k)| names(typed, k)) {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                    "{typed} is not among the projects on {}; `tumr mate list` shows them",
                    t.shown
                ),
            ));
        }
    }
    // without a name: every own app; Mate's copy of a project only when it is asked for
    let chosen: Vec<&(MatePlace, MateProject)> = known
        .iter()
        .filter(|(at, k)| {
            let named = p.projects.iter().any(|typed| names(typed, k));
            (named || p.projects.is_empty())
                && (!at.package.is_empty() || (p.forget && !at.mate.is_empty()))
        })
        .collect();
    let mut items = Vec::new();
    for (at, k) in chosen {
        let forget = p.forget && !at.mate.is_empty();
        let mut item = json!({
            "id": k.id, "name": k.name,
            "app": (!at.package.is_empty()).then_some(&at.package), "forget": forget,
        });
        if p.confirmed {
            item["error"] = remove(state, &t.serial, at, forget)
                .err()
                .map_or(Value::Null, Value::from);
        }
        items.push(item);
    }
    if p.confirmed {
        tell_mates(state, &t.serial, None);
    }
    Ok(json!({ "device": t.shown, "items": items, "done": p.confirmed }))
}

fn remove(state: &ApiState, serial: &str, at: &MatePlace, forget: bool) -> Result<(), String> {
    let mut at = at.clone();
    if !at.package.is_empty() {
        // never Mate, a browser or anything else that a wrong record could name
        let own =
            tumr_device::adb::shell(state.adb_port, serial, "pm list packages -3").is_ok_and(|l| {
                l.lines()
                    .any(|l| l.trim() == format!("package:{}", at.package))
            });
        let shared = at.package == tumr_adapter_react_native::EXPO_GO;
        if crate::mate_api::is_mate(&at.package) || shared || !own {
            return Err(format!("{} is not an app that TUMR installed", at.package));
        }
        let runs = state
            .run_info
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|i| i.package == at.package && i.serial == serial);
        if runs {
            crate::run_api::stop_run(state);
        }
        tumr_device::app::uninstall(state.adb_port, serial, &at.package)?;
        tracing::info!(package = %at.package, "own app of a project removed");
        at.package.clear();
        at.activity.clear();
        save_place(state, &at);
    }
    if forget {
        crate::mate_api::bring_to_front(state.adb_port, serial, &at.mate)?;
        let l = link(state, serial, &at.mate);
        l.wait_ready(crate::mate_api::READY, || {})
            .and_then(|h| l.with_token(h, |h| l.forget(h, &at.id)))
            .map_err(|e| e.to_string())?;
        at.mate.clear();
        save_place(state, &at);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_project_with_an_app_of_its_own_can_be_installed() {
        let dir = std::env::temp_dir().join(format!("tumr-own-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!has_own_app("web", &dir));
        assert!(!has_own_app("react-native", &dir), "Expo Go's");
        std::fs::create_dir(dir.join("android")).unwrap();
        assert!(has_own_app("react-native", &dir));
        assert!(has_own_app("gradle-android", &dir) && has_own_app("flutter", &dir));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_project_is_named_by_folder_name_or_id() {
        let p = MateProject {
            id: "shop-1a2b3c".into(),
            name: "Shop".into(),
            folder: r"D:\Work\Shop".into(),
            ..MateProject::default()
        };
        for typed in ["shop", "shop-1a2b3c", r"d:\work\shop"] {
            assert!(names(typed, &p), "{typed}");
        }
        assert!(!names("sho", &p) && !names(r"D:\Work", &p));
    }
}
