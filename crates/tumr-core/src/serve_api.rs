//! TB-11: `project.serve`: another project's dev server next to the running app, linked to the
//! same device. Made for developing TUMR Mate while it hosts a project: Mate runs with
//! `tumr run`, the hosted project's server with `tumr serve`. It is no second session: the run,
//! its watcher, its problems and the app in front stay as they are.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::PoisonError;

use serde_json::{json, Value};
use tumr_adapter::{Event, Served, Severity, Sink};
use tumr_api::methods::{ServeParams, ServeStopParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};

use crate::api_server::{ok, ApiState};

/// A running dev server: what it serves, the device it is linked to, and its process group.
pub struct Entry {
    framework: &'static str,
    serial: String,
    group: String,
    server: Box<dyn Served>,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the serial stays out of logs (USB-D10)
        f.debug_struct("Entry")
            .field("framework", &self.framework)
            .field("port", &self.server.port())
            .finish_non_exhaustive()
    }
}

/// Dev servers by project folder.
pub type Servers = BTreeMap<String, Entry>;

impl Entry {
    fn view(&self, state: &ApiState, project: &str) -> Value {
        let port = self.server.port();
        json!({
            "project": project, "framework": self.framework, "port": port,
            "url": format!("http://localhost:{port}"), "alive": self.server.alive(),
            "device": crate::device_api::display_name(state, &self.serial),
        })
    }
}

/// The device the servers link to: the running app's, else the session's.
fn device(state: &ApiState) -> Option<String> {
    let run = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .map(|i| i.serial.clone());
    run.or_else(|| crate::device_api::active_serial(state))
}

/// The server's output goes to the run's log with the folder's name in front, never to the
/// run's problems: an agent working on the app must not be sent after another project's errors.
pub(crate) fn log_sink(state: &ApiState, project: &str) -> Sink {
    let diag = state.diag.clone();
    let name = Path::new(project)
        .file_name()
        .map_or_else(|| project.to_string(), |n| n.to_string_lossy().into_owned());
    std::sync::Arc::new(move |e| {
        let (level, text) = match e {
            Event::Phase { message, .. } => ('I', message),
            Event::Log { line } => ('I', line),
            Event::Problem(p) if p.severity == Severity::Error => ('E', p.message),
            Event::Problem(p) => ('W', p.message),
            _ => return,
        };
        diag.lock().unwrap_or_else(PoisonError::into_inner).log(
            "tool",
            level,
            None,
            None,
            &format!("[{name}] {text}"),
        );
    })
}

/// `project.serve`: starts the folder's dev server, or links a running one to the device again.
pub fn serve(state: &ApiState, id: Id, p: &ServeParams) -> Response {
    match serve_inner(state, &p.path) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn serve_inner(state: &ApiState, raw: &str) -> Result<Value, RpcError> {
    let path = crate::run_api::normalise(raw);
    if crate::project_api::require_trusted(state, raw).is_err() {
        crate::project_api::require_trusted(state, &path)?;
    }
    let serial = device(state).ok_or_else(|| {
        RpcError::new(
            codes::UNAVAILABLE,
            "no device is in use; start the app first with `tumr run <folder>`",
        )
    })?;
    let running = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|i| i.project.eq_ignore_ascii_case(&path));
    if running {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            "this project is the running app; its dev server runs already",
        ));
    }
    // held while the server starts, so two calls cannot start it twice
    let mut servers = state.served.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(e) = servers.get(&path) {
        if e.server.alive() && e.serial == serial && e.server.link().is_ok() {
            return Ok(json!({ "served": e.view(state, &path), "started": false }));
        }
    }
    if let Some(old) = servers.remove(&path) {
        end(state, old);
    }
    let group = crate::run_api::tools_group_for(&path).replacen("tools:", "serve:", 1);
    let (adapter, ctx) = crate::run_api::context_for(state, &path, &serial, &group)?;
    let server = adapter.serve(&ctx, log_sink(state, &path)).map_err(|e| {
        state.supervisor.stop_group(&group);
        RpcError::new(codes::INTERNAL_ERROR, e.to_string())
    })?;
    tracing::info!(project = %path, port = server.port(), "dev server started next to the run");
    let entry = Entry {
        framework: adapter.display_name(),
        serial,
        group,
        server,
    };
    let view = entry.view(state, &path);
    servers.insert(path, entry);
    Ok(json!({ "served": view, "started": true }))
}

fn end(state: &ApiState, e: Entry) {
    e.server.stop();
    state.supervisor.stop_group(&e.group);
}

/// `project.serve_stop`: stops the folder's dev server, or all of them without `path`.
pub fn stop(state: &ApiState, id: Id, p: &ServeStopParams) -> Response {
    let mut servers = state.served.lock().unwrap_or_else(PoisonError::into_inner);
    let all = std::mem::take(&mut *servers);
    let wanted = p.path.as_deref().map(crate::run_api::normalise);
    let mut stopped = Vec::new();
    for (path, e) in all {
        if wanted
            .as_ref()
            .is_none_or(|w| w.eq_ignore_ascii_case(&path))
        {
            end(state, e);
            stopped.push(path);
        } else {
            servers.insert(path, e);
        }
    }
    let left: Vec<&String> = servers.keys().collect();
    ok(id, &json!({ "stopped": stopped, "running": left }))
}
