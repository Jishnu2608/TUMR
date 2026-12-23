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
//!   back as long as the app has problems and they change. Only when the same set of problems is
//!   reported [`STUCK_LIMIT`] times in a row does the hook let the agent stop, and it says so on
//!   the home screen. A problem the user sends with "Send to agent" always goes through.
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

use crate::core_process::CoreTarget;
use crate::mcp_cmd::token_path;

/// Reports of the same problems in a row before the hook lets the agent stop.
pub const STUCK_LIMIT: u32 = 5;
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

/// The problems as a sorted list of fingerprints: the same set again means no progress.
#[must_use]
pub fn signature(problems: &[Value]) -> String {
    let mut v: Vec<&str> = problems
        .iter()
        .map(|p| p["fp"].as_str().unwrap_or("?"))
        .collect();
    v.sort_unstable();
    v.dedup();
    v.join(",")
}

/// Where the loop stands for one agent and project.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Loop {
    /// Reports in a row of the problem set [`Loop::last`] (above [`STUCK_LIMIT`]: given up).
    pub stuck: u32,
    /// [`signature`] of the last report.
    pub last: String,
    /// "Still building" answers in a row.
    pub busy: u32,
    /// AG-01: send-backs in a row since the agent last stopped with no problems.
    pub sends: u32,
    /// AG-01: the agent's token total when this run of send-backs began (0 = not known).
    pub tokens_start: u64,
}

/// The verdict for these problems after `prev`; also whether the loop gives up now (once).
/// Each change of the problem set starts the count again: the agent is making progress.
#[must_use]
pub fn decide(problems: &[Value], prev: &Loop) -> (Verdict, Loop, bool) {
    if problems.is_empty() {
        return (Verdict::Allow, Loop::default(), false);
    }
    let last = signature(problems);
    let stuck = if last == prev.last { prev.stuck + 1 } else { 1 };
    let next = Loop {
        stuck,
        last,
        busy: 0,
        ..prev.clone()
    };
    if stuck > STUCK_LIMIT {
        // given up on this set; quiet until the problems change
        let gave_up = prev.stuck == STUCK_LIMIT;
        return (Verdict::Allow, next, gave_up);
    }
    (Verdict::Continue(report(problems)), next, false)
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
         code as off limits or it cannot be fixed in the code; then say why in one line. After \
         five reports of the same problem the runtime stops asking and tells the user.",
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
                                tokens_start: n("tokens_start"),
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
                        "sends": s.looping.sends, "tokens_start": s.looping.tokens_start }),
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
    let state = load_states(&file).get(&key).cloned().unwrap_or_default();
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
    let (verdict, looping, gave_up) = if sent_by_user && !problems.is_empty() {
        let l = Loop {
            stuck: 1,
            last: signature(&problems),
            busy: 0,
            ..state.looping.clone()
        };
        (Verdict::Continue(report(&problems)), l, false)
    } else {
        decide(&problems, &state.looping)
    };
    // AG-01: the user's mode, cap and fix budget (a problem the user sent always goes through)
    let (verdict, looping) = govern_send(
        &mut core,
        client,
        input,
        verdict,
        looping,
        sent_by_user,
        &problems,
    )
    .await;
    if gave_up {
        let name = crate::agent_clients::find(client).map_or(client, |c| c.name);
        let first = problems[0]["msg"].as_str().unwrap_or("a problem");
        let _ = core
            .call_raw(
                methods::AGENT_NOTE,
                json!({ "kind": "gave_up", "message": format!(
                    "Stopped sending {name} back: the same problem came {STUCK_LIMIT} times in a row ({first})") }),
            )
            .await;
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

// ---- AG-01: the user's limits on the loop ------------------------------------------------------

/// Applies the user's loop settings to a send-back; counts send-backs and tokens.
async fn govern_send(
    core: &mut tumr_api::client::Client,
    client: &str,
    input: &Value,
    verdict: Verdict,
    mut looping: Loop,
    sent_by_user: bool,
    problems: &[Value],
) -> (Verdict, Loop) {
    if !matches!(verdict, Verdict::Continue(_)) {
        if problems.is_empty() {
            looping.sends = 0;
            looping.tokens_start = 0;
        }
        return (verdict, looping);
    }
    let tokens = input["transcript_path"]
        .as_str()
        .and_then(|p| transcript_tokens(Path::new(p)));
    if looping.sends == 0 {
        looping.tokens_start = tokens.unwrap_or(0);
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
    let used = tokens
        .filter(|_| looping.tokens_start > 0)
        .map(|t| t.saturating_sub(looping.tokens_start));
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
    match govern(&settings, name, looping.sends, used, &first) {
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

/// Rounds `n` thousand tokens for people ("180k").
fn k(n: u64) -> String {
    if n >= 10_000 {
        format!("{}k", n / 1000)
    } else {
        n.to_string()
    }
}

/// The decision for one send-back. `sends` = send-backs already made in this run, `used` =
/// tokens the agent used since the run began (when its conversation file says so).
#[must_use]
pub fn govern(
    s: &tumr_api::methods::LoopSettings,
    name: &str,
    sends: u32,
    used: Option<u64>,
    first_problem: &str,
) -> Govern {
    if s.mode == "off" {
        return Govern::Stop(None);
    }
    if sends >= s.cap {
        return Govern::Stop(Some(format!(
            "Stopped sending {name} back after {sends} send-backs in a row (your limit is {}); the problems are still in Problems",
            s.cap
        )));
    }
    let budget_ask = |text: String| {
        Govern::Ask(
            format!("let {name} keep fixing ({text})"),
            first_problem.to_string(),
        )
    };
    match used {
        Some(used) if s.budget_tokens > 0 && used * 10 >= s.budget_tokens * 9 => {
            return budget_ask(format!(
                "it has used about {} of your {} token fix budget on this error",
                k(used),
                k(s.budget_tokens)
            ));
        }
        _ => {}
    }
    if s.budget_sends > 0 && (s.budget_tokens == 0 || used.is_none()) {
        let next = sends + 1;
        if u64::from(next) * 10 >= u64::from(s.budget_sends) * 9 {
            return budget_ask(format!(
                "this is send-back {next} of your fix budget of {}",
                s.budget_sends
            ));
        }
    }
    if s.mode == "ask" {
        return Govern::Ask(
            format!("send {name} back to fix the app"),
            first_problem.to_string(),
        );
    }
    Govern::Send
}

/// AG-01: the tokens an agent has used so far in this conversation, from the conversation file
/// its hook names (`transcript_path`): Claude Code records `usage` on each reply (input, output
/// and cache-creation tokens are counted; cache reads are cheap and left out), Codex logs a
/// running `total_token_usage`. `None` when the file is missing or says nothing about tokens.
#[must_use]
pub fn transcript_tokens(path: &Path) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut claude = 0u64;
    let mut codex = 0u64;
    for line in text.lines() {
        let Ok(v) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let u = &v["message"]["usage"];
        if u.is_object() {
            let n = |f: &str| u[f].as_u64().unwrap_or(0);
            claude += n("input_tokens") + n("output_tokens") + n("cache_creation_input_tokens");
        }
        if let Some(t) = v["payload"]["info"]["total_token_usage"]["total_tokens"].as_u64() {
            codex = codex.max(t);
        }
    }
    let total = claude.max(codex);
    (total > 0).then_some(total)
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
        let (v, mut l, gave_up) = decide(&p, &Loop::default());
        let Verdict::Continue(text) = &v else {
            panic!("{v:?}")
        };
        assert!(text.contains("build error at app/src/main/java/x/MainActivity.kt:12"));
        assert!(text.contains("[fp ab12]") && text.contains("get_diagnostic"));
        assert!(!gave_up && l.stuck == 1);
        // the same problem: reported again up to STUCK_LIMIT times in a row
        for n in 2..=STUCK_LIMIT {
            let (v, next, g) = decide(&p, &l);
            assert!(matches!(v, Verdict::Continue(_)) && !g && next.stuck == n);
            l = next;
        }
        // then the loop gives up once, and stays quiet while nothing changes
        let (v, next, g) = decide(&p, &l);
        assert!(v == Verdict::Allow && g);
        let (v, after, g) = decide(&p, &next);
        assert!(v == Verdict::Allow && !g && after.stuck > STUCK_LIMIT);
        // progress (another problem) starts the count again
        let mut other = build_problem();
        other["fp"] = json!("cd34");
        let (v, l2, _) = decide(&[other], &after);
        assert!(matches!(v, Verdict::Continue(_)) && l2.stuck == 1);
        // fixed: the agent stops, the loop resets
        assert_eq!(decide(&[], &l2), (Verdict::Allow, Loop::default(), false));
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

    fn s(mode: &str, cap: u32, tokens: u64, sends: u32) -> LoopSettings {
        LoopSettings {
            mode: mode.into(),
            cap,
            budget_tokens: tokens,
            budget_sends: sends,
        }
    }

    #[test]
    fn modes_cap_and_budget() {
        // Auto sends; Off never; Ask asks
        assert_eq!(
            govern(&s("auto", 10, 0, 0), "Codex", 0, None, "x"),
            Govern::Send
        );
        assert_eq!(
            govern(&s("off", 10, 0, 0), "Codex", 0, None, "x"),
            Govern::Stop(None)
        );
        assert!(matches!(
            govern(&s("ask", 10, 0, 0), "Codex", 0, None, "x"),
            Govern::Ask(..)
        ));
        // the cap stops even an Auto loop whose problems keep changing
        assert!(matches!(
            govern(&s("auto", 3, 0, 0), "Codex", 3, None, "x"),
            Govern::Stop(Some(_))
        ));
        assert_eq!(
            govern(&s("auto", 3, 0, 0), "Codex", 2, None, "x"),
            Govern::Send
        );
        // token budget: ask from 90 %
        assert_eq!(
            govern(
                &s("auto", 10, 200_000, 0),
                "Claude Code",
                1,
                Some(179_000),
                "x"
            ),
            Govern::Send
        );
        match govern(
            &s("auto", 10, 200_000, 0),
            "Claude Code",
            1,
            Some(181_000),
            "x",
        ) {
            Govern::Ask(a, _) => assert!(a.contains("181k of your 200k"), "{a}"),
            g => panic!("{g:?}"),
        }
        // send-back budget for agents without token counts: the 9th of 10 asks
        assert_eq!(
            govern(&s("auto", 20, 0, 10), "Grok Build", 7, None, "x"),
            Govern::Send
        );
        assert!(matches!(
            govern(&s("auto", 20, 0, 10), "Grok Build", 8, None, "x"),
            Govern::Ask(..)
        ));
        // a token budget with no token count falls back to the send-back budget
        assert!(matches!(
            govern(&s("auto", 20, 200_000, 10), "Grok Build", 8, None, "x"),
            Govern::Ask(..)
        ));
    }

    #[test]
    fn tokens_from_claude_code_and_codex_transcripts() {
        let dir = std::env::temp_dir().join(format!("tumr-tokens-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let claude = dir.join("c.jsonl");
        std::fs::write(&claude, concat!(
            r#"{"type":"user","message":{"content":"hi"}}"#, "\n",
            r#"{"type":"assistant","message":{"usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":10,"cache_read_input_tokens":9999}}}"#, "\n",
            r#"{"type":"assistant","message":{"usage":{"input_tokens":20,"output_tokens":5}}}"#, "\n",
        )).unwrap();
        assert_eq!(transcript_tokens(&claude), Some(185));
        let codex = dir.join("x.jsonl");
        std::fs::write(&codex, concat!(
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":1200}}}}"#, "\n",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"total_tokens":3400}}}}"#, "\n",
        )).unwrap();
        assert_eq!(transcript_tokens(&codex), Some(3400));
        assert_eq!(transcript_tokens(&dir.join("none.jsonl")), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
