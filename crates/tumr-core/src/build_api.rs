//! TB-18: `project.build`: a project's debug APK, without a device: nothing is installed or
//! started, and the running app stays as it is. Made for TUMR Mate, which opens the APK itself.

use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use serde_json::{json, Value};
use tumr_adapter::{AdapterError, Built};
use tumr_api::methods::BuildParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_device::signing::Signed;

use crate::api_server::{ok, ApiState};
use crate::run_api;

pub fn build(state: &ApiState, id: Id, p: &BuildParams) -> Response {
    match inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn inner(state: &ApiState, p: &BuildParams) -> Result<Value, RpcError> {
    let begun = std::time::Instant::now();
    let path = run_api::normalise(&p.path);
    if crate::project_api::require_trusted(state, &p.path).is_err() {
        crate::project_api::require_trusted(state, &path)?;
    }
    let (group, tools, other) = turn(state, &path, "build again when it runs")?;
    let (adapter, mut ctx) = run_api::context_for(state, &path, "", &group)?;
    if let Some(m) = p.module.as_deref().map(str::trim).filter(|m| !m.is_empty()) {
        ctx.module = Some(m.to_string());
    }
    // another project's problems must not appear as the running app's
    let sink = if other {
        crate::serve_api::log_sink(state, &path)
    } else {
        run_api::events_sink(state)
    };
    tracing::info!(adapter = adapter.id(), project = %path, "build");
    let built = if p.release {
        release_key(state, &path, p.debug_key, &mut ctx.env)?;
        adapter.build_release(&ctx, &sink).map(Made::Release)
    } else {
        adapter.build(&ctx, &sink).map(Made::Debug)
    };
    keep_tools(state, &tools, other);
    let seconds = (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    match built {
        Ok(Made::Release(files)) => Ok(json!({
            "status": "built", "adapter": adapter.id(), "project": path, "seconds": seconds,
            "files": files.iter().map(|f| json!({
                "file": f.display().to_string(),
                "bytes": std::fs::metadata(f).map_or(0, |m| m.len()),
                "signed": match tumr_device::signing::signed(f) {
                    Signed::Own => "own",
                    Signed::Debug => "debug",
                    Signed::No => "no",
                },
            })).collect::<Vec<_>>(),
        })),
        Ok(Made::Debug(b)) => {
            let package = tumr_device::app::find_aapt2(&ctx.sdk)
                .and_then(|a| tumr_device::app::apk_package(&a, &b.apk).ok());
            Ok(json!({
                "status": "built", "adapter": adapter.id(), "project": path,
                "apk": b.apk.display().to_string(), "package": package,
                "bytes": std::fs::metadata(&b.apk).map_or(0, |m| m.len()),
                "sha1": tumr_device::signing::apk_cert(&b.apk).map(|c| c.sha1()),
                "reused": b.reused, "seconds": seconds,
            }))
        }
        Err(e @ AdapterError::BuildFailed { .. }) => Ok(json!({
            "status": "build_failed", "adapter": adapter.id(), "project": path,
            "error": e.to_string(), "problems": run_api::problems_of(&e), "seconds": seconds,
        })),
        Err(AdapterError::Unsupported(m)) => Err(RpcError::new(codes::INVALID_PARAMS, m)),
        Err(e) => Err(RpcError::new(codes::UNAVAILABLE, e.to_string())),
    }
}

/// The process group and the build tools' group for work on a folder next to what runs, and
/// whether another project's app runs. Refused while an app is being started (`later`: what to do).
pub(crate) fn turn(
    state: &ApiState,
    path: &str,
    later: &str,
) -> Result<(String, String, bool), RpcError> {
    let starting = state
        .run_starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    // TB-112: a cancelled start may still wait for the device; it builds nothing any more
    if starting && !run_api::is_cancelled(state) {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            format!("an app is being started right now; {later}"),
        ));
    }
    let running = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|i| (i.project.clone(), i.group.clone()));
    let tools = run_api::tools_group_for(path);
    // the running project's own build name, so that this build and one after a save take turns
    let (own, other) = match running {
        Some((project, group)) if project.eq_ignore_ascii_case(path) => (Some(group), false),
        Some(_) => (None, true),
        None => (None, false),
    };
    let group = own.unwrap_or_else(|| tools.replacen("tools:", "build:", 1));
    Ok((group, tools, other))
}

enum Made {
    Debug(Built),
    Release(Vec<PathBuf>),
}

/// TB-01: a release build is signed as the project says. Only when asked, a debug key signs it
/// (the chosen one, else TUMR's), to try the release build on a device.
fn release_key(
    state: &ApiState,
    project: &str,
    debug_key: bool,
    env: &mut std::collections::HashMap<String, String>,
) -> Result<(), RpcError> {
    tumr_adapter::signing::forget_key(env);
    if !debug_key {
        return Ok(());
    }
    let store = crate::key_api::chosen(&state.data_root, project)
        .unwrap_or_else(|| crate::key_api::own_store(&state.toolchains));
    if !store.is_file() {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            format!(
                "{} does not exist yet; the first debug build makes it (`tumr build` or `tumr run`)",
                store.display()
            ),
        ));
    }
    tumr_adapter::signing::use_key(env, &store);
    Ok(())
}

/// TB-40's rule: one project's build tools stay warm. The running app's have the first right.
pub(crate) fn keep_tools(state: &ApiState, tools: &str, other_runs: bool) {
    if other_runs {
        state.supervisor.stop_group(tools);
        return;
    }
    run_api::end_tools(state, Some(tools));
    *state
        .tools_group
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(tools.to_string());
}

/// The folder and key of a project's build, for [`run_api`]'s context.
///
/// # Errors
/// The chosen key's file is gone.
pub(crate) fn sign_with_chosen(
    data_root: &Path,
    project: &str,
    env: &mut std::collections::HashMap<String, String>,
) -> Result<(), RpcError> {
    let Some(store) = crate::key_api::chosen(data_root, project) else {
        return Ok(());
    };
    if !store.is_file() {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            format!(
                "the debug key chosen for this project is gone: {}. Choose again: `tumr key use tumr \"{project}\"`",
                store.display()
            ),
        ));
    }
    tumr_adapter::signing::use_key(env, &store);
    Ok(())
}
