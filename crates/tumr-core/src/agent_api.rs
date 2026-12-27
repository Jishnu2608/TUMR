//! Agent support (Phase 6): the runtime digest (MCP-002), the permission gate with user
//! approvals and grants (MCP-003), and the audit log of agent calls (AUTH-001).
//!
//! Permission model for non-admin clients (agents):
//! * scopes decide which methods a client may call at all (`observe`, `interact`, `control`;
//!   agents never get `admin`);
//! * some `control` calls also need the user's consent once: running or checking a project
//!   folder the client has no `project:<folder>` grant for, and switching / booting the device
//!   (`device:switch`). The call waits (up to [`APPROVAL_TIMEOUT`]) while the user answers in
//!   the preview window or with `tumr approvals`; "always" records the grant;
//! * every call a non-admin client makes is written to the audit log (sanitised parameters,
//!   outcome).
//!
//! Limit: an agent that can run shell commands as the same Windows user can also run `tumr`
//! itself, which uses the admin token. Scopes and approvals govern the MCP channel; they are not
//! a sandbox against such an agent.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tumr_api::methods::{
    self, AgentCheckParams, AuditParams, DecideParams, DigestParams, GrantsParams,
};
use tumr_api::rpc::{codes, Id, Request, Response, RpcError};
use tumr_diagnostics::{sanitize, Category, Origin, Severity};

use crate::api_server::{ok, ApiState};
use crate::auth::{Principal, Scope};
use crate::diag_api::now_ms;

/// How long a gated call waits for the user.
pub const APPROVAL_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone)]
struct Pending {
    id: String,
    client_id: String,
    client: String,
    action: String,
    detail: String,
    grant: String,
    created_ms: u64,
    decision: Option<(bool, bool)>,
}

/// Requests waiting for the user's answer.
#[derive(Debug, Default)]
pub struct Approvals {
    pending: Mutex<Vec<Pending>>,
    changed: Condvar,
    next: Mutex<u64>,
}

/// What the user answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Allow { always: bool },
    Deny,
    NoAnswer,
}

impl Approvals {
    /// Queues a request and waits for the user (or `timeout`).
    pub fn ask(
        &self,
        p: &Principal,
        action: &str,
        detail: &str,
        grant: &str,
        timeout: Duration,
    ) -> Answer {
        let id = {
            let mut n = self.next.lock().unwrap_or_else(PoisonError::into_inner);
            *n += 1;
            format!("a{}", *n)
        };
        tracing::info!(client = %p.client_id, %action, %detail, "waiting for the user's approval {id}");
        let mut list = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        list.push(Pending {
            id: id.clone(),
            client_id: p.client_id.clone(),
            client: p.name.clone(),
            action: action.to_string(),
            detail: detail.to_string(),
            grant: grant.to_string(),
            created_ms: now_ms(),
            decision: None,
        });
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(i) = list.iter().position(|e| e.id == id) {
                if let Some((allow, always)) = list[i].decision {
                    list.remove(i);
                    return if allow {
                        Answer::Allow { always }
                    } else {
                        Answer::Deny
                    };
                }
            } else {
                return Answer::Deny;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                list.retain(|e| e.id != id);
                return Answer::NoAnswer;
            }
            list = self
                .changed
                .wait_timeout(list, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Records the user's answer; `None` if there is no such request.
    pub fn decide(&self, id: &str, allow: bool, always: bool) -> Option<(String, String)> {
        let mut list = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let e = list
            .iter_mut()
            .find(|e| e.id == id && e.decision.is_none())?;
        e.decision = Some((allow, always));
        let out = (e.client_id.clone(), e.grant.clone());
        drop(list);
        self.changed.notify_all();
        Some(out)
    }

    #[must_use]
    pub fn list(&self) -> Vec<Value> {
        self.pending
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|e| e.decision.is_none())
            .map(|e| {
                // MCP-008: whether an "always" answer is remembered, and whether TUMR itself asks
                // (the fix loop) and not the agent
                json!({ "id": e.id, "client": e.client, "client_id": e.client_id,
                    "action": e.action, "detail": e.detail, "created_ms": e.created_ms,
                    "can_always": !always_asks(&e.grant),
                    "from_runtime": e.grant.starts_with("loop:") })
            })
            .collect()
    }
}

/// Lower-case, `/`-separated folder for comparisons.
fn folder_key(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_lowercase()
}

/// Whether `grants` cover `grant` (a `project:` grant also covers sub-folders).
#[must_use]
pub fn covered(grants: &[String], grant: &str) -> bool {
    grants.iter().any(|g| {
        g == grant
            || match (g.strip_prefix("project:"), grant.strip_prefix("project:")) {
                (Some(have), Some(want)) => want == have || want.starts_with(&format!("{have}/")),
                _ => false,
            }
    })
}

/// What a non-admin client's call needs beyond its scope: `(action, detail, grant)`.
fn needs_consent(method: &str, params: &Value) -> Option<(String, String, String)> {
    match method {
        // USB-702 known limit, closed: reading a folder's project files (framework, versions) is
        // also limited to folders the user trusted or granted; any other folder asks first
        methods::PROJECT_DETECT | methods::PROJECT_PLAN | methods::MATE_CHECK => {
            let raw = params["path"].as_str().unwrap_or("");
            let path = crate::run_api::normalise(raw);
            Some((
                "read project files of".into(),
                path.clone(),
                format!("project:{}", folder_key(&path)),
            ))
        }
        // TMW-06: what will not work in TUMR Mate is the user's to accept, once per project
        methods::PROJECT_RUN if params["accept_limits"] == true => {
            let path = crate::run_api::normalise(params["path"].as_str().unwrap_or(""));
            Some((
                "open project in TUMR Mate, although parts of it do not work there".into(),
                path.clone(),
                format!("mate-limits:{}", folder_key(&path)),
            ))
        }
        methods::PROJECT_RUN | methods::PROJECT_TEST | methods::ADAPTER_CHECK => {
            let raw = params["path"].as_str().unwrap_or("");
            let path = crate::run_api::normalise(raw);
            Some((
                match method {
                    methods::PROJECT_RUN => "run project",
                    methods::PROJECT_TEST => "run the tests of project",
                    _ => "check adapter on project",
                }
                .into(),
                path.clone(),
                format!("project:{}", folder_key(&path)),
            ))
        }
        methods::SESSION_START => Some((
            "switch / boot device".into(),
            format!(
                "profile {}",
                params["profile"].as_str().unwrap_or("standard")
            ),
            "device:switch".into(),
        )),
        // USB-207: deleting an app's data asks the user first, even when the agent confirmed
        // USB-401: deleting retained device logs asks the user first
        methods::DEVICE_LOGS_DELETE => Some((
            "delete retained device logs".into(),
            params["id"].as_str().unwrap_or("all devices").to_string(),
            "device-logs:delete".into(),
        )),
        methods::APP_CLEAR_DATA | methods::APP_UNINSTALL => Some((
            if method == methods::APP_UNINSTALL {
                "uninstall app (deletes the app and its data; cannot be undone)"
            } else {
                "clear app data (cannot be undone)"
            }
            .into(),
            params["package"].as_str().unwrap_or("").to_string(),
            format!("app-data:{}", params["package"].as_str().unwrap_or("")),
        )),
        // AG-01: the stop hook asks before sending the agent back (Ask mode)
        methods::AGENT_LOOP_ASK => Some((
            params["action"]
                .as_str()
                .unwrap_or("send the agent back to fix the app")
                .to_string(),
            params["detail"].as_str().unwrap_or("").to_string(),
            "loop:ask".into(),
        )),
        // USB-105: an agent selecting a device (a phone above all) asks the user first
        methods::DEVICE_SELECT => Some((
            "switch device".into(),
            params["id"].as_str().map_or_else(
                || "clear the selection".to_string(),
                |d| format!("device {d}"),
            ),
            "device:switch".into(),
        )),
        _ => None,
    }
}

/// USB-602: actions that delete something ask the user every time: an "always" answer is not
/// remembered and an old grant does not cover them.
#[must_use]
pub fn always_asks(grant: &str) -> bool {
    grant.starts_with("app-data:") || grant == "device-logs:delete" || grant.starts_with("loop:")
}

/// MCP-003: lets the call through, or asks the user first. `None` = go ahead.
pub fn gate(state: &ApiState, p: Option<&Principal>, req: &Request) -> Option<Response> {
    gate_with(state, p, req, APPROVAL_TIMEOUT)
}

pub(crate) fn gate_with(
    state: &ApiState,
    p: Option<&Principal>,
    req: &Request,
    timeout: Duration,
) -> Option<Response> {
    let p = p?;
    if p.allows(Scope::Admin) {
        return None;
    }
    let (action, detail, grant) = needs_consent(&req.method, &req.params)?;
    // a folder the user trusted (workspace trust) may be read without asking again
    if matches!(
        req.method.as_str(),
        methods::PROJECT_DETECT | methods::PROJECT_PLAN | methods::MATE_CHECK
    ) && crate::project_api::require_trusted(state, req.params["path"].as_str().unwrap_or(""))
        .is_ok()
    {
        return None;
    }
    let grants = state
        .auth
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .grants(&p.client_id);
    if covered(&grants, &grant) && !always_asks(&grant) {
        return None;
    }
    let denied = |msg: String| {
        Some(Response::err(
            Some(req.id.clone()),
            RpcError::new(codes::FORBIDDEN, msg),
        ))
    };
    match state.approvals.ask(p, &action, &detail, &grant, timeout) {
        Answer::Allow { always } => {
            if always && !always_asks(&grant) {
                let _ = state
                    .auth
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .add_grant(&p.client_id, &grant);
            }
            None
        }
        Answer::Deny => denied(format!("the user declined: {action} ({detail})")),
        Answer::NoAnswer => denied(format!(
            "no answer from the user within {} s for: {action} ({detail}). Ask them to approve it in the preview window or with `tumr approvals`, then call again",
            timeout.as_secs()
        )),
    }
}

/// AUTH-001: one audit row per call of a non-admin client.
pub fn audit(state: &ApiState, p: Option<&Principal>, req: &Request, resp: &Response) {
    let Some(p) = p.filter(|p| !p.allows(Scope::Admin)) else {
        return;
    };
    let mut params = sanitize(&req.params.to_string());
    if params.len() > 300 {
        let cut = (0..=300)
            .rev()
            .find(|i| params.is_char_boundary(*i))
            .unwrap_or(0);
        params.truncate(cut);
        params.push('…');
    }
    let outcome = match &resp.error {
        None => "ok".to_string(),
        Some(e) => format!("error {}: {}", e.code, sanitize(&e.message)),
    };
    let at = i64::try_from(now_ms() / 1000).unwrap_or(0);
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(e) = db.audit(
        at,
        Some(&p.client_id),
        &req.method,
        Some(&format!("{params} → {outcome}")),
    ) {
        tracing::warn!(error = %e, "audit log write failed");
    }
}

pub fn approvals_list(state: &ApiState, id: Id) -> Response {
    ok(id, &json!({ "pending": state.approvals.list() }))
}

pub fn approvals_decide(state: &ApiState, id: Id, p: &DecideParams) -> Response {
    let allow = match p.decision.as_str() {
        "allow" => true,
        "deny" => false,
        other => {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("decision is allow or deny, not '{other}'"),
                ),
            )
        }
    };
    match state.approvals.decide(&p.id, allow, p.always && allow) {
        Some(_) => ok(
            id,
            &json!({ "id": p.id, "decision": p.decision, "always": p.always && allow }),
        ),
        None => Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("no pending request {}", p.id),
            ),
        ),
    }
}

pub fn audit_list(state: &ApiState, id: Id, p: &AuditParams) -> Response {
    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
    match db.audit_recent(p.client.as_deref(), p.limit.unwrap_or(50).clamp(1, 1000)) {
        Ok(rows) => ok(
            id,
            &json!({ "entries": rows.into_iter().map(|(at, c, a, d)| json!({
                "at_unix": at, "client_id": c, "action": a, "detail": d })).collect::<Vec<_>>() }),
        ),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
        ),
    }
}

pub fn set_grants(state: &ApiState, id: Id, p: &GrantsParams) -> Response {
    let grants: Vec<String> = p
        .grants
        .iter()
        .map(|g| match g.strip_prefix("project:") {
            Some(path) => format!("project:{}", folder_key(&crate::run_api::normalise(path))),
            None => g.clone(),
        })
        .collect();
    if let Some(bad) = grants
        .iter()
        .find(|g| !g.starts_with("project:") && g.as_str() != "device:switch")
    {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("unknown grant '{bad}' (project:<folder> or device:switch)"),
            ),
        );
    }
    let mut auth = state.auth.lock().unwrap_or_else(PoisonError::into_inner);
    match auth.set_grants(&p.id, grants) {
        Ok(true) => ok(id, &json!({ "id": p.id, "grants": auth.grants(&p.id) })),
        Ok(false) => Response::err(
            Some(id),
            RpcError::new(codes::INVALID_PARAMS, format!("no client {}", p.id)),
        ),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
        ),
    }
}

fn short(s: &str, n: usize) -> String {
    let s = sanitize(s.lines().next().unwrap_or(""));
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

/// This Core's start time (ms): problem numbers (cursors) are only valid within one start.
fn core_epoch() -> u64 {
    static EPOCH: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(crate::diag_api::now_ms)
}

/// A folder for comparison: whatever the case, slashes or `\\?\` prefix.
fn norm_folder(s: &str) -> String {
    let p = std::path::Path::new(s);
    let c = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    c.display()
        .to_string()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

/// AUD-P1-8: the agent works on the running project when its folder is the project, contains it
/// (an agent opened at a repository root with the app in `apps/mobile`) or lies inside it (an
/// agent opened in `lib/`). Before, only the exact folder counted and the stop hook stayed
/// silent for the other two.
fn works_on(project: &str, agent: &str) -> bool {
    let (p, a) = (norm_folder(project), norm_folder(agent));
    let inside = |child: &str, parent: &str| {
        child.len() > parent.len()
            && child.starts_with(parent)
            && child.as_bytes()[parent.len()] == b'\\'
    };
    !p.is_empty() && !a.is_empty() && (p == a || inside(&p, &a) || inside(&a, &p))
}

/// The problems an agent's stop hook reports: open build problems, and runtime / crash problems
/// after `since`; never the environment's (the agent cannot fix those in the code). TB-76: a warning
/// (a deprecation note, for example) does not keep the app from working, so it never sends an agent
/// back; only the user can send one.
fn problems_for_agent(d: &crate::diag_api::DiagStore, since: u64) -> Vec<Value> {
    let mut picked: Vec<_> = d
        .problems
        .entries()
        .iter()
        .filter(|e| {
            let g = &e.diagnostic;
            // AUD-P2-25: from before a build that is still running: not reported until it ends
            g.origin != Origin::Environment
                && (g.severity == Severity::Error || d.flagged.contains(&g.fingerprint))
                && !d.is_checking(&g.fingerprint)
                // TB-78: an error of a project that Mate hosts is not Mate's
                && (d.of_the_run(g) || d.flagged.contains(&g.fingerprint))
                && match g.category {
                    Category::Build => true,
                    // new since the last report, or sent by the user ("Send to agent")
                    Category::Runtime | Category::Crash => {
                        e.seq > since || d.flagged.contains(&g.fingerprint)
                    }
                    _ => d.flagged.contains(&g.fingerprint),
                }
        })
        .collect();
    picked.sort_by_key(|e| std::cmp::Reverse(e.seq));
    picked
        .iter()
        .take(5)
        .map(|e| {
            let g = &e.diagnostic;
            let at = match (&g.file, g.line) {
                (Some(f), Some(l)) => Some(format!("{}:{l}", sanitize(f))),
                (Some(f), None) => Some(sanitize(f)),
                _ => None,
            };
            let mut v = json!({ "fp": g.fingerprint, "category": g.category, "at": at,
                "msg": short(&sanitize(&g.message), 300), "count": e.count, "seq": e.seq });
            if let Some(fix) = &g.fix {
                v["fix"] = json!(fix); // RN-001
            }
            if d.may_remain(&g.fingerprint) {
                v["may_remain"] = json!(true); // TB-48
            }
            if g.severity != Severity::Error {
                v["severity"] = json!("warning");
            }
            v
        })
        .collect()
}

/// TB-63: the longest wait for a look at the device after a rebuild (it takes 1.5 to 4 s).
const SETTLE: Duration = Duration::from_secs(6);

/// TB-68: whether a run of `project` (empty: any) is being built or started.
fn run_starts(state: &ApiState, project: &str) -> bool {
    state
        .starting_project
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|s| project.trim().is_empty() || works_on(s, project))
}

/// TB-68: waits while the project's run is starting (its first build takes minutes); the seconds
/// waited when it still is at `deadline`. "Nothing runs" sent an agent away in the meantime.
fn wait_for_start(
    state: &ApiState,
    project: &str,
    start: Instant,
    deadline: Instant,
) -> Option<u64> {
    while run_starts(state, project) {
        if Instant::now() >= deadline {
            return Some(start.elapsed().as_secs());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    None
}

/// TB-63: the rebuild has just ended; a crash at the start is known only after the next look at
/// the device: waits for it, at most [`SETTLE`].
fn wait_for_look(state: &ApiState) {
    let settle = Instant::now() + SETTLE;
    while Instant::now() < settle
        && state
            .diag_collector
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
        && state
            .diag
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .unseen()
    {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// `agent.check` (HOOK-001): waits for the watcher and the reload it started, then the problems
/// the agent should still fix.
pub fn check(state: &ApiState, id: Id, p: &AgentCheckParams) -> Response {
    use std::sync::atomic::Ordering;
    let start = Instant::now();
    let deadline =
        start + Duration::from_millis(p.timeout_ms.min(tumr_api::methods::AGENT_CHECK_MAX_MS));
    if let Some(waited_s) = wait_for_start(state, &p.project, start, deadline) {
        return ok(
            id,
            &json!({ "status": "busy", "problems": [], "running": crate::run_api::what_starts(state),
                     "waited_s": waited_s }),
        );
    }
    let running = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|r| p.project.trim().is_empty() || works_on(&r.project, &p.project))
        // PLUG-003: a run that did not build yet counts: its build errors are for the agent
        || state
            .run_retry
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|r| p.project.trim().is_empty() || works_on(&r.project, &p.project));
    if !running {
        // TB-74: the caller of a long run no longer waits for its end: say here why it failed
        let error = crate::run_api::last_run_error(state);
        return ok(
            id,
            &json!({ "status": "not_running", "problems": [], "error": error }),
        );
    }
    // the conditional timer: nothing building → answer after the debounce; a build or reload
    // running → wait for it however long it takes, up to the caller's limit
    // the watcher picks up the last save after its debounce
    if p.timeout_ms > 0 {
        std::thread::sleep(crate::watch::DEBOUNCE + Duration::from_millis(500));
    }
    loop {
        let (watch, session, app) = (
            state.watch_busy.load(Ordering::SeqCst),
            state.session_busy.load(Ordering::SeqCst),
            state.run_app.try_lock().is_err(),
        );
        if !watch && !session && !app {
            break;
        }
        if Instant::now() >= deadline {
            let what = if session {
                "the device"
            } else {
                "a build or reload"
            };
            return ok(
                id,
                &json!({ "status": "busy", "problems": [], "running": what,
                         "waited_s": start.elapsed().as_secs() }),
            );
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if p.timeout_ms > 0 {
        wait_for_look(state);
    }
    let alive = state
        .run_app
        .try_lock()
        .ok()
        .and_then(|mut g| g.as_mut().map(|a| a.is_alive()));
    let mut d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
    // a cursor from an earlier Core start (or ahead of this one's numbers) means nothing here
    let since = if p.epoch.is_some_and(|e| e != core_epoch()) || p.since > d.problems.cursor() {
        0
    } else {
        p.since
    };
    let problems = problems_for_agent(&d, since);
    // AUD-P1-7: the user sent these ("Send to agent"): the hook reports them even when its loop
    // guard would let the agent stop (the same problem was reported before)
    let flagged: Vec<String> = problems
        .iter()
        .filter_map(|v| v["fp"].as_str())
        .filter(|fp| d.flagged.contains(*fp))
        .map(String::from)
        .collect();
    // AUD-P3-24: the home screen's feed of what the agent was told and what it fixed
    let reported: Vec<(String, String)> = problems
        .iter()
        .map(|v| {
            (
                v["fp"].as_str().unwrap_or_default().to_string(),
                v["msg"].as_str().unwrap_or_default().to_string(),
            )
        })
        .collect();
    if !p.probe {
        d.note_check(&reported);
    }
    ok(
        id,
        &json!({ "status": "ok", "problems": problems, "flagged": flagged, "cursor": d.problems.cursor(), "epoch": core_epoch(), "alive": alive,
                 "saves": state.saves.load(Ordering::SeqCst),
                 "waited_s": start.elapsed().as_secs() }),
    )
}

/// `agent.note`: a `connected` or `gave_up` line in the home screen's agent feed.
pub fn note(state: &ApiState, id: Id, p: &tumr_api::methods::AgentNoteParams) -> Response {
    let kind = match p.kind.as_str() {
        "connected" => "connected",
        "gave_up" => "gave_up",
        other => {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("unknown note kind '{other}'"),
                ),
            )
        }
    };
    let message = short(&sanitize(&p.message), 300);
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .note(kind, message);
    ok(id, &json!({}))
}

/// MCP-002: what changed, small enough to call after every edit (≤ 1 KB).
pub fn digest(state: &ApiState, id: Id, p: &DigestParams) -> Response {
    ok(id, &digest_value(state, p.since.as_deref()))
}

pub(crate) fn digest_value(state: &ApiState, since: Option<&str>) -> Value {
    let (dsince, esince) = since
        .and_then(|s| s.split_once('.'))
        .map_or((0, 0), |(a, b)| {
            (a.parse().unwrap_or(0), b.parse().unwrap_or(0))
        });
    let session = crate::session_api::current(state);
    let run = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let alive = state
        .run_app
        .try_lock()
        .ok()
        .and_then(|mut g| g.as_mut().map(|a| a.is_alive()));
    let (events, ecursor) = state
        .run_events
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .since(esince, 50);
    let last = events.iter().rev().find_map(|e| {
        let text = match e["event"].as_str()? {
            "phase" => format!("{}: {}", e["phase"].as_str()?, e["message"].as_str()?),
            "app_started" => "app started".into(),
            "reloaded" => format!("reloaded ({}) in {} ms", e["kind"].as_str()?, e["ms"]),
            "app_stopped" => format!("app stopped: {}", e["reason"].as_str()?),
            _ => return None,
        };
        Some(short(&text, 100))
    });
    let d = state.diag.lock().unwrap_or_else(PoisonError::into_inner);
    let mut counts = serde_json::Map::new();
    for e in d.problems.entries() {
        let k = serde_json::to_value(e.diagnostic.category)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default();
        let n = counts.get(&k).and_then(Value::as_u64).unwrap_or(0);
        counts.insert(k, json!(n + 1));
    }
    let mut new: Vec<_> = d.problems.since(dsince).collect();
    new.sort_by_key(|e| std::cmp::Reverse(e.seq));
    let n_new = new.len();
    let top: Vec<Value> = new
        .iter()
        .take(3)
        .map(|e| {
            let g = &e.diagnostic;
            let at = match (&g.file, g.line) {
                (Some(f), Some(l)) => Some(format!("{}:{l}", sanitize(f))),
                (Some(f), None) => Some(sanitize(f)),
                _ => None,
            };
            let mut v = json!({ "fp": g.fingerprint, "category": g.category, "origin": g.origin,
                "at": at, "msg": short(&g.message, 120), "count": e.count });
            if let Some(fix) = &g.fix {
                v["fix"] = json!(fix); // RN-001
            }
            v
        })
        .collect();
    let cursor = format!("{}.{}", d.problems.cursor(), ecursor);
    let total = d.problems.len();
    drop(d);
    let hint = if run.is_none() {
        "nothing runs: use run_project"
    } else if alive == Some(false) {
        "the app is not running: see get_diagnostics (crash?) then reload or run_project"
    } else if n_new > 0 {
        "new problems: get_diagnostic <fp> for details"
    } else {
        "no new problems"
    };
    json!({
        "session": session.map(|s| json!({ "state": s.state, "profile": s.profile, "device": s.serial, "app": s.app })),
        "run": run.map(|r| {
            let mut v = json!({ "adapter": r.adapter, "package": r.package, "alive": alive });
            // TMW-06: the package is TUMR Mate's; what is open in it is the project
            if r.route == crate::run_api::Route::Preview {
                v["in"] = json!("TUMR Mate");
                v["project"] = json!(r.project);
            }
            v
        }),
        "problems": { "total": total, "by_category": counts, "new": n_new, "top": top },
        "last_event": last,
        "cursor": cursor,
        "hint": hint,
    })
}

// ---- AG-01: the fix loop's settings -----------------------------------------------------------

fn loop_key(client: &str) -> String {
    format!("loop.{client}")
}

/// `agent.loop`: an agent's fix-loop settings (defaults when none are saved).
pub fn loop_get(state: &ApiState, id: tumr_api::rpc::Id, params: &Value) -> Response {
    let client = params["client"].as_str().unwrap_or("");
    let saved = state
        .db
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .meta_get(&loop_key(client))
        .ok()
        .flatten()
        .and_then(|v| serde_json::from_str::<tumr_api::methods::LoopSettings>(&v).ok())
        .unwrap_or_default();
    Response::ok(id, serde_json::to_value(saved).unwrap_or_default())
}

/// `agent.loop.set`: saves an agent's fix-loop settings.
pub fn loop_set(state: &ApiState, id: tumr_api::rpc::Id, params: &Value) -> Response {
    let client = params["client"].as_str().unwrap_or("").to_string();
    if client.is_empty()
        || !client
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Response::err(
            Some(id),
            RpcError::new(codes::INVALID_PARAMS, "client is missing"),
        );
    }
    let settings = match serde_json::from_value::<tumr_api::methods::LoopSettings>(params.clone())
        .map_err(|e| e.to_string())
        .and_then(tumr_api::methods::LoopSettings::validate)
    {
        Ok(s) => s,
        Err(e) => return Response::err(Some(id), RpcError::new(codes::INVALID_PARAMS, e)),
    };
    let text = serde_json::to_string(&settings).unwrap_or_default();
    match state
        .db
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .meta_set(&loop_key(&client), &text)
    {
        Ok(()) => Response::ok(id, serde_json::to_value(settings).unwrap_or_default()),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(cat: Category, origin: Origin, msg: &str) -> tumr_diagnostics::Diagnostic {
        let mut d = tumr_diagnostics::from_message("kotlinc", msg, cat);
        d.category = cat;
        d.origin = origin;
        d.fingerprint = format!("fp-{msg}");
        d
    }

    /// TB-76: Expo's deprecation note sent an agent back although the app ran.
    #[test]
    fn a_warning_never_sends_an_agent_back() {
        let mut d = crate::diag_api::DiagStore::default();
        let mut w = problem(Category::Build, Origin::Unknown, "Deprecated plugin usage");
        w.severity = Severity::Warning;
        d.problem(w);
        assert_eq!(problems_for_agent(&d, 0), Vec::<Value>::new());
        // the user sent it ("Send to agent"): then it says what it is
        d.flagged.insert("fp-Deprecated plugin usage".into());
        assert_eq!(problems_for_agent(&d, 0)[0]["severity"], "warning");
    }

    #[test]
    fn hook_gets_open_build_problems_and_new_crashes_only() {
        let mut d = crate::diag_api::DiagStore::default();
        d.problem(problem(
            Category::Build,
            Origin::App,
            "Unresolved reference: foo",
        ));
        d.problem(problem(
            Category::Environment,
            Origin::Environment,
            "SDK missing",
        ));
        d.problem(problem(
            Category::Crash,
            Origin::App,
            "NullPointerException",
        ));
        let all = problems_for_agent(&d, 0);
        let msgs: Vec<_> = all.iter().map(|v| v["msg"].as_str().unwrap()).collect();
        assert_eq!(msgs, ["NullPointerException", "Unresolved reference: foo"]);
        // after the cursor: the crash was already reported, the build error is still open
        let later = problems_for_agent(&d, d.problems.cursor());
        assert_eq!(later.len(), 1);
        assert_eq!(later[0]["category"], "build");
        d.build_fixed();
        assert_eq!(
            problems_for_agent(&d, d.problems.cursor()),
            Vec::<Value>::new()
        );
    }

    #[test]
    fn the_agent_works_on_a_project_in_or_around_its_folder() {
        let app = r"C:\Repo\apps\mobile";
        assert!(works_on(app, r"C:\Repo\apps\mobile"), "same folder");
        assert!(works_on(app, "c:/repo/"), "agent at the repository root");
        assert!(
            works_on(app, r"C:\Repo\apps\mobile\lib"),
            "agent inside the project"
        );
        assert!(!works_on(app, r"C:\Repo\apps\web"), "a sibling project");
        assert!(
            !works_on(app, r"C:\Repo\apps\mob"),
            "a prefix that is not a folder"
        );
        assert!(!works_on(app, ""), "no folder");
        assert!(
            works_on(r"C:\Proj\App\", "c:/proj/app"),
            "case and slash blind"
        );
    }

    fn principal() -> Principal {
        Principal {
            client_id: "c_1".into(),
            name: "claude-code".into(),
            scopes: vec![Scope::Observe, Scope::Control],
        }
    }

    #[test]
    fn project_grants_cover_sub_folders_only() {
        let g = vec![
            "project:d:/work/app".to_string(),
            "device:switch".to_string(),
        ];
        assert!(covered(&g, "project:d:/work/app"));
        assert!(covered(&g, "project:d:/work/app/sub"));
        assert!(!covered(&g, "project:d:/work/application"));
        assert!(!covered(&g, "project:d:/work"));
        assert!(covered(&g, "device:switch"));
        assert!(!covered(&[], "device:switch"));
    }

    #[test]
    fn approvals_allow_deny_and_time_out() {
        let a = std::sync::Arc::new(Approvals::default());
        let p = principal();
        // nobody answers
        assert_eq!(
            a.ask(&p, "x", "y", "g", Duration::from_millis(50)),
            Answer::NoAnswer
        );
        assert!(a.list().is_empty(), "a timed-out request leaves the queue");
        // the user allows "always" from another thread
        let a2 = a.clone();
        let t = std::thread::spawn(move || loop {
            if let Some(id) = a2
                .list()
                .first()
                .and_then(|v| v["id"].as_str().map(String::from))
            {
                assert!(a2.decide(&id, true, true).is_some());
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        });
        assert_eq!(
            a.ask(
                &p,
                "run project",
                "D:\\app",
                "project:d:/app",
                Duration::from_secs(5)
            ),
            Answer::Allow { always: true }
        );
        t.join().unwrap();
        // and denies
        let a3 = a.clone();
        let t = std::thread::spawn(move || loop {
            if let Some(id) = a3
                .list()
                .first()
                .and_then(|v| v["id"].as_str().map(String::from))
            {
                a3.decide(&id, false, false);
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        });
        assert_eq!(
            a.ask(&p, "x", "y", "g", Duration::from_secs(5)),
            Answer::Deny
        );
        t.join().unwrap();
        assert!(a.decide("a999", true, false).is_none());
    }

    #[test]
    fn only_run_check_and_device_switch_need_consent() {
        assert!(needs_consent(methods::PROJECT_RUN, &json!({"path": "C:\\x"})).is_some());
        // TB-77: tests run the project's code: the same yes as for running it
        assert_eq!(
            needs_consent(methods::PROJECT_TEST, &json!({"path": "C:\\x"}))
                .unwrap()
                .2,
            needs_consent(methods::PROJECT_RUN, &json!({"path": "C:\\x"}))
                .unwrap()
                .2
        );
        // TMW-06: a granted folder does not cover the limits of TUMR Mate
        let (_, _, limits) = needs_consent(
            methods::PROJECT_RUN,
            &json!({"path": "C:\\x", "route": "preview", "accept_limits": true}),
        )
        .unwrap();
        assert!(limits.starts_with("mate-limits:"));
        assert!(needs_consent(methods::SESSION_START, &json!({"profile": "large"})).is_some());
        assert!(needs_consent(methods::DEVICE_SELECT, &json!({"id": "d-0123456789ab"})).is_some());
        assert!(needs_consent(methods::PROJECT_RELOAD, &json!({})).is_none());
        assert!(needs_consent(methods::DEVICE_INPUT, &json!({})).is_none());
    }

    /// USB-702: agents read a folder's project files only with trust or a grant.
    #[test]
    fn reading_project_files_needs_a_grant() {
        let (action, detail, grant) = needs_consent(
            methods::PROJECT_DETECT,
            &json!({ "path": "C:/Users/x/Secret" }),
        )
        .unwrap();
        assert!(action.contains("read project files"), "{action}");
        assert!(
            grant.starts_with("project:") && grant.ends_with("secret"),
            "{grant} {detail}"
        );
        for m in [methods::PROJECT_PLAN, methods::MATE_CHECK] {
            assert!(
                needs_consent(m, &json!({ "path": "D:/p" })).is_some(),
                "{m}"
            );
        }
        // a grant for the folder (or a parent) covers it
        assert!(covered(
            &["project:d:/p".into()],
            &grant.replace("c:/users/x/secret", "d:/p")
        ));
    }

    /// USB-602: deleting asks every time, even after "always" or with an old grant.
    #[test]
    fn destructive_actions_always_ask() {
        assert!(always_asks("app-data:com.x"));
        assert!(always_asks("device-logs:delete"));
        assert!(!always_asks("device:switch"));
        assert!(!always_asks("project:d:/p"));
    }

    #[test]
    fn a_request_says_what_the_card_may_offer() {
        // MCP-008: the window offers "Always" only where the answer is remembered
        let approvals = std::sync::Arc::new(Approvals::default());
        for (grant, can, runtime) in [
            ("project:c:/x", true, false),
            ("app-data:com.x", false, false),
            ("loop:ask", false, true),
        ] {
            let who = Principal {
                client_id: "c_1".into(),
                name: "claude-code".into(),
                scopes: vec![Scope::Observe],
            };
            let asked = approvals.clone();
            let waiting = std::thread::spawn(move || {
                asked.ask(&who, "do", "it", grant, Duration::from_secs(5))
            });
            let entry = loop {
                if let Some(first) = approvals.list().first() {
                    break first.clone();
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(entry["can_always"], can, "{grant}");
            assert_eq!(entry["from_runtime"], runtime, "{grant}");
            approvals
                .decide(entry["id"].as_str().unwrap(), false, false)
                .unwrap();
            waiting.join().unwrap();
        }
    }

    /// LOOP-07: settings saved with the former fix budget still load.
    #[test]
    fn saved_loop_settings_with_a_budget_still_load() {
        let old = r#"{"mode":"ask","cap":7,"budget_tokens":200000,"budget_sends":0}"#;
        let s: tumr_api::methods::LoopSettings = serde_json::from_str(old).unwrap();
        assert_eq!((s.mode.as_str(), s.cap), ("ask", 7));
    }

    /// TB-68: during the first build the app is on its way, not "not running".
    #[test]
    fn a_starting_run_is_busy_for_its_own_project() {
        let tmp = crate::test_support::TempRoot::new("agent-starting");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = ApiState::new(tmp.path().to_path_buf(), auth, db);
        let status = |project: &str| {
            let p = serde_json::from_value(json!({ "project": project, "timeout_ms": 0 })).unwrap();
            check(&state, Id::Num(1), &p).result.unwrap()["status"]
                .as_str()
                .unwrap()
                .to_string()
        };
        assert_eq!(status(""), "not_running");
        *state.starting_project.lock().unwrap() = Some("D:/work/app".into());
        assert_eq!(status(""), "busy");
        assert_eq!(status("D:/work/app"), "busy");
        assert_eq!(status("D:/work/other"), "not_running");
    }
}
