//! `tumr mcp` (MCP-001 / MCP-006): the MCP server on stdin/stdout for one agent, connected to
//! the Core's named pipe with that agent's own client token (`tumr agent setup` writes it).
//!
//! PLUG-002 (owner decision 2026-11-20, "auto-connect + notice"): an agent plugin starts this
//! server before `tumr agent setup` ever ran. Without a token it creates the agent's client
//! itself (default scopes, never admin) and puts "<agent> connected" on the home screen. A client
//! the user disconnected in the app ([`off_path`]) is not recreated.
//!
//! PLUG-004 (owner decision 2026-11-20, dock right): the first `run_project` of an agent opens
//! the phone window docked to the right edge, like `tumr run`; a window that is already open stays
//! where it is.
//! Only MCP messages go to stdout; diagnostics go to stderr. Ending this process (the agent
//! quits or is killed) leaves the Core, the device and the running app untouched.

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tumr_api::client::Client;
use tumr_api::methods;
use tumr_mcp::{Core, Server};

use crate::core_process::CoreTarget;
use crate::fail;

/// Token file of an agent client.
pub fn token_path(target: &CoreTarget, name: &str) -> PathBuf {
    target
        .paths
        .agent_tokens_dir()
        .join(format!("{name}.token"))
}

/// Marker written when the user disconnects an agent in the app: `tumr mcp` then leaves it
/// disconnected instead of recreating its client.
pub fn off_path(target: &CoreTarget, name: &str) -> PathBuf {
    target.paths.agent_tokens_dir().join(format!("{name}.off"))
}

/// The token of `client`, created on first use (PLUG-002). `Err` explains what the user can do.
async fn token_or_connect(target: &CoreTarget, client: &str) -> Result<String, String> {
    let path = token_path(target, client);
    if let Ok(t) = std::fs::read_to_string(&path) {
        return Ok(t.trim().to_string());
    }
    if off_path(target, client).is_file() {
        return Err(format!(
            "'{client}' was disconnected in Toolchain Universal Mobile Runtime; connect it again on its Agents page (or `tumr agent add {client}`)"
        ));
    }
    let scopes: Vec<String> = crate::agent_cmd::AGENT_SCOPES
        .iter()
        .map(ToString::to_string)
        .collect();
    crate::agent_cmd::ensure_client(target, client, &scopes)
        .await
        .map_err(|e| format!("cannot connect '{client}' to the runtime: {e}"))?;
    let name = crate::agent_clients::find(client).map_or(client, |c| c.name);
    let _ = crate::agent_cmd::call(
        target,
        methods::AGENT_NOTE,
        json!({ "kind": "connected", "message": format!("{name} connected itself through its plugin") }),
    )
    .await;
    std::fs::read_to_string(&path)
        .map(|t| t.trim().to_string())
        .map_err(|e| format!("{}: {e}", path.display()))
}

/// The Core through the pipe, reconnecting once if the Core restarted.
struct PipeCore {
    target: CoreTarget,
    token: String,
    client: Option<Client>,
    /// The phone window was opened (or found open) for this agent session.
    window: bool,
}

impl PipeCore {
    async fn client(&mut self) -> Result<&mut Client, String> {
        if self.client.is_none() {
            self.client = Some(self.target.connect_or_start_as(&self.token).await?);
        }
        self.client
            .as_mut()
            .ok_or_else(|| "not connected".to_string())
    }
}

impl Core for PipeCore {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        if method == methods::PROJECT_RUN && !self.window {
            self.window = true;
            if let Err(e) = crate::preview_cmd::open_window(&self.target, "right").await {
                eprintln!("tumr mcp: phone window: {e}");
            }
        }
        for attempt in 0..2 {
            let c = self.client().await?;
            match c.call_raw(method, params.clone()).await {
                Ok(v) => return Ok(v),
                Err(tumr_api::client::ClientError::Rpc(e)) => {
                    return Err(format!(
                        "[{}] {}",
                        tumr_mcp::code_word(e.code, &e.message),
                        e.message
                    ));
                }
                Err(e) if attempt == 0 => {
                    eprintln!("tumr mcp: connection lost ({e}); reconnecting");
                    self.client = None;
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("the Runtime Core is not reachable".into())
    }
}

/// TMW-06: TUMR Mate has a release, or somebody installed it from a file (before the first release).
fn mate_at_hand(target: &CoreTarget) -> bool {
    tumr_resolver::pack::Pack::bundled().is_ok_and(|p| p.mate.is_some())
        || target.paths.root().join("mate-apk.txt").is_file()
}

pub async fn run(target: &CoreTarget, client: &str) -> ExitCode {
    let token = match token_or_connect(target, client).await {
        Ok(t) => t,
        Err(e) => return fail(&e),
    };
    let mut server = Server::new(PipeCore {
        target: target.clone(),
        token,
        client: None,
        window: false,
    });
    server.mate = mate_at_hand(target);
    // LOOP-09: Codex's stop hook cannot reach the runtime with its Windows sandbox on, this server
    // can: wait_for_app tells it whether the task is finished. CON-014: `grok` in the terminal
    // ignores what a stop hook prints (the desktop app does not; there the hook finds a clean app)
    if matches!(client, "codex" | "cursor") {
        let name = crate::agent_clients::find(client).map_or(client, |c| c.name);
        server.fix.agent = Some((client.to_string(), name.to_string()));
    }
    // log in now so a bad token is reported at once (the agent shows the server as failed)
    if let Err(e) = server.core.client().await {
        return fail(&format!("cannot reach the Runtime Core as '{client}': {e}"));
    }
    // OPT-119: tools that only read answer on a connection of their own while another tool runs
    let core = PipeCore {
        target: target.clone(),
        token: server.core.token.clone(),
        client: None,
        window: true,
    };
    let out = Out::default();
    let (beside, mut asked) = tokio::sync::mpsc::unbounded_channel::<(Value, tumr_mcp::Like)>();
    let answers = out.clone();
    let side = tokio::spawn(async move {
        let mut core = Some(core);
        while let Some((msg, like)) = asked.recv().await {
            let Some(c) = core.take() else { return };
            let mut server = Server::beside(c, &like);
            if let Some(r) = server.handle(&msg).await {
                answers.send(&r).await;
            }
            core = Some(server.core);
        }
    });
    let ended = serve(&mut server, &beside, &out).await;
    // what was asked before the input ended still gets its answer
    drop(beside);
    let _ = side.await;
    ended
}

/// The answers to the agent, one line each.
#[derive(Debug, Clone)]
struct Out(std::sync::Arc<tokio::sync::Mutex<tokio::io::Stdout>>);

impl Default for Out {
    fn default() -> Self {
        Self(std::sync::Arc::new(tokio::sync::Mutex::new(
            tokio::io::stdout(),
        )))
    }
}

impl Out {
    /// False when the agent went away.
    async fn send(&self, r: &Value) -> bool {
        let mut text = serde_json::to_string(r).unwrap_or_default();
        text.push('\n');
        let mut out = self.0.lock().await;
        out.write_all(text.as_bytes()).await.is_ok() && out.flush().await.is_ok()
    }
}

fn parse(line: &str) -> Result<Value, Value> {
    serde_json::from_str(line).map_err(|e| {
        json!({ "jsonrpc": "2.0", "id": null,
            "error": { "code": -32700, "message": format!("parse error: {e}") } })
    })
}

/// Reads the agent's messages and answers them in order; while a tool runs, those that only read
/// go to `beside`.
async fn serve(
    server: &mut Server<PipeCore>,
    beside: &tokio::sync::mpsc::UnboundedSender<(Value, tumr_mcp::Like)>,
    out: &Out,
) -> ExitCode {
    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut waiting = std::collections::VecDeque::<Value>::new();
    let mut open = true;
    loop {
        let msg = if let Some(m) = waiting.pop_front() {
            m
        } else if open {
            match lines.next_line().await {
                Ok(Some(l)) if l.trim().is_empty() => continue,
                Ok(Some(l)) => match parse(&l) {
                    Ok(m) => m,
                    Err(e) => {
                        if !out.send(&e).await {
                            return ExitCode::SUCCESS;
                        }
                        continue;
                    }
                },
                Ok(None) => return ExitCode::SUCCESS,
                Err(e) => return fail(&format!("stdin: {e}")),
            }
        } else {
            return ExitCode::SUCCESS;
        };
        let same = server.like();
        let reads = msg["params"]["name"] == "wait_for_app" || tumr_mcp::answers_beside(&msg);
        let mut cancelled = false;
        let mut stop = false;
        let reply = {
            let handling = server.handle(&msg);
            tokio::pin!(handling);
            loop {
                tokio::select! {
                    r = &mut handling => break r,
                    line = lines.next_line(), if open => {
                        let next = match line {
                            Ok(Some(l)) if l.trim().is_empty() => continue,
                            Ok(Some(l)) => parse(&l),
                            _ => { open = false; continue; }
                        };
                        match next {
                            Err(e) => { out.send(&e).await; }
                            Ok(m) => if let Some(id) = tumr_mcp::cancels(&m) {
                                waiting.retain(|w| w.get("id") != Some(id));
                                if msg.get("id") == Some(id) {
                                    cancelled = true;
                                    // a wait ends at once; what changes something runs to its end
                                    if reads { stop = true; break None; }
                                }
                            } else if tumr_mcp::answers_beside(&m) {
                                let _ = beside.send((m, same));
                            } else {
                                waiting.push_back(m);
                            }
                        }
                    }
                }
            }
        };
        if stop {
            // the Core still answers the call that was left: not on this connection any more
            server.core.client = None;
        }
        if let Some(r) = reply.filter(|_| !cancelled) {
            if !out.send(&r).await {
                return ExitCode::SUCCESS; // the agent went away
            }
        }
    }
}
