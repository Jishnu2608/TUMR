//! PROJ-001: `project.detect` and `project.trust`, plus the trust gate future build methods
//! (Phase 3: `tumr run`, rebuild, reload) call before running any project code.

use std::path::Path;

use tumr_api::methods::{ProjectPathParams, TrustParams, TrustResult};
use tumr_api::rpc::{codes, Id, Response, RpcError};

use crate::api_server::{internal, ok, ApiState};

/// AUD-P2-19: what is wrong with a project path, in the user's words (`None`: a folder).
#[must_use]
pub fn folder_problem(path: &str) -> Option<String> {
    let t = path.trim();
    if t.is_empty() {
        return Some("Choose your app's folder first.".into());
    }
    let p = Path::new(t);
    if !p.is_absolute() {
        return Some(format!(
            "Use the full path of the folder, starting with the drive (for example D:\\Work\\my-app), not '{t}'."
        ));
    }
    if p.is_file() {
        return Some(format!(
            "'{t}' is a file. Choose the folder that holds it instead."
        ));
    }
    if !p.is_dir() {
        return Some(format!(
            "This folder does not exist: '{t}'. Check the spelling, or choose it with the folder picker."
        ));
    }
    None
}

pub(crate) fn check_dir(path: &str) -> Result<(), RpcError> {
    folder_problem(path).map_or(Ok(()), |m| Err(RpcError::new(codes::INVALID_PARAMS, m)))
}

pub fn detect(state: &ApiState, id: Id, p: &ProjectPathParams) -> Response {
    if let Err(e) = check_dir(&p.path) {
        return Response::err(Some(id), e);
    }
    let detection = tumr_resolver::detect::detect(Path::new(&p.path));
    let trusted = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_trusted(&p.path)
        .unwrap_or(false);
    ok(
        id,
        &serde_json::json!({ "detection": detection, "trusted": trusted }),
    )
}

/// TB-162: the trusted folders, for the list in the window's settings.
pub fn trusted(state: &ApiState, id: Id) -> Response {
    let all = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .trusted_projects();
    match all {
        Ok(all) => {
            let folders: Vec<_> = all
                .into_iter()
                .map(|(path, at)| {
                    let exists = Path::new(&path).is_dir();
                    serde_json::json!({ "path": path, "trusted_unix": at, "exists": exists })
                })
                .collect();
            ok(id, &serde_json::json!({ "folders": folders }))
        }
        Err(e) => internal(id, &e),
    }
}

pub fn trust(state: &ApiState, id: Id, client: Option<&str>, p: &TrustParams) -> Response {
    // trust can be taken from a folder that is gone
    if p.trusted {
        if let Err(e) = check_dir(&p.path) {
            return Response::err(Some(id), e);
        }
    }
    let db = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let now = tumr_installer::now_unix();
    let result = if p.trusted {
        db.trust_project(&p.path, client, now).map(|()| true)
    } else {
        db.untrust_project(&p.path).map(|_| false)
    };
    match result {
        Ok(trusted) => {
            let action = if trusted {
                "project.trust"
            } else {
                "project.untrust"
            };
            let _ = db.audit(now, client, action, Some(&p.path));
            tracing::info!(path = %p.path, trusted, "workspace trust changed");
            drop(db);
            forget_untrusted(state);
            ok(
                id,
                &TrustResult {
                    path: p.path.clone(),
                    trusted,
                },
            )
        }
        Err(e) => internal(id, &e),
    }
}

/// What a refused run says after the folder's name.
const NOT_TRUSTED: &str = "is not trusted yet";

/// TB-75: "not trusted yet" of a refused run goes from the problems once its folder is trusted.
fn forget_untrusted(state: &ApiState) {
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .problems
        .retain(|e| {
            refused_folder(&e.diagnostic.message)
                .is_none_or(|folder| require_trusted(state, folder).is_err())
        });
}

/// The folder in the message of [`require_trusted`].
fn refused_folder(message: &str) -> Option<&str> {
    message
        .strip_prefix('\'')?
        .split_once(&format!("' {NOT_TRUSTED}"))
        .map(|(folder, _)| folder)
}

/// Gate for anything that runs project code. `Err` carries [`codes::UNTRUSTED`].
pub fn require_trusted(state: &ApiState, path: &str) -> Result<(), RpcError> {
    let trusted = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .is_trusted(path)
        .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e.to_string()))?;
    if trusted {
        Ok(())
    } else {
        Err(RpcError::new(
            codes::UNTRUSTED,
            format!("'{path}' {NOT_TRUSTED}. Building runs the project's own scripts (Gradle, npm, Flutter); trust the folder first (`tumr trust`)."),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempRoot;

    #[test]
    fn folder_problems_say_what_is_wrong() {
        let tmp = TempRoot::new("folder-problem");
        let dir = tmp.path().display().to_string();
        assert_eq!(folder_problem(&dir), None);
        let missing = tmp.path().join("does-not-exist").display().to_string();
        assert!(folder_problem(&missing)
            .unwrap()
            .starts_with("This folder does not exist"));
        let file = tmp.path().join("pubspec.yaml");
        std::fs::write(&file, "name: x").unwrap();
        assert!(folder_problem(&file.display().to_string())
            .unwrap()
            .contains("is a file"));
        assert!(folder_problem("my-app")
            .unwrap()
            .starts_with("Use the full path"));
        assert!(folder_problem("  ").is_some());
    }

    #[test]
    fn trust_gate() {
        let tmp = TempRoot::new("trust-gate");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let state = ApiState::new(
            tmp.path().to_path_buf(),
            auth,
            tumr_storage::Db::open_in(tmp.path()).unwrap(),
        );
        let proj = tmp.path().join("proj");
        std::fs::create_dir_all(&proj).unwrap();
        let path = proj.display().to_string();
        let refused = require_trusted(&state, &path).unwrap_err();
        assert_eq!(refused.code, codes::UNTRUSTED);
        // TB-75: the refused run's message, and those of another folder and another kind
        let other = require_trusted(&state, "C:/other").unwrap_err().message;
        for m in [refused.message.as_str(), &other, "SDK missing"] {
            state
                .diag
                .lock()
                .unwrap()
                .problem(tumr_diagnostics::from_message(
                    "run",
                    m,
                    tumr_diagnostics::Category::Environment,
                ));
        }
        let r = trust(
            &state,
            Id::Num(1),
            Some("admin"),
            &TrustParams {
                path: path.clone(),
                trusted: true,
            },
        );
        assert!(r.error.is_none());
        let left: Vec<String> = state
            .diag
            .lock()
            .unwrap()
            .problems
            .entries()
            .iter()
            .map(|e| e.diagnostic.message.clone())
            .collect();
        assert_eq!(left, [other, "SDK missing".to_string()]);
        require_trusted(&state, &path).unwrap();
        require_trusted(&state, &proj.join("android").display().to_string()).unwrap();
        let r = trust(
            &state,
            Id::Num(2),
            None,
            &TrustParams {
                path: path.clone(),
                trusted: false,
            },
        );
        assert!(r.error.is_none());
        assert!(require_trusted(&state, &path).is_err());
        let r = trust(
            &state,
            Id::Num(3),
            None,
            &TrustParams {
                path: "relative".into(),
                trusted: true,
            },
        );
        assert_eq!(r.error.unwrap().code, codes::INVALID_PARAMS);
    }
}
