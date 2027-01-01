//! Core side of INS-005/006: `components.list / remove / repair / clean` and `admin.run`.
//!
//! Changing components is refused while an install job runs. `admin.run` first checks whether
//! the setting is already on (then no UAC prompt is shown at all), and otherwise starts
//! `tumr-elevate.exe` from the Core's own folder (never from PATH) through UAC.

use std::sync::atomic::Ordering;
use tumr_device::emulator::{SavedState, STATE_UNUSED_DAYS};

use tumr_api::methods::{AdminRunParams, AdminRunResult, RemoveComponentParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_elevate::{describe_exit, exit, Action};
use tumr_installer::layout::Layout;
use tumr_installer::manage;
use tumr_installer::InstallError;

use crate::api_server::{internal, ok, ApiState};

fn err(id: Id, code: i64, msg: impl Into<String>) -> Response {
    Response::err(Some(id), RpcError::new(code, msg))
}

fn install_running(state: &ApiState) -> bool {
    state
        .install_job
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|j| j.is_running())
}

fn manage_error(id: Id, e: &InstallError) -> Response {
    match e {
        InstallError::Unsupported(m) => err(id, codes::INVALID_PARAMS, m.clone()),
        other => internal(id, other),
    }
}

pub fn list(state: &ApiState, id: Id, sizes: bool) -> Response {
    if !sizes {
        return match manage::verify_only(&state.db) {
            Ok(components) => ok(
                id,
                &serde_json::json!({ "components": components, "disk": null }),
            ),
            Err(e) => internal(id, &e),
        };
    }
    match manage::verify(&state.db) {
        Ok(components) => {
            let disk = manage::disk_usage(&Layout::new(&state.toolchains), &components);
            let folders: Vec<(String, String)> = components
                .iter()
                .map(|c| (c.id.clone(), c.path.clone()))
                .collect();
            ok(
                id,
                &serde_json::json!({ "components": components, "disk": disk,
                    // OPT-118: the names of the known projects per part; null: not known yet
                    "used_by": crate::project_parts::used_by(&state.data_root, &folders),
                    // SNAP-004: quick-start states; `unused` ones go with the next clean-up
                    "saved_states": saved_states(state), "unused_after_days": STATE_UNUSED_DAYS,
                    // MATE-123: TUMR Mates built on this PC; `components.remove` takes their ids
                    "custom_mates": crate::mate_space::list(state),
                    "custom_mates_unused_after_days": crate::mate_space::UNUSED_DAYS }),
            )
        }
        Err(e) => internal(id, &e),
    }
}

pub fn remove(state: &ApiState, id: Id, p: &RemoveComponentParams) -> Response {
    if install_running(state) {
        return err(
            id,
            codes::BUSY,
            "an install is running; try again when it has finished",
        );
    }
    if p.id.starts_with("mate/") {
        return remove_custom_mate(state, id, &p.id);
    }
    match manage::remove(&state.db, &Layout::new(&state.toolchains), &p.id, p.force) {
        Ok(r) => {
            state.scan_stale.store(true, Ordering::Relaxed);
            tracing::info!(component = %r.id, freed = r.freed_bytes, "component removed");
            ok(id, &r)
        }
        Err(e) => manage_error(id, &e),
    }
}

/// MATE-123: a TUMR Mate that was built on this PC, and nothing else.
pub fn remove_custom_mate(state: &ApiState, id: Id, which: &str) -> Response {
    match crate::mate_space::remove(state, which) {
        Some(Ok(freed)) => {
            tracing::info!(mate = %which, freed, "custom Mate removed");
            let path = state.toolchains.join(which).display().to_string();
            ok(
                id,
                &manage::Removed {
                    id: which.into(),
                    path,
                    freed_bytes: freed,
                },
            )
        }
        Some(Err(e)) => err(id, codes::INVALID_PARAMS, e),
        None => err(id, codes::INVALID_PARAMS, "that is no TUMR Mate of this PC"),
    }
}

pub fn repair(state: &ApiState, id: Id) -> Response {
    if install_running(state) {
        return err(
            id,
            codes::BUSY,
            "an install is running; try again when it has finished",
        );
    }
    match manage::repair(&state.db, &Layout::new(&state.toolchains)) {
        Ok(removed) => {
            state.scan_stale.store(true, Ordering::Relaxed);
            ok(id, &serde_json::json!({ "removed": removed }))
        }
        Err(e) => manage_error(id, &e),
    }
}

/// SNAP-004: the quick-start states on disk, without those of emulators that run, sleep or still end.
fn saved_states(state: &ApiState) -> Vec<SavedState> {
    let running = crate::device_api::running(state);
    tumr_device::emulator::saved_states(
        &crate::device_api::avd_home(state),
        std::time::SystemTime::now(),
    )
    .into_iter()
    .filter(|s| running.iter().all(|r| r.avd != s.avd))
    .filter(|s| !crate::device_api::is_ending(state, &s.avd))
    .collect()
}

/// SNAP-004: deletes the states of emulators nobody started for [`STATE_UNUSED_DAYS`].
fn drop_unused_states(state: &ApiState) -> Vec<SavedState> {
    let home = crate::device_api::avd_home(state);
    saved_states(state)
        .into_iter()
        .filter(|s| s.unused_days >= STATE_UNUSED_DAYS)
        .filter_map(|s| {
            let bytes = tumr_device::emulator::drop_state(&home.join(format!("{}.avd", s.avd)));
            tracing::info!(avd = %s.avd, bytes, days = s.unused_days, "unused quick-start state deleted");
            (bytes > 0).then_some(SavedState { bytes, ..s })
        })
        .collect()
}

/// OPT-126: deletes what older versions saved for stopped emulators, which TUMR never loads any more.
/// Only when somebody asks for exactly that.
fn drop_leftovers(state: &ApiState, id: Id) -> Response {
    let home = crate::device_api::avd_home(state);
    let mut freed = 0;
    for s in saved_states(state).iter().filter(|s| s.leftover_bytes > 0) {
        let bytes = tumr_device::emulator::prune_old(&home.join(format!("{}.avd", s.avd)));
        tracing::info!(avd = %s.avd, bytes, "old saved states deleted");
        freed += bytes;
    }
    ok(id, &serde_json::json!({ "freed_bytes": freed }))
}

pub fn clean(state: &ApiState, id: Id, leftovers: bool) -> Response {
    if leftovers {
        return drop_leftovers(state, id);
    }
    if install_running(state) {
        return err(
            id,
            codes::BUSY,
            "an install is running; its downloads are in use",
        );
    }
    match manage::clean(&Layout::new(&state.toolchains)) {
        Ok(freed) => {
            let states = drop_unused_states(state);
            let builds = crate::mate_space::tidy_all(state);
            let total = freed + builds + states.iter().map(|s| s.bytes).sum::<u64>();
            ok(
                id,
                &serde_json::json!({ "freed_bytes": total, "saved_states": states, "custom_mate_bytes": builds }),
            )
        }
        Err(e) => internal(id, &e),
    }
}

/// Current state of the setting an action changes: Some(result) when nothing needs doing.
fn already(action: Action) -> Option<(&'static str, String)> {
    match action {
        Action::EnableWhpx => match tumr_platform::system::whpx_status() {
            tumr_platform::system::WhpxStatus::Usable => Some(("already-on", "Windows Hypervisor Platform is on and usable".into())),
            tumr_platform::system::WhpxStatus::NoHypervisor => Some((
                "needs-firmware",
                "Windows Hypervisor Platform is installed but no hypervisor is running: restart Windows; if it stays off, turn on CPU virtualization (VT-x / AMD-V / SVM) in the BIOS/UEFI settings. Software cannot change that.".into(),
            )),
            _ => None,
        },
        Action::AllowPhones => tumr_platform::firewall::lets_phones_in().then(|| {
            (
                "already-on",
                "Windows Firewall already lets phones reach TUMR".into(),
            )
        }),
        Action::EnableLongPaths => tumr_platform::os::long_paths_enabled()
            .ok()
            .filter(|on| *on)
            .map(|_| ("already-on", "Win32 long paths are already enabled".into())),
    }
}

pub fn admin_run(state: &ApiState, id: Id, client: Option<&str>, p: &AdminRunParams) -> Response {
    let Some(action) = Action::parse(&p.action) else {
        let names: Vec<&str> = Action::ALL.iter().map(|a| a.name()).collect();
        return err(
            id,
            codes::INVALID_PARAMS,
            format!(
                "unknown action '{}'; allowed: {}",
                p.action,
                names.join(", ")
            ),
        );
    };
    let audit = |status: &str| {
        let db = state
            .db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = db.audit(
            tumr_installer::now_unix(),
            client,
            "admin.run",
            Some(&format!("{} -> {status}", action.name())),
        );
    };
    let reply = |id: Id, status: &str, message: String| {
        ok(
            id,
            &AdminRunResult {
                action: action.name().into(),
                status: status.into(),
                message,
            },
        )
    };
    if let Some((status, message)) = already(action) {
        return reply(id, status, message);
    }
    let helper = match std::env::current_exe() {
        Ok(exe) => exe.with_file_name("tumr-elevate.exe"),
        Err(e) => return internal(id, &e),
    };
    if !helper.is_file() {
        return err(
            id,
            codes::INTERNAL_ERROR,
            format!("elevated helper not found at {}", helper.display()),
        );
    }
    tracing::info!(action = action.name(), client = ?client, "starting the elevated helper (UAC prompt)");
    audit("requested");
    let result = tumr_platform::elevate::run_as_admin(&helper, &[action.name()]);
    state.scan_stale.store(true, Ordering::Relaxed);
    let (status, message) = match result {
        Ok(tumr_platform::elevate::Elevation::Declined) => (
            "declined",
            "the Windows administrator prompt was declined; nothing was changed".to_string(),
        ),
        Ok(tumr_platform::elevate::Elevation::Exited(code)) => {
            let status = match code {
                exit::DONE => "done",
                exit::RESTART_REQUIRED => "restart-required",
                _ => "failed",
            };
            (
                status,
                format!("{}: {}", action.title(), describe_exit(code)),
            )
        }
        Err(e) => ("failed", format!("cannot start the elevated helper: {e}")),
    };
    audit(status);
    tracing::info!(action = action.name(), status, "elevated helper finished");
    reply(id, status, message)
}
