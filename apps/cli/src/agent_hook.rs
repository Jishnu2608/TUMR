//! HOOK-001: the stop hook that closes the agent loop.
//!
//! `tumr agent setup claude-code|codex|cursor|antigravity` registers `tumr agent hook <client>` as the agent's
//! *stop* hook. When the agent ends its turn, the hook asks the Runtime Core (`agent.check`) to
//! wait for the rebuild or reload the agent's last saves started, then for the problems the agent
//! should still fix in the code: an open build error (Kotlin, Java, Dart, JavaScript …) or a new
//! runtime error or crash. If there is one, the hook keeps the agent going with a short report
//! (`file:line`, message, how to get details); if not, the agent stops as usual.
//!
//! * Claude Code and Codex: stdout `{"decision":"block","reason":…}` keeps the agent working with
//!   `reason` as its next instruction. Grok Build: `{"followup_message":…}` is sent as the next user
//!   message. Antigravity: `{"decision":"continue","reason":…}` re-enters its loop with `reason`
//!   as a system message.
//! * The loop (PLUG-003, owner decision 2026-11-20 "until fixed, safety cap"): the agent is sent
//!   back as long as the app has problems and it makes progress. The hook lets it stop, and says
//!   why on the home screen, when the same set of problems is reported [`fix_loop::STUCK_LIMIT`] times in a
//!   row, when the agent ended its turn without saving a file since the last report, or when it
//!   goes in circles (a set comes back for the [`fix_loop::CIRCLE_LIMIT`]th time) (LOOP-07). A problem the user sends with "Send to agent" always goes through.
//! * The conditional timer: the Core answers at once when nothing builds and otherwise waits for
//!   the build or reload, however long, up to the hook's time. A build still running then sends
//!   the agent back to wait for it (`wait_for_app`), at most [`BUSY_LIMIT`] times in a row.
//! * Never in the way: no Core, no run of this folder, no token or any error → the agent stops
//!   normally.
//! * Uses the agent's own client token (scope observe), never the admin token, and never starts
//!   the Core.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::{json, Map, Value};
use tumr_api::methods;
use tumr_mcp::fix_loop::{self, signature, start_turn, GaveUp, Loop};

use crate::core_process::CoreTarget;
use crate::mcp_cmd::token_path;

/// "Still building" answers in a row before the hook lets the agent stop.
pub const BUSY_LIMIT: u32 = 3;
/// Seconds the agent gives the hook. The Core waits for a build up to 20 s less.
pub const HOOK_TIMEOUT_S: u64 = 600;
/// The clients that get a stop hook (`vscode`: GitHub Copilot's agent in VS Code).
pub const HOOK_CLIENTS: [&str; 5] = ["claude-code", "codex", "cursor", "antigravity", "vscode"];

// ---- what the agent sent ------------------------------------------------------------------

/// The project folder of the agent's session: `cwd` (Claude Code, Codex), the first
/// `workspace_roots` entry (Grok Build, which may write `/c:/path`) or the first `workspacePaths`
/// entry (Antigravity; a `file:///` URI is accepted too).
#[must_use]
pub fn project_from_input(input: &Value) -> Option<PathBuf> {
    // Antigravity sends `"cwd": ""` next to its workspace paths
    fn text(v: &Value) -> Option<&str> {
        v.as_str().filter(|s| !s.trim().is_empty())
    }
    let s = text(&input["cwd"])
        .or_else(|| text(&input["workspace_roots"][0]))
        .or_else(|| text(&input["workspacePaths"][0]))?;
    let s = s.strip_prefix("file://").unwrap_or(s);
    let s = s
        .replace("%20", " ")
        .replace("%3A", ":")
        .replace("%3a", ":");
    let s = s.as_str();
    let t = s
        .strip_prefix('/')
        .filter(|r| r.as_bytes().get(1) == Some(&b':'))
        .unwrap_or(s);
    (!t.is_empty()).then(|| PathBuf::from(t.replace('/', "\\")))
}

// ---- the decision -------------------------------------------------------------------------

/// What the hook tells the agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Stop as usual.
    Allow,
    /// Keep working: this is the report.
    Continue(String),
}

/// Whether the user started this turn (and not the hook): `stop_hook_active` (Claude Code, Codex,
/// Copilot) or `loop_count` (Cursor's format). An agent that says neither counts as not new.
#[must_use]
pub fn new_turn(input: &Value) -> bool {
    input["stop_hook_active"] == false || input["loop_count"] == 0
}

/// The verdict for these problems after `prev` ([`fix_loop::step`]).
#[must_use]
pub fn decide(
    problems: &[Value],
    prev: &Loop,
    saves: Option<u64>,
) -> (Verdict, Loop, Option<GaveUp>) {
    let (go_on, next, why) = fix_loop::step(problems, prev, saves);
    let verdict = if go_on {
        Verdict::Continue(report(problems))
    } else {
        Verdict::Allow
    };
    (verdict, next, why)
}

/// The verdict while a build still runs at the hook's time limit.
#[must_use]
pub fn decide_busy(prev: &Loop, running: &str, waited_s: u64) -> (Verdict, Loop) {
    let busy = prev.busy + 1;
    let next = Loop {
        busy,
        ..prev.clone()
    };
    if busy > BUSY_LIMIT {
        return (Verdict::Allow, Loop { busy: 0, ..next });
    }
    let mins = waited_s.div_ceil(60);
    (
        Verdict::Continue(format!(
            "Toolchain Universal Mobile Runtime: {running} started by your changes is still running \
             after {mins} min, so the app has not been checked yet. Call the tumr `wait_for_app` tool \
             (again while it answers `busy`) until it is ready, then fix any problem it lists. Do not \
             start another build meanwhile."
        )),
        next,
    )
}

/// The text the agent gets.
#[must_use]
pub fn report(problems: &[Value]) -> String {
    let mut out = String::from(
        "Toolchain Universal Mobile Runtime: the app on the emulator does not work yet. The user \
         connected this runtime so that you leave the app building and running when you finish, \
         so fix these problems now, also when they are in files you did not change:\n",
    );
    for p in problems {
        let what = match p["category"].as_str() {
            _ if p["severity"] == "warning" => "warning", // TB-76: sent by the user
            Some("build") => "build error",
            Some("crash") => "crash",
            _ => "runtime error",
        };
        let at = p["at"]
            .as_str()
            .map(|a| format!(" at {a}"))
            .unwrap_or_default();
        let times = match p["count"].as_u64() {
            Some(n) if n > 1 => format!(" (seen {n} times)"),
            _ => String::new(),
        };
        // TB-48
        let old = if p["may_remain"] == true {
            " (seen before the last reload; its file has not changed since)"
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "- {what}{at}: {}{times}{old} [fp {}]",
            p["msg"].as_str().unwrap_or(""),
            p["fp"].as_str().unwrap_or("?")
        );
    }
    out.push_str(
        "Fix them in the code and save: the runtime rebuilds or reloads by itself. Use the tumr \
         MCP tools for details (`get_diagnostic` with the fp gives the full message and stack; \
         `runtime_status` and `screenshot` confirm the fix). The runtime checks again after \
         each of your turns until the app is clean. Leave a problem only if the user named that \
         code as off limits or it cannot be fixed in the code; then say why in one line. When you \
         end your turn without changing a file, after five reports of the same problem, or when \
         the same problems keep coming back in turns, the runtime stops asking and tells the user.",
    );
    out
}

/// What the hook prints for `client` (nothing = stop as usual).
#[must_use]
pub fn output(client: &str, v: &Verdict) -> Option<String> {
    match (client, v) {
        ("cursor", Verdict::Allow) => Some("{}".into()),
        // Antigravity needs a `decision`; anything but "continue" lets the agent stop
        ("antigravity", Verdict::Allow) => Some(json!({ "decision": "stop" }).to_string()),
        (_, Verdict::Allow) => None,
        ("cursor", Verdict::Continue(m)) => Some(json!({ "followup_message": m }).to_string()),
        ("antigravity", Verdict::Continue(m)) => {
            Some(json!({ "decision": "continue", "reason": m }).to_string())
        }
        (_, Verdict::Continue(m)) => Some(json!({ "decision": "block", "reason": m }).to_string()),
    }
}

// ---- per-project state (cursor + rounds) ----------------------------------------------------

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct HookState {
    cursor: u64,
    /// The Core start the cursor belongs to.
    epoch: u64,
    looping: Loop,
}

fn state_file(target: &CoreTarget) -> PathBuf {
    target.paths.root().join("agents").join("hook-state.json")
}

fn state_key(client: &str, project: &Path) -> String {
    format!("{client}|{}", project.display().to_string().to_lowercase())
}

fn load_states(path: &Path) -> BTreeMap<String, HookState> {
    let v: Value = std::fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    v.as_object()
        .map(|o| {
            o.iter()
                .map(|(k, s)| {
                    let n = |f: &str| s[f].as_u64().unwrap_or(0);
                    let small = |f: &str| u32::try_from(n(f)).unwrap_or(0);
                    (
                        k.clone(),
                        HookState {
                            cursor: n("cursor"),
                            epoch: n("epoch"),
                            looping: Loop {
                                stuck: small("stuck"),
                                last: s["last"].as_str().unwrap_or("").to_string(),
                                busy: small("busy"),
                                sends: small("sends"),
                                saves: s["saves"].as_u64(),
                                left: s["left"] == true,
                                history: s["history"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .filter_map(|h| h.as_str().map(String::from))
                                    .collect(),
                            },
                        },
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn save_state(path: &Path, key: &str, s: HookState) {
    let mut all = load_states(path);
    all.insert(key.to_string(), s);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let v: Map<String, Value> = all
        .iter()
        .map(|(k, s)| {
            (
                k.clone(),
                json!({ "cursor": s.cursor, "epoch": s.epoch, "stuck": s.looping.stuck,
                        "last": s.looping.last, "busy": s.looping.busy,
                        "sends": s.looping.sends, "saves": s.looping.saves,
                        "left": s.looping.left, "history": s.looping.history }),
            )
        })
        .collect();
    if let Ok(t) = serde_json::to_string_pretty(&v) {
        let _ = std::fs::write(path, t);
    }
}

// ---- the command --------------------------------------------------------------------------

/// `tumr agent hook <client>`: reads the hook input on stdin, prints the verdict. Always exits 0.
pub async fn run(target: &CoreTarget, client: &str) -> ExitCode {
    let mut raw = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut raw);
    let input: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default();
    let verdict = match check(target, client, &input).await {
        Ok(v) => v,
        Err(e) => {
            // the agent must never be blocked by the hook itself
            eprintln!("tumr agent hook: {e}");
            Verdict::Allow
        }
    };
    if let Some(text) = output(client, &verdict) {
        println!("{text}");
    }
    ExitCode::SUCCESS
}

async fn check(target: &CoreTarget, client: &str, input: &Value) -> Result<Verdict, String> {
    if !HOOK_CLIENTS.contains(&client) {
        return Err(format!(
            "no stop hook for '{client}' (only {})",
            HOOK_CLIENTS.join(", ")
        ));
    }
    let project = match project_from_input(input) {
        Some(p) => p,
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let Ok(token) = std::fs::read_to_string(token_path(target, client)) else {
        return Ok(Verdict::Allow); // not connected through `tumr agent setup`
    };
    let Some(mut core) = target.connect_as(token.trim()).await? else {
        return Ok(Verdict::Allow); // the Core is not running: nothing to check
    };
    let file = state_file(target);
    let key = state_key(client, &project);
    let mut state = load_states(&file).get(&key).cloned().unwrap_or_default();
    if new_turn(input) {
        state.looping = start_turn(state.looping);
    }
    let r = core
        .call_raw(
            methods::AGENT_CHECK,
            json!({ "project": project.display().to_string(), "since": state.cursor,
                    "epoch": (state.epoch > 0).then_some(state.epoch),
                    "timeout_ms": (HOOK_TIMEOUT_S - 20) * 1000 }),
        )
        .await
        .map_err(|e| e.to_string())?;
    if r["status"] == "busy" {
        let (verdict, looping) = decide_busy(
            &state.looping,
            r["running"].as_str().unwrap_or("a build"),
            r["waited_s"].as_u64().unwrap_or(0),
        );
        save_state(&file, &key, HookState { looping, ..state });
        return Ok(verdict);
    }
    if r["status"] != "ok" {
        return Ok(Verdict::Allow); // not this folder's run
    }
    let problems = r["problems"].as_array().cloned().unwrap_or_default();
    // AUD-P1-7: problems the user sent with "Send to agent" pass the loop guard
    let sent_by_user = r["flagged"].as_array().is_some_and(|f| !f.is_empty());
    let saves = r["saves"].as_u64();
    if r["epoch"].as_u64() != Some(state.epoch) {
        state.looping.saves = None; // another Core start counts from zero
    }
    let (verdict, looping, gave_up) = if sent_by_user && !problems.is_empty() {
        let l = Loop {
            stuck: 1,
            last: signature(&problems),
            busy: 0,
            left: false,
            ..state.looping.clone()
        };
        (Verdict::Continue(report(&problems)), l, None)
    } else {
        decide(&problems, &state.looping, saves)
    };
    // AG-01: the user's mode and cap (a problem the user sent always goes through)
    let (verdict, mut looping) =
        govern_send(&mut core, client, verdict, looping, sent_by_user, &problems).await;
    if !problems.is_empty() {
        // let go with problems left (given up, or held back by the user's settings): quiet until
        // a file is saved, so a prompt that changes nothing does not start the loop again
        looping.left = !matches!(verdict, Verdict::Continue(_));
        looping.saves = saves;
    }
    if let Some(why) = gave_up {
        tell_gave_up(&mut core, client, why, &problems).await;
    }
    save_state(
        &file,
        &key,
        HookState {
            cursor: r["cursor"].as_u64().unwrap_or(state.cursor),
            epoch: r["epoch"].as_u64().unwrap_or(0),
            looping,
        },
    );
    Ok(verdict)
}

/// Says on the home screen why the agent was let go.
async fn tell_gave_up(
    core: &mut tumr_api::client::Client,
    client: &str,
    why: GaveUp,
    problems: &[Value],
) {
    let name = crate::agent_clients::find(client).map_or(client, |c| c.name);
    let first = problems
        .first()
        .and_then(|p| p["msg"].as_str())
        .unwrap_or("a problem");
    let _ = core
        .call_raw(
            methods::AGENT_NOTE,
            json!({ "kind": "gave_up", "message": why.message(name, first) }),
        )
        .await;
}

// ---- AG-01: the user's limits on the loop ------------------------------------------------------

/// Applies the user's loop settings to a send-back and counts it.
async fn govern_send(
    core: &mut tumr_api::client::Client,
    client: &str,
    verdict: Verdict,
    mut looping: Loop,
    sent_by_user: bool,
    problems: &[Value],
) -> (Verdict, Loop) {
    if !matches!(verdict, Verdict::Continue(_)) {
        if problems.is_empty() {
            looping.sends = 0;
        }
        return (verdict, looping);
    }
    if sent_by_user {
        looping.sends += 1;
        return (verdict, looping);
    }
    let settings: tumr_api::methods::LoopSettings = core
        .call_raw(methods::AGENT_LOOP, json!({ "client": client }))
        .await
        .ok()
        .and_then(|v| serde_json::from_value(v).ok())
        .unwrap_or_default();
    let name = crate::agent_clients::find(client).map_or(client, |c| c.name);
    let first = problems
        .first()
        .map(|p| {
            let f = p["at"].as_str().unwrap_or("");
            let m = p["msg"].as_str().unwrap_or("a problem");
            if f.is_empty() {
                m.to_string()
            } else {
                format!("{f}: {m}")
            }
        })
        .unwrap_or_default();
    match govern(&settings, name, looping.sends, &first) {
        Govern::Send => {
            looping.sends += 1;
            (verdict, looping)
        }
        Govern::Stop(note) => {
            if let Some(message) = note {
                let _ = core
                    .call_raw(
                        methods::AGENT_NOTE,
                        json!({ "kind": "gave_up", "message": message }),
                    )
                    .await;
            }
            (Verdict::Allow, looping)
        }
        Govern::Ask(action, detail) => {
            let allowed = core
                .call_raw(
                    methods::AGENT_LOOP_ASK,
                    json!({ "action": action, "detail": detail }),
                )
                .await
                .is_ok();
            if allowed {
                looping.sends += 1;
                (verdict, looping)
            } else {
                (Verdict::Allow, looping)
            }
        }
    }
}

/// What the user's loop settings make of a send-back the loop wants to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Govern {
    /// Send the agent back.
    Send,
    /// Let the agent stop; the text (if any) goes to the home screen's feed.
    Stop(Option<String>),
    /// Ask the user first: (action, detail) for the approval card.
    Ask(String, String),
}

/// The decision for one send-back. `sends` = send-backs already made for this prompt.
#[must_use]
pub fn govern(
    s: &tumr_api::methods::LoopSettings,
    name: &str,
    sends: u32,
    first_problem: &str,
) -> Govern {
    if s.mode == "off" {
        return Govern::Stop(None);
    }
    if sends >= s.cap {
        return Govern::Stop(Some(format!(
            "Stopped sending {name} back after {sends} send-back{} for this prompt (your limit is {}); the problems are still in Problems",
            if sends == 1 { "" } else { "s" },
            s.cap
        )));
    }
    if s.mode == "ask" {
        return Govern::Ask(
            format!("send {name} back to fix the app"),
            first_problem.to_string(),
        );
    }
    Govern::Send
}

// ---- during the turn (AUD-P1-32) ------------------------------------------------------------

/// Seconds Claude Code gives the after-edit hook; it never waits for a build.
pub const AFTER_EDIT_TIMEOUT_S: u64 = 10;
/// The edit tools after which Claude Code runs the after-edit hook.
pub const EDIT_TOOLS: &str = "Edit|MultiEdit|Write|NotebookEdit";

/// Claude Code's way to add text to the agent's context after a tool call.
#[must_use]
pub fn after_edit_output(report: &str) -> String {
    json!({ "hookSpecificOutput": { "hookEventName": "PostToolUse", "additionalContext": report } })
        .to_string()
}

/// `tumr agent hook claude-code --after-edit`: the stop hook only speaks when the agent ends its
/// turn; this one runs after each file edit and passes on problems the running app shows *now*
/// (from earlier saves). It does not wait for a build, does not count toward the stop hook's
/// rounds, leaves the fix feed alone (`probe`) and says each set of problems once.
pub async fn run_after_edit(target: &CoreTarget, client: &str) -> ExitCode {
    let mut raw = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut raw);
    let input: Value = serde_json::from_str(raw.trim_start_matches('\u{feff}')).unwrap_or_default();
    match after_edit(target, client, &input).await {
        Ok(Some(report)) => println!("{}", after_edit_output(&report)),
        Ok(None) => {}
        Err(e) => eprintln!("tumr agent hook: {e}"),
    }
    ExitCode::SUCCESS
}

async fn after_edit(
    target: &CoreTarget,
    client: &str,
    input: &Value,
) -> Result<Option<String>, String> {
    if client != "claude-code" {
        return Err(format!("--after-edit is for claude-code, not '{client}'"));
    }
    let project = match project_from_input(input) {
        Some(p) => p,
        None => std::env::current_dir().map_err(|e| e.to_string())?,
    };
    let Ok(token) = std::fs::read_to_string(token_path(target, client)) else {
        return Ok(None);
    };
    let Some(mut core) = target.connect_as(token.trim()).await? else {
        return Ok(None);
    };
    let file = state_file(target);
    let key = format!("{}#edit", state_key(client, &project));
    let seen = load_states(&file).get(&key).cloned().unwrap_or_default();
    let r = core
        .call_raw(
            methods::AGENT_CHECK,
            json!({ "project": project.display().to_string(), "since": 0,
                    "timeout_ms": 0, "probe": true }),
        )
        .await
        .map_err(|e| e.to_string())?;
    if r["status"] != "ok" {
        return Ok(None); // a build runs: its result comes at a later edit or the end of the turn
    }
    let problems = r["problems"].as_array().cloned().unwrap_or_default();
    let sig = signature(&problems);
    if problems.is_empty() || sig == seen.looping.last {
        if problems.is_empty() && !seen.looping.last.is_empty() {
            save_state(&file, &key, HookState::default());
        }
        return Ok(None);
    }
    save_state(
        &file,
        &key,
        HookState {
            looping: Loop {
                last: sig,
                ..Loop::default()
            },
            ..HookState::default()
        },
    );
    Ok(Some(format!(
        "While you work: the running app shows these problems from your earlier saves.\n{}",
        report(&problems)
    )))
}

/// The after-edit handler for Claude Code (`PostToolUse`, edit tools only).
#[must_use]
pub fn claude_after_edit_handler(exe: &str) -> Value {
    json!({ "type": "command", "command": exe,
            "args": ["agent", "hook", "claude-code", "--after-edit"],
            "timeout": AFTER_EDIT_TIMEOUT_S })
}

// ---- the hook entry in each client's config -------------------------------------------------

/// The hook handler for Claude Code (exec form: no shell, so the path needs no quoting).
#[must_use]
pub fn claude_handler(exe: &str) -> Value {
    json!({ "type": "command", "command": exe, "args": ["agent", "hook", "claude-code"],
            "timeout": HOOK_TIMEOUT_S })
}

/// The hook handler for Codex (a command line).
#[must_use]
pub fn codex_handler(exe: &str) -> Value {
    json!({ "type": "command", "command": format!("\"{exe}\" agent hook codex"),
            "timeout": HOOK_TIMEOUT_S })
}

/// The hook entry for Grok Build (run through PowerShell on Windows: `&` calls a quoted path).
#[must_use]
pub fn cursor_entry(exe: &str) -> Value {
    json!({ "command": format!("& '{}' agent hook cursor", exe.replace('\'', "''")),
            "timeout": HOOK_TIMEOUT_S, "loop_limit": Value::Null })
}

/// The Stop handler for Antigravity (a command line run through `cmd.exe` on Windows).
#[must_use]
pub fn antigravity_handler(exe: &str) -> Value {
    json!({ "type": "command", "command": format!("\"{exe}\" agent hook antigravity"),
            "timeout": HOOK_TIMEOUT_S })
}

/// The Stop entry for GitHub Copilot in VS Code (its `powershell` command runs on Windows).
#[must_use]
pub fn vscode_entry(exe: &str) -> Value {
    json!({ "type": "command",
            "powershell": format!("& '{}' agent hook vscode", exe.replace('\'', "''")),
            "timeoutSec": HOOK_TIMEOUT_S })
}

/// A handler or entry written by setup (its command runs `agent hook`).
fn is_ours(h: &Value) -> bool {
    let in_args = h["args"]
        .as_array()
        .is_some_and(|a| a.len() >= 2 && a[0] == "agent" && a[1] == "hook");
    let runs_hook = |f: &str| h[f].as_str().is_some_and(|c| c.contains(" agent hook "));
    in_args || runs_hook("command") || runs_hook("powershell")
}

/// The programs our hooks in this settings file start (exec form: `command` plus `args`).
#[must_use]
pub fn programs(v: &Value) -> Vec<String> {
    match v {
        Value::Object(o) => {
            let own = (is_ours(v) && o.contains_key("args"))
                .then(|| v["command"].as_str().map(String::from))
                .flatten();
            own.into_iter()
                .chain(o.values().flat_map(programs))
                .collect()
        }
        Value::Array(a) => a.iter().flat_map(programs).collect(),
        _ => Vec::new(),
    }
}

fn parse(old: Option<&str>, path: &str) -> Result<Value, String> {
    let v: Value = match old {
        Some(t) if !t.trim().is_empty() => {
            serde_json::from_str(t.trim_start_matches('\u{feff}'))
                .map_err(|e| format!("{path} is not valid JSON ({e}); fix it first"))?
        }
        _ => json!({}),
    };
    if v.is_object() {
        Ok(v)
    } else {
        Err(format!("{path} is not a JSON object"))
    }
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}

/// The `hooks` object of `v` (created when missing).
fn hooks_of(v: &mut Value) -> &mut Map<String, Value> {
    if !v["hooks"].is_object() {
        v["hooks"] = json!({});
    }
    v["hooks"].as_object_mut().expect("just made an object")
}

/// Removes our handlers from `hooks.<event>`; drops what is left empty. Returns whether the
/// whole file is now empty (only `version` left for Grok Build).
fn strip(v: &mut Value, event: &str, grouped: bool) -> bool {
    let hooks = hooks_of(v);
    if let Some(list) = hooks.get_mut(event).and_then(Value::as_array_mut) {
        if grouped {
            for g in list.iter_mut() {
                if let Some(hs) = g["hooks"].as_array_mut() {
                    hs.retain(|h| !is_ours(h));
                }
            }
            list.retain(|g| g["hooks"].as_array().is_none_or(|hs| !hs.is_empty()));
        } else {
            list.retain(|h| !is_ours(h));
        }
        if list.is_empty() {
            hooks.remove(event);
        }
    }
    if hooks.is_empty() {
        if let Some(o) = v.as_object_mut() {
            o.remove("hooks");
        }
    }
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| k == "version"))
}

/// The config of `client` with our stop hook set (any older one replaced; the rest kept).
pub fn hooks_set(client: &str, old: Option<&str>, path: &str, exe: &str) -> Result<String, String> {
    let mut v = parse(old, path)?;
    if client == "antigravity" {
        strip_named(&mut v);
        if let Some(o) = v.as_object_mut() {
            o.insert("tumr".into(), json!({ "Stop": [antigravity_handler(exe)] }));
        }
    } else if client == "cursor" || client == "vscode" {
        let event = if client == "cursor" { "stop" } else { "Stop" };
        strip(&mut v, event, false);
        if v.get("version").is_none() {
            if let Some(o) = v.as_object_mut() {
                // `version` first, as in Grok Build's own examples
                let mut n = Map::new();
                n.insert("version".into(), json!(1));
                n.extend(std::mem::take(o));
                *o = n;
            }
        }
        let hooks = hooks_of(&mut v);
        let list = hooks.entry(event).or_insert_with(|| json!([]));
        if let Some(a) = list.as_array_mut() {
            a.push(if client == "cursor" {
                cursor_entry(exe)
            } else {
                vscode_entry(exe)
            });
        }
    } else {
        strip(&mut v, "Stop", true);
        strip(&mut v, "PostToolUse", true);
        let handler = if client == "codex" {
            codex_handler(exe)
        } else {
            claude_handler(exe)
        };
        let hooks = hooks_of(&mut v);
        let list = hooks.entry("Stop").or_insert_with(|| json!([]));
        if let Some(a) = list.as_array_mut() {
            a.push(json!({ "hooks": [handler] }));
        }
        // AUD-P1-32: Claude Code also hears about problems during its turn, after each edit
        if client == "claude-code" {
            let list = hooks.entry("PostToolUse").or_insert_with(|| json!([]));
            if let Some(a) = list.as_array_mut() {
                a.push(json!({ "matcher": EDIT_TOOLS, "hooks": [claude_after_edit_handler(exe)] }));
            }
        }
    }
    Ok(pretty(&v))
}

/// Antigravity's `hooks.json`: names at the top level, each `{ "Stop": [handler, …], … }`.
/// Takes our handlers out of every entry and drops entries left with nothing; `true` when the
/// file is now empty.
fn strip_named(v: &mut Value) -> bool {
    let Some(o) = v.as_object_mut() else {
        return false;
    };
    for e in o.values_mut() {
        if let Some(list) = e.get_mut("Stop").and_then(Value::as_array_mut) {
            list.retain(|h| !is_ours(h));
            if list.is_empty() {
                if let Some(eo) = e.as_object_mut() {
                    eo.remove("Stop");
                }
            }
        }
    }
    o.retain(|_, e| {
        e.as_object()
            .is_none_or(|eo| eo.keys().any(|k| k != "enabled"))
    });
    o.is_empty()
}

/// The config without our stop hook; `None` when nothing else is left (the file was ours).
pub fn hooks_remove(client: &str, old: &str, path: &str) -> Result<Option<String>, String> {
    let mut v = parse(Some(old), path)?;
    if client == "antigravity" {
        return Ok(if strip_named(&mut v) {
            None
        } else {
            Some(pretty(&v))
        });
    }
    let (event, grouped) = match client {
        "cursor" => ("stop", false),
        "vscode" => ("Stop", false),
        _ => ("Stop", true),
    };
    if client == "claude-code" {
        strip(&mut v, "PostToolUse", true);
    }
    Ok(if strip(&mut v, event, grouped) {
        None
    } else {
        Some(pretty(&v))
    })
}

/// Whether `text` (Claude Code settings) has our after-edit hook (AUD-P1-32).
#[must_use]
pub fn has_after_edit_hook(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return false;
    };
    v["hooks"]["PostToolUse"].as_array().is_some_and(|l| {
        l.iter().any(|g| {
            g["hooks"].as_array().is_some_and(|hs| {
                hs.iter().any(|h| {
                    is_ours(h)
                        && h["args"]
                            .as_array()
                            .is_some_and(|a| a.iter().any(|x| x == "--after-edit"))
                })
            })
        })
    })
}

/// Whether `text` (a hooks config) has our stop hook.
#[must_use]
pub fn has_hook(text: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(text.trim_start_matches('\u{feff}')) else {
        return false;
    };
    let hooks = &v["hooks"];
    // Antigravity: named entries at the top level, each with its own `Stop` list
    let named = v.as_object().is_some_and(|o| {
        o.values()
            .any(|e| e["Stop"].as_array().is_some_and(|l| l.iter().any(is_ours)))
    });
    let grouped = named
        || hooks["Stop"].as_array().is_some_and(|l| {
            l.iter().any(|g| {
                g["hooks"]
                    .as_array()
                    .is_some_and(|hs| hs.iter().any(is_ours))
            })
        });
    // Grok Build (`stop`) and GitHub Copilot (`Stop`): flat lists of entries
    grouped
        || ["stop", "Stop"]
            .iter()
            .any(|e| hooks[*e].as_array().is_some_and(|l| l.iter().any(is_ours)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tumr_mcp::fix_loop::STUCK_LIMIT;

    const EXE: &str = r"C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime\tumr.exe";

    fn build_problem() -> Value {
        json!({ "fp": "ab12", "category": "build", "at": "app/src/main/java/x/MainActivity.kt:12",
                "msg": "Unresolved reference 'foo'.", "count": 1 })
    }

    #[test]
    fn project_folder_comes_from_cwd_or_cursor_roots() {
        assert_eq!(
            project_from_input(&json!({ "cwd": r"D:\work\app" })),
            Some(PathBuf::from(r"D:\work\app"))
        );
        assert_eq!(
            project_from_input(&json!({ "workspace_roots": ["/d:/work/app"] })),
            Some(PathBuf::from(r"d:\work\app"))
        );
        assert_eq!(project_from_input(&json!({})), None);
    }

    #[test]
    fn the_loop_goes_on_until_fixed_and_stops_on_a_stuck_problem() {
        let p = [build_problem()];
        let (v, mut l, gave_up) = decide(&p, &Loop::default(), None);
        let Verdict::Continue(text) = &v else {
            panic!("{v:?}")
        };
        assert!(text.contains("build error at app/src/main/java/x/MainActivity.kt:12"));
        assert!(text.contains("[fp ab12]") && text.contains("get_diagnostic"));
        assert!(gave_up.is_none() && l.stuck == 1);
        // the same problem: reported again up to STUCK_LIMIT times in a row
        for n in 2..=STUCK_LIMIT {
            let (v, next, g) = decide(&p, &l, None);
            assert!(matches!(v, Verdict::Continue(_)) && g.is_none() && next.stuck == n);
            l = next;
        }
        // then the loop gives up once, and stays quiet while nothing changes
        let (v, next, g) = decide(&p, &l, None);
        assert!(v == Verdict::Allow && g == Some(GaveUp::Stuck));
        let (v, after, g) = decide(&p, &next, None);
        assert!(v == Verdict::Allow && g.is_none() && after.stuck > STUCK_LIMIT);
        // progress (another problem) starts the count again
        let mut other = build_problem();
        other["fp"] = json!("cd34");
        let (v, l2, _) = decide(&[other], &after, None);
        assert!(matches!(v, Verdict::Continue(_)) && l2.stuck == 1);
        // fixed: the agent stops, the loop resets
        assert_eq!(
            decide(&[], &l2, None),
            (Verdict::Allow, Loop::default(), None)
        );
    }

    /// LOOP-07: a report the agent answers without saving a file is not repeated.
    #[test]
    fn the_loop_stops_when_the_agent_changed_nothing() {
        let p = [build_problem()];
        let (_, mut l, _) = decide(&p, &Loop::default(), Some(4));
        l.saves = Some(4); // the report was sent
        let (v, l, why) = decide(&p, &l, Some(4));
        assert!(v == Verdict::Allow && why == Some(GaveUp::NothingChanged));
        // said once, and quiet while nothing is saved
        let (v, l, why) = decide(&p, &l, Some(4));
        assert!(v == Verdict::Allow && why.is_none());
        // a save: the agent works on it again
        let (v, l, _) = decide(&p, &l, Some(5));
        assert!(matches!(v, Verdict::Continue(_)) && l.stuck == 2 && !l.left);
        // another problem counts without a save (a crash after a tap)
        let mut other = build_problem();
        other["fp"] = json!("cd34");
        let l = Loop {
            saves: Some(5),
            ..l
        };
        assert!(matches!(
            decide(&[other], &l, Some(5)).0,
            Verdict::Continue(_)
        ));
        // an older Core has no counter
        assert!(matches!(decide(&p, &l, None).0, Verdict::Continue(_)));
    }

    /// LOOP-07: the loop belongs to one prompt. After it gave up, a prompt that changes nothing
    /// leaves the old problem alone; one that changes the code gets all its tries again.
    #[test]
    fn a_new_prompt_starts_the_loop_only_when_it_changes_the_code() {
        let p = [build_problem()];
        let given_up = Loop {
            stuck: STUCK_LIMIT + 1,
            last: signature(&p),
            saves: Some(9),
            left: true,
            sends: 10,
            ..Loop::default()
        };
        let question = start_turn(given_up);
        let (v, l, why) = decide(&p, &question, Some(9));
        assert!(v == Verdict::Allow && why.is_none(), "nothing changed");
        let (v, l, why) = decide(&p, &start_turn(l), Some(10));
        assert!(matches!(v, Verdict::Continue(_)) && why.is_none());
        assert!(l.stuck == 1 && l.sends == 0, "all tries again");
    }

    /// LOOP-07: two errors that take turns are no progress.
    #[test]
    fn the_loop_stops_when_the_agent_goes_in_circles() {
        let set = |fp: &str| {
            let mut p = build_problem();
            p["fp"] = json!(fp);
            [p]
        };
        let mut l = Loop::default();
        for fp in ["a", "b", "a", "b"] {
            let (v, next, why) = decide(&set(fp), &l, None);
            assert!(matches!(v, Verdict::Continue(_)) && why.is_none(), "{fp}");
            l = next;
        }
        let (v, next, why) = decide(&set("a"), &l, None);
        assert!(v == Verdict::Allow && why == Some(GaveUp::Circles));
        // a new turn of the user starts over, a new problem each time never counts as a circle
        let l = start_turn(next);
        assert!(l.history.is_empty() && l.sends == 0);
        let mut l = l;
        for fp in ["c", "d", "e", "f", "g", "h"] {
            let (v, next, _) = decide(&set(fp), &l, None);
            assert!(matches!(v, Verdict::Continue(_)), "{fp}");
            l = next;
        }
    }

    #[test]
    fn a_turn_of_the_user_is_told_from_a_send_back() {
        assert!(new_turn(&json!({ "stop_hook_active": false })));
        assert!(!new_turn(&json!({ "stop_hook_active": true })));
        assert!(new_turn(&json!({ "loop_count": 0 })));
        assert!(!new_turn(&json!({ "loop_count": 2 })));
        assert!(!new_turn(&json!({ "cwd": "D:/x" })));
    }

    #[test]
    fn the_loop_state_survives_the_file() {
        let dir = std::env::temp_dir().join(format!("tumr-hook-state-{}", std::process::id()));
        let file = dir.join("s.json");
        let looping = Loop {
            stuck: 2,
            last: "a".into(),
            busy: 1,
            sends: 3,
            saves: Some(7),
            left: true,
            history: vec!["a".into(), "b".into()],
        };
        let state = HookState {
            cursor: 1,
            epoch: 2,
            looping,
        };
        save_state(&file, "k", state.clone());
        assert_eq!(load_states(&file).get("k"), Some(&state));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_long_build_sends_the_agent_to_wait_a_few_times() {
        let mut l = Loop::default();
        for _ in 0..BUSY_LIMIT {
            let (v, next) = decide_busy(&l, "a build or reload", 590);
            let Verdict::Continue(text) = &v else {
                panic!("{v:?}")
            };
            assert!(text.contains("wait_for_app") && text.contains("10 min"));
            l = next;
        }
        assert_eq!(decide_busy(&l, "a build", 590).0, Verdict::Allow);
    }

    #[test]
    fn each_client_gets_its_own_output() {
        let v = Verdict::Continue("fix it".into());
        let claude: Value = serde_json::from_str(&output("claude-code", &v).unwrap()).unwrap();
        assert_eq!(claude, json!({ "decision": "block", "reason": "fix it" }));
        let codex: Value = serde_json::from_str(&output("codex", &v).unwrap()).unwrap();
        assert_eq!(codex["decision"], "block");
        let cursor: Value = serde_json::from_str(&output("cursor", &v).unwrap()).unwrap();
        assert_eq!(cursor, json!({ "followup_message": "fix it" }));
        assert_eq!(output("claude-code", &Verdict::Allow), None);
        assert_eq!(output("cursor", &Verdict::Allow).as_deref(), Some("{}"));
    }

    #[test]
    fn claude_and_codex_hooks_are_added_replaced_and_removed() {
        let old = r#"{"permissions":{"allow":["Bash(ls)"]},"hooks":{"Stop":[{"hooks":[{"type":"command","command":"echo other"}]}]}}"#;
        for client in ["claude-code", "codex"] {
            let once = hooks_set(client, Some(old), "f", EXE).unwrap();
            let twice = hooks_set(client, Some(&once), "f", EXE).unwrap();
            assert_eq!(once, twice, "a re-run changes nothing");
            assert!(has_hook(&once));
            let v: Value = serde_json::from_str(&once).unwrap();
            assert_eq!(
                v["hooks"]["Stop"].as_array().unwrap().len(),
                2,
                "other hook kept"
            );
            assert_eq!(v["permissions"]["allow"][0], "Bash(ls)");
            let back = hooks_remove(client, &once, "f").unwrap().unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&back).unwrap(),
                serde_json::from_str::<Value>(old).unwrap()
            );
            // a file that held only our hook goes away
            let ours = hooks_set(client, None, "f", EXE).unwrap();
            assert_eq!(hooks_remove(client, &ours, "f").unwrap(), None);
        }
        let claude: Value =
            serde_json::from_str(&hooks_set("claude-code", None, "f", EXE).unwrap()).unwrap();
        let h = &claude["hooks"]["Stop"][0]["hooks"][0];
        assert_eq!(h["command"], EXE);
        assert_eq!(h["args"], json!(["agent", "hook", "claude-code"]));
        // AUD-P1-32: Claude Code also gets the after-edit hook; Codex has no such event
        let post = &claude["hooks"]["PostToolUse"][0];
        assert_eq!(post["matcher"], EDIT_TOOLS);
        assert_eq!(
            post["hooks"][0]["args"],
            json!(["agent", "hook", "claude-code", "--after-edit"])
        );
        assert!(has_after_edit_hook(&claude.to_string()));
        let out: Value = serde_json::from_str(&after_edit_output("fix x")).unwrap();
        assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PostToolUse");
        assert_eq!(out["hookSpecificOutput"]["additionalContext"], "fix x");
        let codex: Value =
            serde_json::from_str(&hooks_set("codex", None, "f", EXE).unwrap()).unwrap();
        assert_eq!(
            codex["hooks"]["Stop"][0]["hooks"][0]["command"],
            format!("\"{EXE}\" agent hook codex")
        );
        assert!(codex["hooks"].get("PostToolUse").is_none());
    }

    #[test]
    fn cursor_hook_is_added_replaced_and_removed() {
        let once = hooks_set("cursor", None, "f", EXE).unwrap();
        assert!(
            once.trim_start().starts_with("{\n  \"version\": 1"),
            "{once}"
        );
        assert_eq!(hooks_set("cursor", Some(&once), "f", EXE).unwrap(), once);
        let v: Value = serde_json::from_str(&once).unwrap();
        let e = &v["hooks"]["stop"][0];
        assert_eq!(e["command"], format!("& '{EXE}' agent hook cursor"));
        assert_eq!(e["loop_limit"], Value::Null);
        assert_eq!(hooks_remove("cursor", &once, "f").unwrap(), None);
        let other = r#"{"version":1,"hooks":{"afterFileEdit":[{"command":"fmt.ps1"}]}}"#;
        let with = hooks_set("cursor", Some(other), "f", EXE).unwrap();
        let back = hooks_remove("cursor", &with, "f").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            serde_json::from_str::<Value>(other).unwrap()
        );
        assert!(!has_hook(other));
    }

    #[test]
    fn antigravity_hook_is_added_replaced_and_removed() {
        let once = hooks_set("antigravity", None, "f", EXE).unwrap();
        assert_eq!(
            hooks_set("antigravity", Some(&once), "f", EXE).unwrap(),
            once
        );
        let v: Value = serde_json::from_str(&once).unwrap();
        let h = &v["tumr"]["Stop"][0];
        assert_eq!(h["command"], format!("\"{EXE}\" agent hook antigravity"));
        assert_eq!(h["timeout"], HOOK_TIMEOUT_S);
        assert!(has_hook(&once));
        assert_eq!(hooks_remove("antigravity", &once, "f").unwrap(), None);
        // another tool's hooks, one of them sharing an entry with an old copy of ours
        let other = r#"{"lint":{"PostToolUse":[{"matcher":"","hooks":[{"command":"lint.cmd"}]}]},"mine":{"Stop":[{"command":"x.cmd"}]}}"#;
        let with = hooks_set("antigravity", Some(other), "f", EXE).unwrap();
        assert!(has_hook(&with));
        let back = hooks_remove("antigravity", &with, "f").unwrap().unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&back).unwrap(),
            serde_json::from_str::<Value>(other).unwrap()
        );
        assert!(!has_hook(other));
    }

    #[test]
    fn antigravity_gets_a_decision_and_its_workspace() {
        let stop: Value =
            serde_json::from_str(&output("antigravity", &Verdict::Allow).unwrap()).unwrap();
        assert_eq!(stop, json!({ "decision": "stop" }));
        let go: Value = serde_json::from_str(
            &output("antigravity", &Verdict::Continue("fix it".into())).unwrap(),
        )
        .unwrap();
        assert_eq!(go, json!({ "decision": "continue", "reason": "fix it" }));
        // as the Antigravity App sends it (checked live 2026-11-19): empty cwd, forward slashes
        assert_eq!(
            project_from_input(&json!({ "cwd": "", "workspacePaths": ["D:/work/app"] })),
            Some(PathBuf::from(r"D:\work\app"))
        );
        assert_eq!(
            project_from_input(&json!({ "cwd": "", "workspacePaths": [] })),
            None
        );
        assert_eq!(
            project_from_input(&json!({ "workspacePaths": ["file:///d%3A/work/my%20app"] })),
            Some(PathBuf::from(r"d:\work\my app"))
        );
    }
}

#[cfg(test)]
mod loop_limit_tests {
    use super::*;
    use tumr_api::methods::LoopSettings;

    fn s(mode: &str, cap: u32) -> LoopSettings {
        LoopSettings {
            mode: mode.into(),
            cap,
        }
    }

    #[test]
    fn modes_and_cap() {
        // Auto sends; Off never; Ask asks
        assert_eq!(govern(&s("auto", 10), "Codex", 0, "x"), Govern::Send);
        assert_eq!(govern(&s("off", 10), "Codex", 0, "x"), Govern::Stop(None));
        assert!(matches!(
            govern(&s("ask", 10), "Codex", 0, "x"),
            Govern::Ask(..)
        ));
        // the cap stops even an Auto loop whose problems keep changing
        assert!(matches!(
            govern(&s("auto", 3), "Codex", 3, "x"),
            Govern::Stop(Some(_))
        ));
        assert_eq!(govern(&s("auto", 3), "Codex", 2, "x"), Govern::Send);
    }
}
