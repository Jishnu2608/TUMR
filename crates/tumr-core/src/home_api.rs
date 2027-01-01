//! The setup window's home screen for returning users (AUD-P3-24): recent projects, what runs
//! now, the current problems and the agent-fix feed, in one call (`home.summary`).
//!
//! Recent projects live in `<data>/recent-projects.json`, updated on every `project.run`; the
//! feed lives in the diagnostics store ([`crate::diag_api::DiagStore::note_check`]) and lasts as
//! long as the Core runs.

use std::path::Path;
use std::sync::PoisonError;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tumr_api::rpc::{codes, Id, Response, RpcError};

use crate::api_server::{ok, ApiState};

const FILE: &str = "recent-projects.json";
const KEEP: usize = 12;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentProject {
    pub path: String,
    pub adapter: String,
    pub last_run_unix: u64,
    pub runs: u32,
    /// MATE-170: what the owner calls it, when that is not the folder's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

fn key(path: &str) -> String {
    path.trim_end_matches(['\\', '/'])
        .replace('/', "\\")
        .to_lowercase()
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

#[must_use]
pub fn load(data_root: &Path) -> Vec<RecentProject> {
    std::fs::read_to_string(data_root.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// `list` with `project` moved to the top (newest first, at most [`KEEP`]).
#[must_use]
pub fn with_run(
    mut list: Vec<RecentProject>,
    project: &str,
    adapter: &str,
    at: u64,
) -> Vec<RecentProject> {
    let before = list.iter().find(|r| key(&r.path) == key(project));
    let (runs, name) = before.map_or((0, None), |r| (r.runs, r.name.clone()));
    list.retain(|r| key(&r.path) != key(project));
    list.insert(
        0,
        RecentProject {
            path: project.to_string(),
            adapter: adapter.to_string(),
            last_run_unix: at,
            runs: runs + 1,
            name,
        },
    );
    list.truncate(KEEP);
    list
}

/// Called when a project starts running.
pub fn record_run(data_root: &Path, project: &str, adapter: &str) {
    let list = with_run(load(data_root), project, adapter, now_unix());
    let _ = save(data_root, &list);
}

fn save(data_root: &Path, list: &[RecentProject]) -> std::io::Result<()> {
    let text = serde_json::to_string_pretty(list).map_err(std::io::Error::other)?;
    std::fs::write(data_root.join(FILE), text)
}

/// The name the owner gave the project, or `None`.
pub(crate) fn name_of(data_root: &Path, project: &str) -> Option<String> {
    let mut all = load(data_root).into_iter();
    all.find(|r| key(&r.path) == key(project))?.name
}

/// `home.icon`: only of a project in the list, whose files TUMR reads anyway.
pub fn icon(state: &ApiState, id: Id, p: &Value) -> Response {
    let path = p["path"].as_str().unwrap_or_default();
    let known = load(&state.data_root)
        .iter()
        .any(|r| key(&r.path) == key(path));
    let icon = known.then(|| crate::icon::of(Path::new(path))).flatten();
    ok(id, &json!({ "png": icon.as_ref().map(crate::icon::text) }))
}

/// `home.rename`.
pub fn rename(state: &ApiState, id: Id, p: &Value) -> Response {
    let path = p["path"].as_str().unwrap_or_default();
    let name = p["name"].as_str().unwrap_or_default();
    let name: String = name.chars().filter(|c| !c.is_control()).take(60).collect();
    let name = Some(name.trim().to_string()).filter(|n| !n.is_empty());
    let mut list = load(&state.data_root);
    let Some(r) = list.iter_mut().find(|r| key(&r.path) == key(path)) else {
        let e = RpcError::new(codes::INVALID_PARAMS, "TUMR has not run this project yet");
        return Response::err(Some(id), e);
    };
    r.name.clone_from(&name);
    match save(&state.data_root, &list) {
        Ok(()) => {
            crate::mate_tap::renamed(state);
            ok(id, &json!({ "name": name }))
        }
        Err(e) => crate::api_server::internal(id, &e),
    }
}

fn refused(id: Id, why: impl Into<String>) -> Response {
    Response::err(Some(id), RpcError::new(codes::INVALID_PARAMS, why.into()))
}

/// Whether this project runs or starts now.
fn in_use(state: &ApiState, path: &str) -> bool {
    let is = |p: Option<&String>| p.is_some_and(|p| key(p) == key(path));
    let starting = state
        .starting_project
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let run = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|r| r.project.clone());
    let session = json!(crate::session_api::current(state));
    let over = matches!(session["state"].as_str(), None | Some("stopped" | "idle"));
    is(starting.as_ref()) || (is(run.as_ref()) && !over)
}

/// Why this folder is never deleted from the window, whatever the list says: it holds more than one
/// project.
fn holds_more(path: &Path, others: &[String], own: &[&Path]) -> Option<String> {
    if path.parent().is_none() {
        return Some("this is a whole drive".into());
    }
    let inside = |p: &Path| {
        let (a, b) = (
            key(&p.display().to_string()),
            key(&path.display().to_string()),
        );
        a == b || a.starts_with(&format!("{b}\\"))
    };
    if own.iter().any(|p| inside(p)) {
        return Some("this folder holds your Windows user folder or TUMR itself".into());
    }
    let other = others
        .iter()
        .find(|p| key(p) != key(&path.display().to_string()) && inside(Path::new(p)))?;
    Some(format!(
        "this folder holds another project of yours too: {other}"
    ))
}

/// `home.remove`: only the list forgets it.
pub fn remove(state: &ApiState, id: Id, p: &Value) -> Response {
    let path = p["path"].as_str().unwrap_or_default();
    if in_use(state, path) {
        return refused(id, "this project runs now: stop it first");
    }
    let mut list = load(&state.data_root);
    let before = list.len();
    list.retain(|r| key(&r.path) != key(path));
    match save(&state.data_root, &list) {
        Ok(()) => {
            crate::mate_tap::renamed(state);
            // a pinned one may be out of the Core's list already
            ok(id, &json!({ "removed": before != list.len() }))
        }
        Err(e) => crate::api_server::internal(id, &e),
    }
}

/// `home.delete`: the folder goes to the Recycle Bin. Only a listed project, and only after a yes.
pub fn delete(state: &ApiState, id: Id, p: &Value) -> Response {
    let path = p["path"].as_str().unwrap_or_default();
    if p["confirm"].as_bool() != Some(true) {
        return refused(id, "a person has to say yes to this first");
    }
    let list = load(&state.data_root);
    let Some(listed) = list.iter().find(|r| key(&r.path) == key(path)) else {
        return refused(
            id,
            "TUMR has not run this project yet, so it does not delete it",
        );
    };
    if in_use(state, path) {
        return refused(id, "this project runs now: stop it first");
    }
    let folder = Path::new(&listed.path);
    let others: Vec<String> = list.iter().map(|r| r.path.clone()).collect();
    let home = tumr_platform::folders::profile().unwrap_or_default();
    let exe = std::env::current_exe().unwrap_or_default();
    let mut own: Vec<&Path> = vec![&state.data_root, &state.toolchains];
    own.extend(
        [&home, &exe]
            .into_iter()
            .filter(|p| !p.as_os_str().is_empty())
            .map(std::path::PathBuf::as_path),
    );
    if let Some(why) = holds_more(folder, &others, &own) {
        return refused(id, why);
    }
    // its dev server or build tools may stay ready for ten minutes and hold the folder
    state
        .supervisor
        .stop_group(&crate::run_api::tools_group_for(&listed.path));
    if let Err(e) = tumr_platform::recycle::folder(folder) {
        tracing::warn!(error = %e, "a project was not deleted");
        return Response::err(
            Some(id),
            RpcError::new(
                codes::UNAVAILABLE,
                format!("The project was not deleted: {e}."),
            ),
        );
    }
    tracing::info!("a project went to the Recycle Bin");
    {
        // another folder that gets this path later is not trusted because of this one
        let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = db.untrust_project(&listed.path);
        let _ = db.audit(
            tumr_installer::now_unix(),
            None,
            "project.delete",
            Some(&listed.path),
        );
    }
    remove(state, id, p)
}

/// `home.summary`.
pub fn summary(state: &ApiState, id: Id) -> Response {
    let recent: Vec<Value> = load(&state.data_root)
        .into_iter()
        .map(|r| {
            let exists = Path::new(&r.path).is_dir();
            json!({ "path": r.path, "adapter": r.adapter, "last_run_unix": r.last_run_unix,
                    "runs": r.runs, "exists": exists, "name": r.name,
                    "icon": crate::icon::of(Path::new(&r.path)).map(|i| i.mark) })
        })
        .collect();
    let session = crate::session_api::current(state);
    let run = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
    let mut counts = serde_json::Map::new();
    for e in d.problems.entries() {
        let c = serde_json::to_value(e.diagnostic.category)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let n = counts.get(&c).and_then(Value::as_u64).unwrap_or(0) + 1;
        counts.insert(c, json!(n));
    }
    let feed: Vec<Value> = d
        .feed
        .iter()
        .rev()
        .take(20)
        .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        .collect();
    let since_day = crate::diag_api::now_ms().saturating_sub(24 * 3600 * 1000);
    let fixed_today = d
        .feed
        .iter()
        .filter(|e| e.kind == "fixed" && e.at_ms >= since_day)
        .count();
    ok(
        id,
        &json!({
            "recent": recent,
            "session": session,
            "run": run,
            "problems": { "total": d.problems.len(), "by_category": counts },
            "feed": feed,
            "fixed_today": fixed_today,
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_that_holds_more_than_the_project_is_never_deleted() {
        let own = [Path::new(r"C:\Users\me"), Path::new(r"D:\TUMR")];
        let others = [
            r"D:\work\shop".to_string(),
            r"D:\work\shop\inner".into(),
            r"D:\work\shop-2".into(),
        ];
        let of = |p: &str| holds_more(Path::new(p), &others, &own);
        assert!(of(r"D:\").unwrap().contains("drive"));
        assert!(of(r"C:\Users").unwrap().contains("Windows user folder"));
        assert!(of(r"c:/users/ME").is_some());
        assert!(of(r"D:\tumr").is_some());
        assert!(of(r"D:\work").unwrap().contains("another project"));
        assert!(of(r"D:\work\shop").unwrap().contains("inner"));
        assert_eq!(of(r"D:\work\shop-2"), None);
        assert_eq!(of(r"D:\work\shop\inner"), None);
    }

    #[test]
    fn a_project_leaves_the_list_and_keeps_its_folder() {
        let tmp = crate::test_support::TempRoot::new("home-remove");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = ApiState::new(tmp.path().to_path_buf(), auth, db);
        let project = tmp.path().join("shop");
        std::fs::create_dir_all(&project).unwrap();
        let path = project.display().to_string();
        record_run(tmp.path(), &path, "web");
        let asked = json!({ "path": path });
        // without a yes, or not in the list: nothing is deleted
        assert!(delete(&state, Id::Num(1), &asked).error.is_some());
        let other = json!({ "path": tmp.path().display().to_string(), "confirm": true });
        assert!(delete(&state, Id::Num(1), &other).error.is_some());
        assert!(project.is_dir() && load(tmp.path()).len() == 1);
        *state.starting_project.lock().unwrap() = Some(path.clone());
        assert!(remove(&state, Id::Num(1), &asked).error.is_some());
        *state.starting_project.lock().unwrap() = None;
        assert!(remove(&state, Id::Num(1), &asked).error.is_none());
        assert!(project.is_dir() && load(tmp.path()).is_empty());
    }

    #[test]
    fn a_run_moves_its_project_to_the_top_and_counts_it() {
        let l = with_run(Vec::new(), r"D:\a", "flutter", 1);
        let l = with_run(l, r"D:\b", "react-native", 2);
        let l = with_run(l, "d:/a/", "flutter", 3);
        assert_eq!(
            l.len(),
            2,
            "the same folder, written differently, is one project"
        );
        assert_eq!(
            (l[0].path.as_str(), l[0].runs, l[0].last_run_unix),
            ("d:/a/", 2, 3)
        );
        assert_eq!(l[1].path, r"D:\b");
        // MATE-170: a name of its own stays with it
        let mut l = l;
        l[1].name = Some("Shop".into());
        let l = with_run(l, "d:/B", "react-native", 4);
        assert_eq!(l[0].name.as_deref(), Some("Shop"));
        let mut many = Vec::new();
        for i in 0..20 {
            many = with_run(many, &format!(r"D:\p{i}"), "x", i);
        }
        assert_eq!(many.len(), KEEP);
        assert_eq!(many[0].path, r"D:\p19");
    }
}
