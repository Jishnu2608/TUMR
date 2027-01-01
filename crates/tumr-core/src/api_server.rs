//! The Core's local API server: JSON-RPC 2.0 over a user-only named pipe.
//!
//! One task accepts connections; each connection gets its own task and may send any
//! number of requests (one per line). The server stops accepting when `stop` fires.
//!
//! Every connection starts unauthenticated. `core.ping` and `auth.login` are always allowed;
//! every other method needs a scope (see [`required_scope`]).

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::BufReader;
use tokio::net::windows::named_pipe::NamedPipeServer;
use tokio::sync::{watch, Notify};

use tumr_api::frame::{read_frame, write_frame, ReadFrame};
use tumr_api::methods::{
    self, AcceptLicenceParams, AdapterCheckParams, AdminRunParams, AppParams, AuditParams,
    BootDeviceParams, ClientInfo, CoreInfo, CreateClientParams, CreateClientResult,
    CreateDeviceParams, DecideParams, DeviceRefParams, DiagnosticGetParams, DiagnosticsParams,
    DigestParams, GrantsParams, InputParams, InstallAppParams, JobParams, LoginParams, LoginResult,
    LogsParams, Pong, PostureParams, PreviewOpenParams, ProfilesParams, ProjectPathParams,
    ProjectPlanParams, ReloadParams, RemoveComponentParams, RevokeClientParams, RevokeClientResult,
    RotateParams, RunParams, RunStatusParams, SelfTestParams, ShutdownAccepted, StartSessionParams,
    TargetParams, TrustParams,
};
use tumr_api::rpc::{codes, parse_request, Id, Request, Response, RpcError};
use tumr_api::{API_VERSION, MAX_MESSAGE_BYTES};

use crate::auth::{AuthStore, Principal, Scope};

/// Shared state visible to request handlers.
#[derive(Debug)]
pub struct ApiState {
    pub started: Instant,
    /// Home folder: config, database, logs, tokens.
    pub data_root: PathBuf,
    /// Toolchains folder (`[storage] toolchains_dir`); the home unless configured.
    pub toolchains: PathBuf,
    pub auth: Mutex<AuthStore>,
    pub db: Arc<Mutex<tumr_storage::Db>>,
    /// Fired by `core.shutdown`; the daemon waits on it.
    pub shutdown_requested: Notify,
    /// The latest install job (INS-003).
    pub install_job: Mutex<Option<Arc<tumr_installer::engine::Job>>>,
    /// CRT-A: the latest TUMR Create job.
    pub create_job: Mutex<Option<Arc<crate::create_api::CreateJob>>>,
    /// Licence texts this Core has shown (id → SHA-256); only these can be accepted.
    pub offered_licences: Mutex<std::collections::HashMap<String, String>>,
    /// Set when an install changed the machine; the next plan rescans.
    pub scan_stale: Arc<std::sync::atomic::AtomicBool>,
    /// Port of the product's private adb server (DEV-007), chosen at start.
    pub adb_port: u16,
    /// Device tracking (DEV-001), started on first use.
    pub adb: Mutex<Option<tumr_device::tracker::Tracker>>,
    /// Emulators the product started (DEV-003), by AVD name.
    pub emulators: Mutex<std::collections::HashMap<String, tumr_device::emulator::Instance>>,
    /// USB-D12 (a): last time something needed TUMR's adb server; the idle stop uses it.
    pub adb_last_use: Mutex<std::time::Instant>,
    /// TB-124: last time somebody used an emulator (`unused.rs`).
    pub last_use: Mutex<std::time::Instant>,
    /// USB-103-Q1: what `device.list` says about the user's adb key, set when TUMR starts adb.
    pub adb_key_note: Mutex<Option<String>>,
    /// USB-105: the device ID the user selected (`device.select`).
    pub active_device: Mutex<Option<String>>,
    /// USB-105: device operations in progress, by serial (a pinned device cannot be switched
    /// away from).
    pub device_pins: Mutex<std::collections::BTreeMap<String, (String, u32)>>,
    /// USB-107: the phone session watcher (drop-outs and reattach) is running.
    pub phone_watch: std::sync::atomic::AtomicBool,
    /// USB-206: the current run / reload and the last finished ones.
    pub operations: Mutex<crate::operation::Operations>,
    /// USB-401: device log streams (one per device in use).
    pub device_logs: Mutex<crate::device_logs::DeviceLogs>,
    /// USB-101: every device seen (typed kind/status, opaque ID, masked serial); created on first use.
    pub device_registry: Mutex<Option<tumr_device::device_model::Registry>>,
    /// HW-02: the GPU mode of the last emulator start and where it came from (AVD name, choice).
    pub gpu_choice: Mutex<Option<(String, crate::gpu_mode::Choice)>>,
    /// HW-01: automatic recoveries in a row of an emulator that stopped drawing the app.
    pub render_recoveries: Mutex<u32>,
    /// One run at a time (TB-83), and how many there were.
    pub run_turn: Mutex<()>,
    pub runs: std::sync::atomic::AtomicU64,
    /// HW-09: serialises writes of `render-checks.json`.
    pub render_log_lock: Mutex<()>,
    /// AVDs being booted right now (a second `device.boot` for one of them is refused as busy).
    pub booting: Mutex<std::collections::HashSet<String>>,
    /// DEV-004: every long-lived tool the Core starts.
    pub supervisor: tumr_supervisor::Supervisor,
    pub ports: tumr_supervisor::PortAllocator,
    /// Step 2.6: the current runtime session (one device at a time in the MVP).
    pub session: Mutex<Option<tumr_session::Session>>,
    /// SES-002: bumped on every session change; `session.wait` sleeps on `session_changed`.
    pub session_version: Mutex<u64>,
    pub session_changed: std::sync::Condvar,
    /// A `session.start` is in progress.
    pub session_busy: std::sync::atomic::AtomicBool,
    /// Phase 3: the app an adapter runs now, what it is, and its events.
    pub run_app: Mutex<Option<Box<dyn tumr_adapter::RunningApp>>>,
    pub run_info: Mutex<Option<crate::run_api::RunInfo>>,
    /// PLUG-003: a run whose first build failed. Its folder stays watched and the run is tried
    /// again on the next save, so the agent loop goes on until the app builds.
    pub run_retry: Mutex<Option<crate::run_api::RetryRun>>,
    /// AUD-P1-6: the process group of a run that is still building or starting (Cancel stops
    /// it), and whether that run was cancelled.
    pub run_starting: Mutex<Option<String>>,
    /// TB-68: the project folder of that run.
    pub starting_project: Mutex<Option<String>>,
    /// AUD-P1-41: the hinge of the running foldable as last set (angle, posture, cover screen).
    pub fold: Mutex<Option<crate::fold_api::FoldState>>,
    pub run_cancelled: std::sync::atomic::AtomicBool,
    /// TB-02: the app module chosen with `tumr run --module`, per project folder; later runs
    /// of the folder (a device switch, the watcher) build it too.
    pub app_modules: Mutex<std::collections::HashMap<String, String>>,
    /// TB-40: the tools group of the project that ran last (its Gradle daemon stays warm).
    pub tools_group: Mutex<Option<String>>,
    /// OPT-105: the tools of the project before it, kept for some minutes while memory is free.
    pub kept_tools: Mutex<Option<(String, std::time::Instant)>>,
    /// OPT-139: what TUMR and its tools take, by the watcher in `load.rs`.
    pub load: crate::load::Load,
    /// TB-77: the unit tests that run, or whose result waits for its caller.
    pub tests: Mutex<Option<Arc<crate::test_api::Job>>>,
    /// TB-11: dev servers of other projects next to the run (`tumr serve`).
    pub served: Mutex<crate::serve_api::Servers>,
    pub run_events: Arc<Mutex<crate::run_api::EventLog>>,
    /// ADP-006: file watcher of the current run.
    pub run_watch: Mutex<Option<crate::watch::Watch>>,
    /// HOOK-001: the watcher has saved files it has not reloaded yet.
    pub watch_busy: std::sync::atomic::AtomicBool,
    /// LOOP-07: how often project files were saved since the Core started; the stop hook sees by
    /// it whether the agent changed anything since its last report.
    pub saves: std::sync::atomic::AtomicU64,
    /// DIA-004: the run's problems and log lines, and the device collector feeding them.
    pub diag: Arc<Mutex<crate::diag_api::DiagStore>>,
    pub diag_collector: Mutex<Option<crate::diag_api::Collector>>,
    /// MCP-003: agent requests waiting for the user's approval.
    pub approvals: crate::agent_api::Approvals,
    /// Phase 4: the preview server, started on first `preview.open`.
    pub preview: std::sync::OnceLock<tumr_stream::PreviewServer>,
    /// TMW-10: phones that reach TUMR over Wi-Fi, made at the first use.
    pub wifi: std::sync::OnceLock<Arc<tumr_mate::wifi::Wifi>>,
    /// MATE-167: the run's project on the owner's other devices.
    pub together: crate::together::Together,
    /// The `Arc` this state lives in (set at start), for background threads such as the watcher.
    pub self_ref: std::sync::OnceLock<std::sync::Weak<ApiState>>,
}

impl ApiState {
    #[must_use]
    pub fn new(data_root: PathBuf, auth: AuthStore, db: tumr_storage::Db) -> Self {
        Self::with_toolchains(data_root.clone(), data_root, auth, db)
    }

    /// Like [`Self::new`] with a separate toolchains folder.
    #[must_use]
    pub fn with_toolchains(
        data_root: PathBuf,
        toolchains: PathBuf,
        auth: AuthStore,
        db: tumr_storage::Db,
    ) -> Self {
        let mut s = Self::bare(data_root, auth, db);
        s.toolchains = toolchains;
        s
    }

    fn bare(data_root: PathBuf, auth: AuthStore, db: tumr_storage::Db) -> Self {
        Self {
            started: Instant::now(),
            toolchains: data_root.clone(),
            data_root,
            auth: Mutex::new(auth),
            db: Arc::new(Mutex::new(db)),
            shutdown_requested: Notify::new(),
            install_job: Mutex::new(None),
            create_job: Mutex::new(None),
            offered_licences: Mutex::new(std::collections::HashMap::new()),
            scan_stale: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            adb_port: tumr_device::server::DEFAULT_PORT,
            adb: Mutex::new(None),
            emulators: Mutex::new(std::collections::HashMap::new()),
            gpu_choice: Mutex::new(None),
            device_registry: Mutex::new(None),
            adb_last_use: Mutex::new(std::time::Instant::now()),
            last_use: Mutex::new(std::time::Instant::now()),
            adb_key_note: Mutex::new(None),
            active_device: Mutex::new(None),
            device_pins: Mutex::new(std::collections::BTreeMap::new()),
            phone_watch: std::sync::atomic::AtomicBool::new(false),
            operations: Mutex::new(crate::operation::Operations::default()),
            device_logs: Mutex::new(crate::device_logs::DeviceLogs::default()),
            render_recoveries: Mutex::new(0),
            run_turn: Mutex::new(()),
            runs: std::sync::atomic::AtomicU64::new(0),
            render_log_lock: Mutex::new(()),
            booting: Mutex::new(std::collections::HashSet::new()),
            supervisor: tumr_supervisor::Supervisor::new(),
            ports: tumr_supervisor::PortAllocator::new(),
            session: Mutex::new(None),
            session_version: Mutex::new(1), // 0 = "not seen yet" in session.wait
            session_changed: std::sync::Condvar::new(),
            session_busy: std::sync::atomic::AtomicBool::new(false),
            run_app: Mutex::new(None),
            run_info: Mutex::new(None),
            run_retry: Mutex::new(None),
            run_starting: Mutex::new(None),
            starting_project: Mutex::new(None),
            fold: Mutex::new(None),
            run_cancelled: std::sync::atomic::AtomicBool::new(false),
            app_modules: Mutex::default(),
            tools_group: Mutex::default(),
            kept_tools: Mutex::default(),
            load: crate::load::Load::default(),
            tests: Mutex::default(),
            served: Mutex::default(),
            run_events: Arc::default(),
            run_watch: Mutex::new(None),
            watch_busy: std::sync::atomic::AtomicBool::new(false),
            saves: std::sync::atomic::AtomicU64::new(0),
            diag: Arc::default(),
            diag_collector: Mutex::new(None),
            approvals: crate::agent_api::Approvals::default(),
            wifi: std::sync::OnceLock::new(),
            together: crate::together::Together::default(),
            self_ref: std::sync::OnceLock::new(),
            preview: std::sync::OnceLock::new(),
        }
    }
}

/// Per-connection state.
#[derive(Debug, Default)]
pub struct Connection {
    pub principal: Option<Principal>,
}

/// USB-702, TB-21: for callers without admin rights the Core itself limits screen reads and
/// input on a phone to the app under test, and clears a request to switch that off.
fn own_app_forced(req: &Request, limited: bool) -> Option<Request> {
    if !limited
        || !matches!(
            req.method.as_str(),
            methods::DEVICE_SCREENSHOT | methods::DEVICE_UI | methods::DEVICE_INPUT
        )
    {
        return None;
    }
    let mut r = req.clone();
    if !r.params.is_object() {
        r.params = serde_json::json!({});
    }
    r.params["own_app_only"] = serde_json::json!(true);
    r.params["any_app"] = serde_json::json!(false);
    Some(r)
}

/// Scope needed for a method; `None` = allowed without login.
///
/// Unknown methods also require a login (observe), so probing without a token reveals
/// nothing; after login they are rejected as "method not found".
#[must_use]
#[allow(clippy::match_same_arms)] // the admin methods stay listed, though unknown ones need admin too
pub fn required_scope(method: &str) -> Option<Scope> {
    match method {
        methods::DEVICE_CREATE
        | methods::DEVICE_PREPARE
        | methods::DEVICE_BOOT
        | methods::DEVICE_STOP
        | methods::APP_INSTALL
        | methods::APP_LAUNCH
        | methods::APP_STOP
        | methods::APP_FORCE_STOP
        | methods::APP_RESTART
        | methods::APP_CLEAR_DATA
        | methods::APP_UNINSTALL
        | methods::SESSION_START
        | methods::SESSION_STOP
        | methods::PROJECT_RUN
        | methods::PROJECT_TEST
        | methods::PROJECT_RELOAD
        | methods::PROJECT_STOP
        | methods::PROJECT_SERVE
        | methods::PROJECT_SERVE_STOP
        | methods::ADAPTER_CHECK
        | methods::DEVICE_SIZE_ADD
        | methods::DEVICE_SIZE_REMOVE
        | methods::DEVICE_SELECT
        | methods::DEVICE_LOGS_CLEAR
        | methods::DEVICE_LOGS_EXPORT
        | methods::DEVICE_LOGS_DELETE => Some(Scope::Control),
        methods::DEVICE_INPUT
        | methods::DEVICE_FINGERPRINT
        | methods::DEVICE_POSTURE
        | methods::DEVICE_ROTATE
        | methods::PREVIEW_OPEN
        | methods::PREVIEW_SELFTEST => Some(Scope::Interact),
        methods::PING | methods::AUTH_LOGIN => None,
        methods::SHUTDOWN
        | methods::PROJECT_TRUST
        | methods::COMPONENTS_REMOVE
        | methods::COMPONENTS_REPAIR
        | methods::COMPONENTS_CLEAN
        | methods::ADMIN_RUN
        | methods::INSTALL_PREPARE
        | methods::INSTALL_ACCEPT_LICENCE
        | methods::INSTALL_START
        | methods::INSTALL_CANCEL
        | methods::PROJECT_CREATE_FRAMEWORKS
        | methods::PROJECT_CREATE_CHECK
        | methods::PROJECT_CREATE_START
        | methods::PROJECT_CREATE_STATUS
        | methods::PROJECT_CREATE_CANCEL
        | methods::AUTH_CLIENT_CREATE
        | methods::AUTH_CLIENT_LIST
        | methods::AUTH_CLIENT_REVOKE
        | methods::AUTH_CLIENT_GRANTS
        | methods::APPROVALS_LIST
        | methods::APPROVALS_DECIDE
        | methods::AUDIT_LIST
        | methods::DIAGNOSTICS_FLAG
        | methods::HOME_ICON
        | methods::HOME_RENAME
        | methods::HOME_REMOVE
        | methods::HOME_DELETE
        | methods::HOME_SUMMARY => Some(Scope::Admin),
        // USB-702: read-only methods are listed; anything else — a method added later without a
        // scope here — needs admin, so it is never reachable by an agent by accident
        methods::INFO
        | methods::DOCTOR
        | methods::ENV_SCAN
        | methods::PROJECT_PLAN
        | methods::PROJECT_DETECT
        | methods::SETTINGS_RUN_ON
        | methods::DEVICE_LIST
        | methods::DEVICE_INFO
        | methods::DEVICE_CAPABILITIES
        | methods::DEVICE_LOGS
        | methods::DEVICE_WAIT
        | methods::DEVICE_DOCTOR
        | methods::DEVICE_AUTHORIZE
        | methods::DEVICE_PROFILES
        | methods::DEVICE_SCREENSHOT
        | methods::DEVICE_UI
        | methods::DEVICE_AUTH_STATE
        | methods::APP_INFO
        | methods::MATE_STATUS
        | methods::MATE_CHECK
        | methods::APP_PERF
        | methods::APP_PERMISSIONS
        | methods::SESSION_STATUS
        | methods::SESSION_WAIT
        | methods::PROJECT_STATUS
        | methods::DIAGNOSTICS_LIST
        | methods::DIAGNOSTICS_GET
        | methods::LOGS_TAIL
        | methods::PREVIEW_STATUS
        | methods::INSTALL_STATUS
        | methods::COMPONENTS_LIST
        | methods::RUNTIME_DIGEST
        | methods::AGENT_CHECK
        | methods::AGENT_LOOP
        | methods::AGENT_LOOP_ASK
        | methods::AGENT_NOTE => Some(Scope::Observe),
        _ => Some(Scope::Admin),
    }
}

/// Checks login and scope for a request; Some(error response) when not allowed.
#[must_use]
pub fn authorize(conn: &Connection, req: &Request) -> Option<Response> {
    let id = req.id.clone();
    if let Some(scope) = required_scope(&req.method) {
        match &conn.principal {
            None => {
                return Some(Response::err(
                    Some(id),
                    RpcError::new(
                        codes::UNAUTHENTICATED,
                        "call auth.login with a valid token first",
                    ),
                ));
            }
            Some(p) if !p.allows(scope) => {
                tracing::warn!(client = %p.client_id, method = %req.method, ?scope, "API call forbidden");
                return Some(Response::err(
                    Some(id),
                    RpcError::new(
                        codes::FORBIDDEN,
                        format!(
                            "client '{}' lacks scope '{scope:?}' for {}",
                            p.name, req.method
                        ),
                    ),
                ));
            }
            Some(_) => {}
        }
    }
    None
}

/// OPT-109: the few methods answered directly on an async worker: they only touch memory (or read a
/// row), and `auth.login` changes the connection itself. Every other method, and every method added
/// later, runs on the blocking pool: the preview stream and `ping` share the workers, and one call
/// that waits (an agent's folder waits up to two minutes for the user's approval) would stall them.
fn is_quick(method: &str) -> bool {
    matches!(
        method,
        methods::PING
            | methods::AUTH_LOGIN
            | methods::INFO
            | methods::SHUTDOWN
            | methods::APPROVALS_LIST
            | methods::APPROVALS_DECIDE
    )
}

/// USB-701: replaces phone serials with their opaque ids in every string of `v`.
pub(crate) fn mask_serials(v: &mut serde_json::Value, serials: &[(String, String)]) {
    match v {
        serde_json::Value::String(s) => {
            for (serial, id) in serials {
                if s.contains(serial.as_str()) {
                    *s = s.replace(serial.as_str(), id);
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| mask_serials(x, serials)),
        serde_json::Value::Object(o) => o.values_mut().for_each(|x| mask_serials(x, serials)),
        _ => {}
    }
}

/// USB-702: masks secrets and personal data in every string of `v`, except `path` values (files
/// the Core wrote for the client to read, such as screenshots).
pub(crate) fn sanitize_strings(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) => {
            let t = tumr_diagnostics::sanitize(s);
            if t != *s {
                *s = t;
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(sanitize_strings),
        serde_json::Value::Object(o) => {
            for (k, x) in o.iter_mut() {
                if k != "path" {
                    sanitize_strings(x);
                }
            }
        }
        _ => {}
    }
}

/// Handles one request on a connection (blocking; env.scan takes seconds — the server runs it
/// on a blocking thread).
pub fn dispatch(state: &ApiState, conn: &mut Connection, req: &Request) -> Response {
    let changes = may_change_device(req);
    if changes {
        mark_used(state);
    }
    crate::unused::asked(state, &req.method);
    let mut resp = dispatch_checked(state, conn, req);
    crate::unused::asked(state, &req.method); // it may have taken long
    if changes {
        mark_used(state); // the request may have started one
    }
    // USB-701 / USB-D10: a phone serial never leaves the Core, also not inside text adb wrote
    // (`adb.exe: device '<serial>' not found`): every client gets the opaque id instead
    let serials = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(tumr_device::device_model::Registry::phone_serials)
        .unwrap_or_default();
    if !serials.is_empty() {
        if let Some(v) = resp.result.as_mut() {
            mask_serials(v, &serials);
        }
        if let Some(e) = resp.error.as_mut() {
            for (s, id) in &serials {
                if e.message.contains(s.as_str()) {
                    e.message = e.message.replace(s.as_str(), id);
                }
            }
        }
    }
    // USB-702: everything an agent (a non-admin client) reads is sanitised here, whatever the
    // method: tool output, log lines in evidence, error messages
    if conn
        .principal
        .as_ref()
        .is_some_and(|p| !p.allows(Scope::Admin))
    {
        if let Some(v) = resp.result.as_mut() {
            sanitize_strings(v);
        }
        if let Some(e) = resp.error.as_mut() {
            e.message = tumr_diagnostics::sanitize(&e.message);
        }
    }
    crate::agent_api::audit(state, conn.principal.as_ref(), req, &resp);
    resp
}

/// OPT-133: whether a request may change something on an emulator. In doubt it does: only starting,
/// stopping and reading leave an emulator as it was.
fn may_change_device(req: &Request) -> bool {
    match req.method.as_str() {
        methods::DEVICE_BOOT
        | methods::DEVICE_STOP
        | methods::DEVICE_PREPARE
        | methods::SESSION_STOP
        | methods::SHUTDOWN
        | methods::HOME_SUMMARY
        | methods::HOME_ICON
        | methods::HOME_RENAME
        | methods::HOME_REMOVE
        | methods::HOME_DELETE
        | methods::APPROVALS_LIST => false,
        methods::SESSION_START => ["apk", "package"].iter().any(|k| !req.params[k].is_null()),
        m => !matches!(required_scope(m), None | Some(Scope::Observe)),
    }
}

/// See [`may_change_device`]: every emulator that runs counts as used from here on.
fn mark_used(state: &ApiState) {
    for e in state
        .emulators
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .values_mut()
    {
        e.mark_used();
    }
}

#[allow(clippy::too_many_lines)] // one flat match over all API methods
fn dispatch_checked(state: &ApiState, conn: &mut Connection, req: &Request) -> Response {
    if let Some(denied) = authorize(conn, req) {
        return denied;
    }
    if let Some(denied) = crate::agent_api::gate(state, conn.principal.as_ref(), req) {
        return denied;
    }
    // USB-702: an agent's screenshot / screen read of a phone is limited to the app under test
    // by the Core itself, not only by `tumr mcp` (an agent may talk to the API directly)
    let forced;
    let limited = conn
        .principal
        .as_ref()
        .is_some_and(|p| !p.allows(Scope::Admin));
    let req = match own_app_forced(req, limited) {
        Some(r) => {
            forced = r;
            &forced
        }
        None => req,
    };
    let id = req.id.clone();
    match req.method.as_str() {
        methods::ENV_SCAN => env_scan(state, id),
        methods::PROJECT_PLAN => with_params(id, &req.params, |id, p: ProjectPlanParams| {
            project_plan(state, id, &p)
        }),
        methods::SETTINGS_RUN_ON => {
            let saved = saved_run_on(state);
            let pc = tumr_device::pc::Pc::here();
            Response::ok(
                id,
                serde_json::json!({
                    "run_on": saved.unwrap_or_default().as_str(),
                    "chosen": saved.is_some(),
                    "mate": saved.is_some() && meta(state, "run_in_mate").as_deref() == Some("yes"),
                    // OPT-142
                    "phone_first": pc.better_with_a_phone(),
                    "memory_gb": pc.memory.div_ceil(1 << 30),
                }),
            )
        }
        methods::SETTINGS_SET_RUN_ON => {
            let v = req
                .params
                .get("run_on")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            match tumr_resolver::resolve::RunOn::parse(v) {
                None => Response::err(
                    Some(id),
                    RpcError::new(
                        codes::INVALID_PARAMS,
                        "run_on must be emulator, phone or both",
                    ),
                ),
                Some(r) => {
                    // MATE-135: any other choice ends "in TUMR Mate"
                    let mate =
                        req.params.get("mate").and_then(serde_json::Value::as_bool) == Some(true);
                    let db = state
                        .db
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let saved = db
                        .meta_set("run_on", r.as_str())
                        .and_then(|()| db.meta_set("run_in_mate", if mate { "yes" } else { "no" }));
                    match saved {
                        Ok(()) => Response::ok(
                            id,
                            serde_json::json!({ "run_on": r.as_str(), "mate": mate }),
                        ),
                        Err(e) => Response::err(
                            Some(id),
                            RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
                        ),
                    }
                }
            }
        }
        methods::SETTINGS_SET_BATTERY => {
            let mode = req.params.get("battery_mode").and_then(|v| v.as_str());
            let Some(mode) = mode.filter(|m| matches!(*m, "auto" | "off")) else {
                return Response::err(
                    Some(id),
                    RpcError::new(codes::INVALID_PARAMS, "battery_mode must be auto or off"),
                );
            };
            let saved = state
                .db
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .meta_set("battery_mode", mode);
            match saved {
                Ok(()) => Response::ok(id, serde_json::json!({ "battery_mode": mode })),
                Err(e) => Response::err(
                    Some(id),
                    RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
                ),
            }
        }
        methods::PROJECT_DETECT => with_params(id, &req.params, |id, p: ProjectPathParams| {
            crate::project_api::detect(state, id, &p)
        }),
        methods::PROJECT_TRUST => {
            let client = conn.principal.as_ref().map(|p| p.client_id.clone());
            with_params(id, &req.params, |id, p: TrustParams| {
                crate::project_api::trust(state, id, client.as_deref(), &p)
            })
        }
        methods::DEVICE_LIST => crate::device_api::list(state, id),
        methods::DEVICE_DOCTOR => crate::device_api::doctor(state, id),
        methods::DEVICE_LOGS
        | methods::DEVICE_LOGS_CLEAR
        | methods::DEVICE_LOGS_EXPORT
        | methods::DEVICE_LOGS_DELETE => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::DeviceLogsParams| {
                crate::device_api::logs(state, id, req.method.as_str(), &p)
            },
        ),
        methods::DEVICE_WAIT => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::SessionWaitParams| {
                crate::device_api::wait(state, id, p.since, p.timeout_ms)
            },
        ),
        methods::DEVICE_SELECT => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::SelectDeviceParams| {
                crate::device_api::select(state, id, p.id.as_deref())
            },
        ),
        methods::DEVICE_AUTHORIZE => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::AuthorizeParams| {
                crate::device_api::authorize(state, id, &p.id, p.timeout_s)
            },
        ),
        methods::DEVICE_CAPABILITIES => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::DeviceInfoParams| {
                crate::device_api::capabilities(state, id, &p.id)
            },
        ),
        methods::DEVICE_INFO => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::DeviceInfoParams| crate::device_api::info(state, id, &p.id),
        ),
        methods::DEVICE_SIZE_ADD => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::SizeAddParams| crate::device_api::size_add(state, id, p),
        ),
        methods::DEVICE_SIZE_REMOVE => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::SizeRemoveParams| {
                crate::device_api::size_remove(state, id, &p.name)
            },
        ),
        methods::DEVICE_PROFILES => {
            let params = if req.params.is_null() {
                serde_json::json!({})
            } else {
                req.params.clone()
            };
            with_params(id, &params, |id, p: ProfilesParams| {
                crate::device_api::profiles(state, id, &p)
            })
        }
        methods::DEVICE_PREPARE => with_params(id, &req.params, |id, p: CreateDeviceParams| {
            crate::device_api::prepare(state, id, &p)
        }),
        methods::DEVICE_CREATE => with_params(id, &req.params, |id, p: CreateDeviceParams| {
            crate::device_api::create(state, id, &p)
        }),
        methods::DEVICE_BOOT => with_params(id, &req.params, |id, p: BootDeviceParams| {
            crate::device_api::boot(state, id, &p)
        }),
        methods::DEVICE_STOP => with_params(id, &req.params, |id, p: DeviceRefParams| {
            crate::device_api::stop(state, id, &p)
        }),
        methods::DEVICE_SCREENSHOT => with_target(id, &req.params, |id, p: TargetParams| {
            crate::app_api::screenshot(state, id, &p)
        }),
        methods::DEVICE_UI => with_target(id, &req.params, |id, p: TargetParams| {
            crate::app_api::ui(state, id, &p)
        }),
        methods::DEVICE_INPUT => with_params(id, &req.params, |id, p: InputParams| {
            crate::app_api::input(state, id, &p)
        }),
        methods::DEVICE_FINGERPRINT => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::FingerprintParams| {
                crate::app_api::fingerprint(state, id, &p)
            },
        ),
        methods::DEVICE_AUTH_STATE => with_target(id, &req.params, |id, p: TargetParams| {
            crate::app_api::auth_state(state, id, &p)
        }),
        methods::DEVICE_POSTURE => with_params(id, &req.params, |id, p: PostureParams| {
            crate::fold_api::posture(state, id, &p)
        }),
        methods::APP_INSTALL => with_params(id, &req.params, |id, p: InstallAppParams| {
            crate::app_api::install(state, id, &p)
        }),
        methods::APP_LAUNCH => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::launch(state, id, &p)
        }),
        methods::APP_STOP => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::stop(state, id, &p)
        }),
        methods::APP_UNINSTALL => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::uninstall(state, id, &p)
        }),
        methods::APP_FORCE_STOP => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::force_stop(state, id, &p)
        }),
        methods::APP_RESTART => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::restart(state, id, &p)
        }),
        methods::APP_INFO => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::info(state, id, &p)
        }),
        methods::MATE_STATUS => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateStatusParams| crate::mate_api::status(state, id, &p),
        ),
        methods::MATE_CHECK => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateCheckParams| crate::mate_api::check(state, id, &p),
        ),
        methods::MATE_RELEASE => crate::mate_api::release_info(state, id),
        methods::MATE_REMOVE => with_params(id, &req.params, |id, p: AppParams| {
            crate::mate_updates::remove(state, id, &p)
        }),
        methods::MATE_UPDATES => crate::mate_updates::updates(state, id),
        methods::MATE_INSTALL => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateInstallParams| crate::mate_api::install(state, id, &p),
        ),
        methods::MATE_BUILD => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateBuildParams| crate::mate_build::build(state, id, &p),
        ),
        methods::MATE_SEND => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateSendParams| crate::mate_api::send(state, id, &p),
        ),
        methods::MATE_WIFI => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateWifiParams| crate::wifi_api::wifi(state, id, &p),
        ),
        methods::MATE_PAIR => crate::wifi_api::pair(state, id),
        methods::MATE_REMOVE_CUSTOM => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::RemoveComponentParams| {
                crate::manage_api::remove_custom_mate(state, id, &p.id)
            },
        ),
        methods::MATE_DEMO => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateDemoParams| crate::mate_demo::demo(state, id, &p),
        ),
        methods::MATE_LIST => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateListParams| crate::mate_full::list(state, id, &p),
        ),
        methods::MATE_CLEAN => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::MateCleanParams| crate::mate_full::clean(state, id, &p),
        ),
        methods::APP_PERMISSIONS => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::permissions(state, id, &p)
        }),
        methods::APP_PERF => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::perf(state, id, &p)
        }),
        methods::APP_CLEAR_DATA => with_params(id, &req.params, |id, p: AppParams| {
            crate::app_api::clear_data(state, id, &p)
        }),
        methods::SESSION_START => with_params(id, &req.params, |id, p: StartSessionParams| {
            crate::session_api::start(state, id, &p)
        }),
        methods::SESSION_STATUS => crate::session_api::status(state, id),
        methods::SESSION_WAIT => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::SessionWaitParams| crate::session_api::wait(state, id, p),
        ),
        methods::PROJECT_RUN => with_params(id, &req.params, |id, p: RunParams| {
            crate::run_api::run(state, id, &p)
        }),
        methods::PROJECT_RELOAD => with_target(id, &req.params, |id, p: ReloadParams| {
            crate::run_api::reload(state, id, &p)
        }),
        methods::PROJECT_STOP => crate::run_api::stop(state, id),
        methods::PROJECT_TEST => {
            with_params(id, &req.params, |id, p: tumr_api::methods::TestParams| {
                crate::test_api::test(state, id, &p)
            })
        }
        methods::PROJECT_BUILD => {
            with_params(id, &req.params, |id, p: tumr_api::methods::BuildParams| {
                crate::build_api::build(state, id, &p)
            })
        }
        methods::PROJECT_DEBUG_KEY => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::DebugKeyParams| crate::key_api::debug_key(state, id, &p),
        ),
        methods::PROJECT_SERVE => {
            with_params(id, &req.params, |id, p: tumr_api::methods::ServeParams| {
                crate::serve_api::serve(state, id, &p)
            })
        }
        methods::PROJECT_SERVE_STOP => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::ServeStopParams| crate::serve_api::stop(state, id, &p),
        ),
        methods::PREVIEW_OPEN => with_target(id, &req.params, |id, p: PreviewOpenParams| {
            crate::preview_api::open(state, id, &p)
        }),
        methods::PREVIEW_STATUS => crate::preview_api::status(state, id),
        methods::PREVIEW_SELFTEST => with_target(id, &req.params, |id, p: SelfTestParams| {
            crate::preview_api::selftest(state, id, &p)
        }),
        methods::DEVICE_ROTATE => with_target(id, &req.params, |id, p: RotateParams| {
            crate::preview_api::rotate(state, id, &p)
        }),
        methods::RUNTIME_DIGEST => with_target(id, &req.params, |id, p: DigestParams| {
            crate::agent_api::digest(state, id, &p)
        }),
        methods::AGENT_CHECK => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::AgentCheckParams| crate::agent_api::check(state, id, &p),
        ),
        methods::AGENT_NOTE => with_params(
            id,
            &req.params,
            |id, p: tumr_api::methods::AgentNoteParams| crate::agent_api::note(state, id, &p),
        ),
        methods::AGENT_LOOP => crate::agent_api::loop_get(state, id, &req.params),
        methods::AGENT_LOOP_SET => crate::agent_api::loop_set(state, id, &req.params),
        // the permission gate above asked the user already (needs_consent)
        methods::AGENT_LOOP_ASK => Response::ok(id, serde_json::json!({ "allowed": true })),
        methods::APPROVALS_LIST => crate::agent_api::approvals_list(state, id),
        methods::APPROVALS_DECIDE => with_params(id, &req.params, |id, p: DecideParams| {
            crate::agent_api::approvals_decide(state, id, &p)
        }),
        methods::AUDIT_LIST => with_target(id, &req.params, |id, p: AuditParams| {
            crate::agent_api::audit_list(state, id, &p)
        }),
        methods::AUTH_CLIENT_GRANTS => with_params(id, &req.params, |id, p: GrantsParams| {
            crate::agent_api::set_grants(state, id, &p)
        }),
        methods::DIAGNOSTICS_LIST => with_target(id, &req.params, |id, p: DiagnosticsParams| {
            crate::diag_api::list(state, id, &p)
        }),
        methods::DIAGNOSTICS_GET => with_params(id, &req.params, |id, p: DiagnosticGetParams| {
            crate::diag_api::get(state, id, &p)
        }),
        methods::DIAGNOSTICS_FLAG => with_params(id, &req.params, |id, p: DiagnosticGetParams| {
            crate::diag_api::flag(state, id, &p)
        }),
        methods::HOME_SUMMARY => crate::home_api::summary(state, id),
        methods::HOME_ICON => crate::home_api::icon(state, id, &req.params),
        methods::HOME_RENAME => crate::home_api::rename(state, id, &req.params),
        methods::HOME_REMOVE => crate::home_api::remove(state, id, &req.params),
        methods::HOME_DELETE => crate::home_api::delete(state, id, &req.params),
        methods::LOGS_TAIL => with_target(id, &req.params, |id, p: LogsParams| {
            crate::diag_api::logs(state, id, &p)
        }),
        methods::PROJECT_STATUS => with_target(id, &req.params, |id, p: RunStatusParams| {
            crate::run_api::status(state, id, &p)
        }),
        methods::ADAPTER_CHECK => with_params(id, &req.params, |id, p: AdapterCheckParams| {
            crate::run_api::check(state, id, &p)
        }),
        methods::SESSION_STOP => crate::session_api::stop(state, id),
        methods::COMPONENTS_LIST => {
            crate::manage_api::list(state, id, req.params["sizes"] != false)
        }
        methods::COMPONENTS_REMOVE => {
            with_params(id, &req.params, |id, p: RemoveComponentParams| {
                crate::manage_api::remove(state, id, &p)
            })
        }
        methods::COMPONENTS_REPAIR => crate::manage_api::repair(state, id),
        methods::COMPONENTS_CLEAN => {
            crate::manage_api::clean(state, id, req.params["leftovers"] == true)
        }
        methods::ADMIN_RUN => {
            let client = conn.principal.as_ref().map(|p| p.client_id.clone());
            with_params(id, &req.params, |id, p: AdminRunParams| {
                crate::manage_api::admin_run(state, id, client.as_deref(), &p)
            })
        }
        methods::INSTALL_PREPARE => with_params(id, &req.params, |id, p: ProjectPlanParams| {
            crate::install_api::prepare(state, id, &p)
        }),
        methods::INSTALL_ACCEPT_LICENCE => {
            let client = conn.principal.as_ref().map(|p| p.client_id.clone());
            with_params(id, &req.params, |id, p: AcceptLicenceParams| {
                crate::install_api::accept_licence(state, id, client.as_deref(), &p)
            })
        }
        methods::INSTALL_START => with_params(id, &req.params, |id, p: ProjectPlanParams| {
            crate::install_api::start(state, id, &p)
        }),
        methods::INSTALL_STATUS => {
            let params = if req.params.is_null() {
                serde_json::json!({})
            } else {
                req.params.clone()
            };
            with_params(id, &params, |id, p: JobParams| {
                crate::install_api::status(state, id, &p)
            })
        }
        methods::INSTALL_CANCEL => with_params(id, &req.params, |id, p: JobParams| {
            crate::install_api::cancel(state, id, &p)
        }),
        methods::PROJECT_CREATE_FRAMEWORKS => crate::create_api::frameworks(id),
        methods::PROJECT_CREATE_CHECK => {
            with_params(id, &req.params, |id, p: tumr_create::CreateRequest| {
                crate::create_api::check(id, &p)
            })
        }
        methods::PROJECT_CREATE_START => {
            let client = conn.principal.as_ref().map(|p| p.client_id.clone());
            with_params(id, &req.params, |id, p: tumr_create::CreateRequest| {
                crate::create_api::start(state, id, client.as_deref(), &p)
            })
        }
        methods::PROJECT_CREATE_STATUS => {
            let params = if req.params.is_null() {
                serde_json::json!({})
            } else {
                req.params.clone()
            };
            with_params(id, &params, |id, p: JobParams| {
                crate::create_api::status(state, id, &p)
            })
        }
        methods::PROJECT_CREATE_CANCEL => {
            let params = if req.params.is_null() {
                serde_json::json!({})
            } else {
                req.params.clone()
            };
            with_params(id, &params, |id, p: JobParams| {
                crate::create_api::cancel(state, id, &p)
            })
        }
        methods::PING => ok(id, &Pong { pong: true }),
        methods::AUTH_LOGIN => login(state, conn, id, &req.params),
        methods::INFO => ok(
            id,
            &CoreInfo {
                version: crate::VERSION.to_string(),
                api_version: API_VERSION,
                pid: std::process::id(),
                uptime_s: state.started.elapsed().as_secs(),
                data_root: state.data_root.display().to_string(),
                toolchains_root: state.toolchains.display().to_string(),
                load: state.load.parts(),
                on_battery: tumr_device::pc::on_battery(),
                battery_mode: if battery_mode(state) { "auto" } else { "off" }.into(),
            },
        ),
        methods::DOCTOR => {
            let db = state
                .db
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            ok(
                id,
                &crate::doctor::run_checks(&state.data_root, &state.toolchains, Some(&db)),
            )
        }
        methods::SHUTDOWN => {
            tracing::info!(client = ?conn.principal.as_ref().map(|p| &p.client_id), "shutdown requested through the API");
            state.shutdown_requested.notify_one();
            ok(id, &ShutdownAccepted { stopping: true })
        }
        methods::AUTH_CLIENT_CREATE => with_params(id, &req.params, |id, p: CreateClientParams| {
            create_client(state, id, &p)
        }),
        methods::AUTH_CLIENT_LIST => {
            let list: Vec<ClientInfo> = lock(state)
                .list_clients()
                .into_iter()
                .map(|c| ClientInfo {
                    id: c.id,
                    name: c.name,
                    scopes: scope_names(&c.scopes),
                    created_unix: c.created_unix,
                    grants: c.grants,
                })
                .collect();
            ok(id, &list)
        }
        methods::AUTH_CLIENT_REVOKE => with_params(id, &req.params, |id, p: RevokeClientParams| {
            match lock(state).revoke_client(&p.id) {
                Ok(revoked) => {
                    tracing::info!(client = %p.id, revoked, "client revoked");
                    ok(id, &RevokeClientResult { revoked })
                }
                Err(e) => internal(id, &e),
            }
        }),
        other => Response::err(
            Some(id),
            RpcError::new(codes::METHOD_NOT_FOUND, format!("unknown method '{other}'")),
        ),
    }
}

fn env_scan(state: &ApiState, id: Id) -> Response {
    match scan_and_store(state) {
        Ok(mut report) => {
            // HW-06: the emulator's graphics mode belongs to the profile; the Core knows it
            report.capabilities.emulator_graphics = crate::gpu_mode::graphics(state);
            report.capabilities.render_checks = crate::render_log::read(&state.data_root);
            ok(id, &report)
        }
        Err(e) => internal(id, &e),
    }
}

pub(crate) fn scan_and_store(state: &ApiState) -> Result<tumr_env::EnvReport, serde_json::Error> {
    let report = tumr_env::scan_system(state.toolchains.clone());
    tracing::info!(
        duration_ms = report.duration_ms,
        probes = ?report.probes,
        jdks = report.jdks.len(),
        sdks = report.android_sdks.len(),
        tools = report.tools.len(),
        conflicts = report.conflicts.len(),
        "environment scan finished"
    );
    let json = serde_json::to_string(&report)?;
    let db = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    #[allow(clippy::cast_possible_wrap)]
    if let Err(e) = db.record_env_scan(report.scanned_unix as i64, &json) {
        tracing::warn!(error = %e, "cannot store environment scan");
    }
    drop(db);
    Ok(report)
}

/// RES-003…005: read the project, resolve versions, build the install plan (read-only).
/// Uses the stored scan unless `rescan` is set, no scan exists, or an install changed the
/// machine since.
pub(crate) fn build_plan(
    state: &ApiState,
    p: &ProjectPlanParams,
) -> Result<
    (
        tumr_resolver::project::ProjectFacts,
        tumr_resolver::plan::Plan,
    ),
    RpcError,
> {
    let root = std::path::Path::new(&p.path);
    // CRT-A: a project that does not exist yet (TUMR Create) is planned from its framework
    let new_framework = match p.framework.as_deref() {
        Some(id) => Some(tumr_create::Framework::parse(id).ok_or_else(|| {
            RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                    "unknown framework '{id}'; known: expo, react-native, flutter, kotlin, java"
                ),
            )
        })?),
        None => None,
    };
    if new_framework.is_none() {
        crate::project_api::check_dir(&p.path)?;
    } else if !root.is_absolute() {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("'{}' is not a full path", p.path),
        ));
    }
    let pack = tumr_resolver::pack::Pack::bundled()
        .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e.to_string()))?;
    let needs_rescan = state
        .scan_stale
        .swap(false, std::sync::atomic::Ordering::Relaxed);
    let stored = if p.rescan || needs_rescan {
        None
    } else {
        let db = state
            .db
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        // a scan older than the newest managed install misses it (also after a Core restart,
        // which forgets `scan_stale`)
        let newest_install = db
            .components(None)
            .ok()
            .and_then(|c| c.iter().map(|x| x.installed_unix).max())
            .unwrap_or(0);
        db.latest_env_scan()
            .ok()
            .flatten()
            .filter(|(at, _)| *at >= newest_install)
            .and_then(|(_, json)| serde_json::from_str::<tumr_env::EnvReport>(&json).ok())
            .filter(|r| r.tumr == env!("CARGO_PKG_VERSION"))
            // a tool that was removed since stayed in every plan: "not installed", and
            // `tumr install` had nothing to do
            .filter(|r| {
                let there = |p: &str| std::path::Path::new(p).exists();
                r.tools.iter().all(|t| there(&t.path)) && r.jdks.iter().all(|j| there(&j.home))
            })
    };
    let env = match stored {
        Some(env) => env,
        None => scan_and_store(state)
            .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e.to_string()))?,
    };
    let mut facts = match new_framework {
        Some(f) => tumr_resolver::project::new_project_facts(f.detected_as(), &p.path),
        None => tumr_resolver::project::read(root),
    };
    // MATE-144: another version than the project pins would not open in Mate either
    if p.mate_flutter && facts.flutter_pinned.is_none() {
        facts.flutter_pinned = Some(tumr_installer::catalog::MATE_FLUTTER.into());
    }
    // `flutter.*` values come from the installed Flutter SDK (NDK, SDK levels)
    if let Some(f) = env.tools.iter().find(|t| t.name == "flutter") {
        let bin = std::path::Path::new(&f.path);
        // the tool path is `<root>\bin\flutter(.bat)` or the root itself
        let froot = if bin.is_file() {
            bin.parent().and_then(std::path::Path::parent)
        } else {
            Some(bin)
        };
        if let Some(froot) = froot {
            tumr_resolver::project::apply_flutter_defaults(&mut facts, root, froot);
        }
    }
    let mut resolution = tumr_resolver::resolve::resolve(&facts, &pack);
    tumr_resolver::resolve::for_target(&mut resolution, run_on(state, p.target.as_deref()));
    // RES-010: shown with the plan; only after resolving, which treats the pack's value and the
    // project's own differently
    if let Some(rule) = tumr_resolver::resolve::agp_from_pack(&facts, &pack) {
        let agp = Some(rule.agp.clone());
        if let Some(a) = facts.android.as_mut() {
            a.agp = agp;
        }
    }
    let managed_sdk = state.toolchains.join("android-sdk").display().to_string();
    let plan = tumr_resolver::plan::build(&p.path, &resolution, &env, &pack, &managed_sdk);
    tracing::info!(
        framework = ?facts.framework,
        items = plan.items.len(),
        conflicts = plan.conflicts.len(),
        "project plan built"
    );
    if new_framework.is_none() {
        crate::project_parts::note(&state.data_root, &plan, tumr_installer::now_unix());
    }
    Ok((facts, plan))
}

fn meta(state: &ApiState, key: &str) -> Option<String> {
    let db = state
        .db
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    db.meta_get(key).ok().flatten()
}

/// OPT-144: on unless the user turned it off.
pub(crate) fn battery_mode(state: &ApiState) -> bool {
    meta(state, "battery_mode").as_deref() != Some("off")
}

/// OPT-9: the user's saved "run on" choice, if they made one.
fn saved_run_on(state: &ApiState) -> Option<tumr_resolver::resolve::RunOn> {
    meta(state, "run_on").and_then(|v| tumr_resolver::resolve::RunOn::parse(&v))
}

/// OPT-9: the target a plan is built for: the request's `target`, else the saved choice, else
/// the emulator.
fn run_on(state: &ApiState, requested: Option<&str>) -> tumr_resolver::resolve::RunOn {
    requested
        .and_then(tumr_resolver::resolve::RunOn::parse)
        .or_else(|| saved_run_on(state))
        .unwrap_or_default()
}

fn project_plan(state: &ApiState, id: Id, p: &ProjectPlanParams) -> Response {
    match build_plan(state, p) {
        Ok((facts, plan)) => ok(id, &serde_json::json!({ "project": facts, "plan": plan })),
        Err(e) => Response::err(Some(id), e),
    }
}

fn login(state: &ApiState, conn: &mut Connection, id: Id, params: &Value) -> Response {
    with_params(id, params, |id, p: LoginParams| {
        let Some(principal) = lock(state).verify(&p.token) else {
            tracing::warn!("API login with an invalid token");
            conn.principal = None;
            return Response::err(
                Some(id),
                RpcError::new(codes::UNAUTHENTICATED, "invalid token"),
            );
        };
        tracing::info!(client = %principal.client_id, "API client logged in");
        let result = LoginResult {
            client_id: principal.client_id.clone(),
            name: principal.name.clone(),
            scopes: scope_names(&principal.scopes),
        };
        conn.principal = Some(principal);
        ok(id, &result)
    })
}

fn create_client(state: &ApiState, id: Id, p: &CreateClientParams) -> Response {
    let mut scopes = Vec::new();
    for s in &p.scopes {
        match Scope::parse(s) {
            Some(scope) => scopes.push(scope),
            None => {
                return Response::err(
                    Some(id),
                    RpcError::new(codes::INVALID_PARAMS, format!("unknown scope '{s}'")),
                )
            }
        }
    }
    if p.name.trim().is_empty() || scopes.is_empty() {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                "name and at least one scope are required",
            ),
        );
    }
    match lock(state).create_client(p.name.trim(), &scopes) {
        Ok((client_id, token)) => {
            tracing::info!(client = %client_id, name = %p.name, ?scopes, "client created");
            ok(
                id,
                &CreateClientResult {
                    id: client_id,
                    token,
                    scopes: scope_names(&scopes),
                },
            )
        }
        Err(e) => internal(id, &e),
    }
}

fn scope_names(scopes: &[Scope]) -> Vec<String> {
    scopes
        .iter()
        .map(|s| match s {
            Scope::Observe => methods::scopes::OBSERVE,
            Scope::Interact => methods::scopes::INTERACT,
            Scope::Control => methods::scopes::CONTROL,
            Scope::Admin => methods::scopes::ADMIN,
        })
        .map(String::from)
        .collect()
}

fn lock(state: &ApiState) -> std::sync::MutexGuard<'_, AuthStore> {
    state
        .auth
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Like [`with_params`], but a missing / null params object means "all defaults".
fn with_target<P: DeserializeOwned>(
    id: Id,
    params: &Value,
    f: impl FnOnce(Id, P) -> Response,
) -> Response {
    if params.is_null() {
        with_params(id, &serde_json::json!({}), f)
    } else {
        with_params(id, params, f)
    }
}

fn with_params<P: DeserializeOwned>(
    id: Id,
    params: &Value,
    f: impl FnOnce(Id, P) -> Response,
) -> Response {
    match serde_json::from_value::<P>(params.clone()) {
        Ok(p) => f(id, p),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(codes::INVALID_PARAMS, format!("invalid params: {e}")),
        ),
    }
}

pub(crate) fn internal(id: Id, e: &dyn std::fmt::Display) -> Response {
    Response::err(
        Some(id),
        RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
    )
}

pub(crate) fn ok(id: Id, value: &impl serde::Serialize) -> Response {
    match serde_json::to_value(value) {
        Ok(v) => Response::ok(id, v),
        Err(e) => internal(id, &e),
    }
}

fn encode(resp: &Response) -> Vec<u8> {
    serde_json::to_vec(resp).unwrap_or_else(|_| {
        br#"{"jsonrpc":"2.0","id":null,"error":{"code":-32603,"message":"encoding failed"}}"#
            .to_vec()
    })
}

async fn serve_connection(pipe: NamedPipeServer, state: Arc<ApiState>) {
    let (r, mut w) = tokio::io::split(pipe);
    let mut reader = BufReader::new(r);
    let mut conn = Connection::default();
    loop {
        let frame = match read_frame(&mut reader, MAX_MESSAGE_BYTES).await {
            Ok(f) => f,
            Err(e) => {
                tracing::debug!(error = %e, "API connection read error");
                return;
            }
        };
        let response = match frame {
            ReadFrame::Closed => return,
            ReadFrame::TooLarge => {
                let resp = Response::err(
                    None,
                    RpcError::new(
                        codes::MESSAGE_TOO_LARGE,
                        format!("message exceeds {MAX_MESSAGE_BYTES} bytes"),
                    ),
                );
                let _ = write_frame(&mut w, &encode(&resp)).await;
                tracing::warn!("API message too large; connection closed");
                return;
            }
            ReadFrame::Message(m) => match parse_request(&m) {
                Ok(req) if !is_quick(&req.method) => {
                    // May wait or run tools: keep it off the async worker threads.
                    let st = state.clone();
                    let mut c = Connection {
                        principal: conn.principal.clone(),
                    };
                    tokio::task::spawn_blocking(move || dispatch(&st, &mut c, &req))
                        .await
                        .unwrap_or_else(|e| {
                            Response::err(None, RpcError::new(codes::INTERNAL_ERROR, e.to_string()))
                        })
                }
                Ok(req) => {
                    tracing::debug!(method = %req.method, "API request");
                    dispatch(&state, &mut conn, &req)
                }
                Err(err_resp) => *err_resp,
            },
        };
        if write_frame(&mut w, &encode(&response)).await.is_err() {
            return;
        }
    }
}

/// Accepts connections until `stop` changes to `true`.
///
/// The first pipe instance is created by the caller (so creation errors surface before the
/// Core reports "started"); further instances are created here as clients connect.
pub async fn serve(
    pipe_name: String,
    first: NamedPipeServer,
    state: Arc<ApiState>,
    mut stop: watch::Receiver<bool>,
) {
    let mut server = first;
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            res = server.connect() => {
                if let Err(e) = res {
                    tracing::warn!(error = %e, "API accept failed");
                    continue;
                }
                let next = match tumr_platform::secure_pipe::create_user_only_server(&pipe_name, false) {
                    Ok(n) => n,
                    Err(e) => {
                        tracing::error!(error = %e, "cannot create next API pipe instance; API stopped");
                        tokio::spawn(serve_connection(server, state.clone()));
                        break;
                    }
                };
                let connected = std::mem::replace(&mut server, next);
                tokio::spawn(serve_connection(connected, state.clone()));
            }
        }
    }
    tracing::info!("API server stopped");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TempRoot;
    use serde_json::json;

    /// USB-702: answers to agents are masked everywhere but in file paths they must open.
    #[test]
    fn agent_answers_are_sanitised_except_paths() {
        let mut v = serde_json::json!({
            "events": [{ "line": "token=abcdefgh123 mail someone@example.com" }],
            "path": "C:/Users/alex/shot.png",
            "evidence": "Location[fused 12.971599,77.594566]",
        });
        sanitize_strings(&mut v);
        let t = v.to_string();
        assert!(
            !t.contains("abcdefgh123") && !t.contains("someone@example.com"),
            "{t}"
        );
        assert!(!t.contains("12.971599"), "{t}");
        assert_eq!(v["path"], "C:/Users/alex/shot.png");
    }

    /// USB-701: a serial quoted by adb never reaches a client.
    #[test]
    fn phone_serials_are_replaced_by_ids() {
        let serials = vec![("ZX1G22ABCD".to_string(), "d-0123456789ab".to_string())];
        let mut v = serde_json::json!({ "error": "adb.exe: device 'ZX1G22ABCD' not found", "list": ["ZX1G22ABCD"] });
        mask_serials(&mut v, &serials);
        assert!(!v.to_string().contains("ZX1G22ABCD"), "{v}");
        assert!(v.to_string().contains("d-0123456789ab"));
    }

    /// OPT-133: only what surely leaves the emulator alone lets its next stop go without a save.
    #[test]
    fn what_uses_an_emulator() {
        let uses = |m: &str, p: Value| {
            may_change_device(&Request {
                jsonrpc: "2.0".into(),
                id: Id::Num(1),
                method: m.into(),
                params: p,
            })
        };
        for m in [
            methods::PROJECT_RUN,
            methods::APP_INSTALL,
            methods::DEVICE_INPUT,
            methods::PREVIEW_OPEN,
            methods::DEVICE_ROTATE,
            methods::MATE_INSTALL,
            "some.new_method",
        ] {
            assert!(uses(m, Value::Null), "{m}");
        }
        for m in [
            methods::DEVICE_BOOT,
            methods::DEVICE_STOP,
            methods::DEVICE_LIST,
        ] {
            assert!(!uses(m, Value::Null), "{m}");
        }
        assert!(!uses(
            methods::SESSION_START,
            json!({ "profile": "standard", "apk": null })
        ));
        assert!(uses(methods::SESSION_START, json!({ "apk": "C:/x.apk" })));
    }

    /// USB-702: a method nobody gave a scope needs admin (fail closed).
    #[test]
    fn unknown_methods_need_admin() {
        assert_eq!(required_scope("some.new_method"), Some(Scope::Admin));
        assert_eq!(required_scope(methods::INFO), Some(Scope::Observe));
        assert_eq!(required_scope(methods::PING), None);
    }

    /// TB-21: an agent (no admin rights) cannot switch the phone check off, for reads and input;
    /// a person (admin) keeps what they asked for; other methods are untouched.
    #[test]
    fn own_app_check_forced_for_agents() {
        let req = |m: &str, p: Value| Request {
            jsonrpc: "2.0".into(),
            id: Id::Num(1),
            method: m.into(),
            params: p,
        };
        for m in [
            methods::DEVICE_SCREENSHOT,
            methods::DEVICE_UI,
            methods::DEVICE_INPUT,
        ] {
            let r = own_app_forced(&req(m, serde_json::json!({ "any_app": true })), true).unwrap();
            assert_eq!(r.params["own_app_only"], true, "{m}");
            assert_eq!(r.params["any_app"], false, "{m}");
            assert!(
                own_app_forced(&req(m, serde_json::json!({ "any_app": true })), false).is_none()
            );
        }
        assert!(own_app_forced(&req(methods::DEVICE_LIST, Value::Null), true).is_none());
    }

    /// USB-601/602: what an agent's MCP tools need. Observe-only agents read devices, logs and
    /// permissions but cannot select a device, start, stop or delete anything.
    #[test]
    fn agent_device_tools_scopes() {
        for m in [
            methods::DEVICE_LIST,
            methods::DEVICE_INFO,
            methods::DEVICE_CAPABILITIES,
            methods::DEVICE_LOGS,
            methods::PROJECT_STATUS,
            methods::APP_PERF,
            methods::MATE_STATUS,
            methods::MATE_CHECK,
            methods::APP_PERMISSIONS,
            methods::DEVICE_SCREENSHOT,
        ] {
            assert_eq!(required_scope(m), Some(Scope::Observe), "{m}");
        }
        for m in [
            methods::DEVICE_SELECT,
            methods::APP_LAUNCH,
            methods::APP_RESTART,
            methods::APP_CLEAR_DATA,
            methods::APP_UNINSTALL,
            methods::PROJECT_RUN,
            methods::PROJECT_TEST,
            methods::PROJECT_STOP,
            methods::PROJECT_SERVE,
            methods::PROJECT_SERVE_STOP,
            methods::PROJECT_RELOAD,
            methods::DEVICE_LOGS_DELETE,
        ] {
            assert_eq!(required_scope(m), Some(Scope::Control), "{m}");
        }
    }

    #[test]
    fn install_methods_need_admin_except_status() {
        for m in [
            methods::COMPONENTS_REMOVE,
            methods::COMPONENTS_REPAIR,
            methods::COMPONENTS_CLEAN,
            methods::ADMIN_RUN,
            methods::INSTALL_PREPARE,
            methods::INSTALL_ACCEPT_LICENCE,
            methods::INSTALL_START,
            methods::INSTALL_CANCEL,
        ] {
            assert_eq!(required_scope(m), Some(Scope::Admin), "{m}");
        }
        assert_eq!(
            required_scope(methods::INSTALL_STATUS),
            Some(Scope::Observe)
        );
        // OPT-109: whatever is not known to be quick stays off the async workers
        assert!(!is_quick("some.new_method"));
        for m in [
            methods::PROJECT_DETECT,
            methods::COMPONENTS_CLEAN,
            methods::DOCTOR,
            methods::DEVICE_CREATE,
            methods::DEVICE_PROFILES,
            methods::PROJECT_CREATE_CHECK,
            methods::INSTALL_PREPARE,
            methods::INSTALL_START,
            methods::COMPONENTS_LIST,
            methods::ADMIN_RUN,
            methods::DEVICE_LIST,
            methods::DEVICE_INFO,
            methods::DEVICE_CAPABILITIES,
            methods::DEVICE_WAIT,
            methods::DEVICE_DOCTOR,
            methods::DEVICE_AUTHORIZE,
            methods::DEVICE_BOOT,
            methods::DEVICE_STOP,
            methods::DEVICE_SCREENSHOT,
            methods::DEVICE_UI,
            methods::APP_INSTALL,
            methods::SESSION_START,
            methods::SESSION_STATUS,
        ] {
            assert!(
                !is_quick(m),
                "{m} runs tools or waits on the user: blocking thread"
            );
        }
    }

    #[test]
    fn session_wait_wakes_on_change_and_times_out() {
        // SES-002: a waiter returns as soon as the session is published, not on a poll
        let tmp = TempRoot::new("session-wait");
        let s = Arc::new(state(&tmp));
        let first = crate::session_api::wait(
            &s,
            Id::Num(1),
            tumr_api::methods::SessionWaitParams {
                since: 0,
                timeout_ms: 0,
            },
        );
        let v0 = first.result.as_ref().unwrap()["version"].as_u64().unwrap();
        let s2 = s.clone();
        let waiter = std::thread::spawn(move || {
            let t = std::time::Instant::now();
            let r = crate::session_api::wait(
                &s2,
                Id::Num(2),
                tumr_api::methods::SessionWaitParams {
                    since: v0,
                    timeout_ms: 20_000,
                },
            );
            (r, t.elapsed())
        });
        std::thread::sleep(std::time::Duration::from_millis(300));
        crate::session_api::publish(&s, None);
        let (r, took) = waiter.join().unwrap();
        let r = r.result.unwrap();
        assert_eq!(r["changed"], true);
        assert!(r["version"].as_u64().unwrap() > v0);
        assert!(
            took < std::time::Duration::from_secs(5),
            "woken, not timed out: {took:?}"
        );
        // nothing changes → answers at the timeout with changed = false
        let v1 = r["version"].as_u64().unwrap();
        let t = std::time::Instant::now();
        let r = crate::session_api::wait(
            &s,
            Id::Num(3),
            tumr_api::methods::SessionWaitParams {
                since: v1,
                timeout_ms: 400,
            },
        );
        assert_eq!(r.result.unwrap()["changed"], false);
        assert!(t.elapsed() >= std::time::Duration::from_millis(390));
    }

    fn state(tmp: &TempRoot) -> ApiState {
        let auth = AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        ApiState::new(tmp.path().to_path_buf(), auth, db)
    }

    fn call(
        s: &ApiState,
        c: &mut Connection,
        method: &str,
        params: Value,
    ) -> Result<Value, RpcError> {
        dispatch(s, c, &Request::new(1, method, params)).into_result()
    }

    #[test]
    #[allow(clippy::many_single_char_names)]
    #[allow(clippy::too_many_lines)] // one agent session from login to audit
    fn agent_calls_are_gated_audited_and_digested() {
        let tmp = TempRoot::new("api-agent");
        let s = state(&tmp);
        let mut admin = Connection::default();
        call(
            &s,
            &mut admin,
            methods::AUTH_LOGIN,
            json!({"token": "tumr_admin"}),
        )
        .unwrap();
        let created = call(
            &s,
            &mut admin,
            methods::AUTH_CLIENT_CREATE,
            json!({"name": "claude-code", "scopes": ["observe", "control"]}),
        )
        .unwrap();
        let (cid, token) = (
            created["id"].as_str().unwrap().to_string(),
            created["token"].as_str().unwrap().to_string(),
        );
        let mut agent = Connection::default();
        call(&s, &mut agent, methods::AUTH_LOGIN, json!({"token": token})).unwrap();
        // the digest is small and works with nothing running
        let d = call(&s, &mut agent, methods::RUNTIME_DIGEST, json!({})).unwrap();
        assert!(d.to_string().len() <= 1024, "{d}");
        assert_eq!(d["hint"], "nothing runs: use run_project");
        // admin-only agent methods are refused
        assert_eq!(
            call(&s, &mut agent, methods::APPROVALS_LIST, Value::Null)
                .unwrap_err()
                .code,
            codes::FORBIDDEN
        );
        // running an ungranted folder waits for the user; the admin denies it
        let req = Request::new(7, methods::PROJECT_RUN, json!({"path": "C:/nowhere/app"}));
        let p = agent.principal.clone();
        std::thread::scope(|sc| {
            let st = &s;
            let h = sc.spawn(move || {
                crate::agent_api::gate_with(st, p.as_ref(), &req, std::time::Duration::from_secs(5))
            });
            let id = loop {
                let l = call(&s, &mut admin, methods::APPROVALS_LIST, Value::Null).unwrap();
                if let Some(id) = l["pending"][0]["id"].as_str() {
                    assert_eq!(l["pending"][0]["action"], "run project");
                    break id.to_string();
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            };
            call(
                &s,
                &mut admin,
                methods::APPROVALS_DECIDE,
                json!({"id": id, "decision": "deny"}),
            )
            .unwrap();
            let denied = h.join().unwrap().expect("denied");
            assert_eq!(denied.into_result().unwrap_err().code, codes::FORBIDDEN);
        });
        // USB-702: reading an untrusted, ungranted folder's project files times out waiting for
        // the user; a folder the user trusted is read without asking
        let req = Request::new(
            9,
            methods::PROJECT_DETECT,
            json!({"path": "C:/elsewhere/app"}),
        );
        assert!(crate::agent_api::gate_with(
            &s,
            agent.principal.as_ref(),
            &req,
            std::time::Duration::from_millis(50)
        )
        .is_some());
        let trusted = tmp.path().join("trusted-app");
        std::fs::create_dir_all(&trusted).unwrap();
        let tp = trusted.to_string_lossy().to_string();
        call(&s, &mut admin, methods::PROJECT_TRUST, json!({"path": tp})).unwrap();
        let req = Request::new(10, methods::PROJECT_DETECT, json!({"path": tp}));
        assert!(crate::agent_api::gate_with(
            &s,
            agent.principal.as_ref(),
            &req,
            std::time::Duration::from_millis(50)
        )
        .is_none());
        // a grant lets it through without asking
        call(
            &s,
            &mut admin,
            methods::AUTH_CLIENT_GRANTS,
            json!({"id": cid, "grants": ["project:C:/nowhere", "device:switch"]}),
        )
        .unwrap();
        let req = Request::new(8, methods::PROJECT_RUN, json!({"path": "C:/nowhere/app"}));
        assert!(crate::agent_api::gate_with(
            &s,
            agent.principal.as_ref(),
            &req,
            std::time::Duration::from_millis(10)
        )
        .is_none());
        // admin calls are never gated nor audited; the agent's are audited
        let audit = call(&s, &mut admin, methods::AUDIT_LIST, json!({"client": cid})).unwrap();
        let actions: Vec<&str> = audit["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["action"].as_str().unwrap())
            .collect();
        assert!(
            actions.contains(&methods::RUNTIME_DIGEST)
                && actions.contains(&methods::APPROVALS_LIST),
            "{actions:?}"
        );
        assert!(
            audit["entries"].to_string().contains("error"),
            "outcome recorded"
        );
        assert!(
            !audit["entries"].to_string().contains(&token),
            "tokens are never logged"
        );
    }

    #[test]
    fn only_ping_and_login_work_without_login() {
        let tmp = TempRoot::new("api-unauth");
        let s = state(&tmp);
        let mut c = Connection::default();
        assert_eq!(
            call(&s, &mut c, methods::PING, Value::Null).unwrap(),
            json!({"pong": true})
        );
        for m in [
            methods::INFO,
            methods::DOCTOR,
            methods::SHUTDOWN,
            methods::AUTH_CLIENT_LIST,
            "no.such",
        ] {
            assert_eq!(
                call(&s, &mut c, m, Value::Null).unwrap_err().code,
                codes::UNAUTHENTICATED,
                "{m}"
            );
        }
    }

    #[test]
    fn wrong_token_is_rejected_and_admin_token_unlocks_everything() {
        let tmp = TempRoot::new("api-login");
        let s = state(&tmp);
        let mut c = Connection::default();
        let e = call(
            &s,
            &mut c,
            methods::AUTH_LOGIN,
            json!({"token": "tumr_bad"}),
        )
        .unwrap_err();
        assert_eq!(e.code, codes::UNAUTHENTICATED);
        let r: LoginResult = serde_json::from_value(
            call(
                &s,
                &mut c,
                methods::AUTH_LOGIN,
                json!({"token": "tumr_admin"}),
            )
            .unwrap(),
        )
        .unwrap();
        assert!(r.scopes.contains(&"admin".to_string()));
        let info: CoreInfo =
            serde_json::from_value(call(&s, &mut c, methods::INFO, Value::Null).unwrap()).unwrap();
        assert_eq!(info.api_version, API_VERSION);
        assert_eq!(
            call(&s, &mut c, "no.such", Value::Null).unwrap_err().code,
            codes::METHOD_NOT_FOUND
        );
    }

    #[test]
    fn scoped_client_is_limited() {
        let tmp = TempRoot::new("api-scopes");
        let s = state(&tmp);
        let mut admin = Connection::default();
        call(
            &s,
            &mut admin,
            methods::AUTH_LOGIN,
            json!({"token": "tumr_admin"}),
        )
        .unwrap();
        let created: CreateClientResult = serde_json::from_value(
            call(
                &s,
                &mut admin,
                methods::AUTH_CLIENT_CREATE,
                json!({"name": "agent", "scopes": ["observe"]}),
            )
            .unwrap(),
        )
        .unwrap();

        let mut agent = Connection::default();
        call(
            &s,
            &mut agent,
            methods::AUTH_LOGIN,
            json!({"token": created.token}),
        )
        .unwrap();
        assert!(call(&s, &mut agent, methods::INFO, Value::Null).is_ok());
        assert_eq!(
            call(&s, &mut agent, methods::SHUTDOWN, Value::Null)
                .unwrap_err()
                .code,
            codes::FORBIDDEN
        );
        assert_eq!(
            call(&s, &mut agent, methods::AUTH_CLIENT_LIST, Value::Null)
                .unwrap_err()
                .code,
            codes::FORBIDDEN
        );

        let list: Vec<ClientInfo> = serde_json::from_value(
            call(&s, &mut admin, methods::AUTH_CLIENT_LIST, Value::Null).unwrap(),
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].scopes, vec!["observe"]);

        call(
            &s,
            &mut admin,
            methods::AUTH_CLIENT_REVOKE,
            json!({"id": created.id}),
        )
        .unwrap();
        let mut again = Connection::default();
        assert_eq!(
            call(
                &s,
                &mut again,
                methods::AUTH_LOGIN,
                json!({"token": created.token})
            )
            .unwrap_err()
            .code,
            codes::UNAUTHENTICATED
        );
    }

    #[test]
    fn create_client_validates_input() {
        let tmp = TempRoot::new("api-validate");
        let s = state(&tmp);
        let mut admin = Connection::default();
        call(
            &s,
            &mut admin,
            methods::AUTH_LOGIN,
            json!({"token": "tumr_admin"}),
        )
        .unwrap();
        for params in [
            json!({"name": "x", "scopes": ["root"]}),
            json!({"name": " ", "scopes": ["observe"]}),
            json!({"name": "x", "scopes": []}),
            json!({"oops": 1}),
        ] {
            assert_eq!(
                call(&s, &mut admin, methods::AUTH_CLIENT_CREATE, params.clone())
                    .unwrap_err()
                    .code,
                codes::INVALID_PARAMS,
                "{params}"
            );
        }
    }
}
