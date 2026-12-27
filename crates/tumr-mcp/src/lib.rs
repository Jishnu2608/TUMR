//! MCP server of the Toolchain Universal Mobile Runtime (Phase 6).
//!
//! * MCP-001 / MCP-006: the Model Context Protocol over stdio (newline-delimited JSON-RPC 2.0):
//!   `initialize`, `ping`, `tools/list`, `tools/call`. `tumr mcp` connects it to the Core's named
//!   pipe with the agent's own client token (its scopes and grants apply).
//! * MCP-002: the tool catalogue ([`tools`]) mapped onto Core API methods; `runtime_status`
//!   keeps a cursor so each call returns only what changed (digest ≤ 1 KB).
//! * MCP-005: [`instructions`] — sent to the agent at `initialize`, and written as a skill /
//!   `AGENTS.md` section by `tumr agent setup`.
//!
//! Generic over [`Core`] so the protocol and the tools are tested without a running Core.

pub mod fix_loop;
pub mod instructions;
pub mod schema;
pub mod tools;

use std::future::Future;

use serde_json::{json, Value};

/// Protocol versions this server speaks (newest first).
pub const PROTOCOL_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What the server needs from the Runtime Core.
pub trait Core {
    /// One Core API call; errors as text (shown to the agent).
    fn call(&mut self, method: &str, params: Value) -> impl Future<Output = Result<Value, String>>;

    /// Reads a file the Core wrote (screenshots).
    fn read_file(&self, path: &str) -> Result<Vec<u8>, String> {
        std::fs::read(path).map_err(|e| format!("{path}: {e}"))
    }
}

/// One MCP session (one agent process).
#[derive(Debug)]
pub struct Server<C> {
    pub core: C,
    /// TMW-06: TUMR Mate is out, or one was installed from a file: its tools are listed.
    pub mate: bool,
    /// The last `runtime_status` cursor.
    pub cursor: Option<String>,
    /// LOOP-09: the fix loop inside `wait_for_app`.
    pub fix: fix_loop::ToolLoop,
    version: &'static str,
}

/// OPT-119: see [`Server::like`].
#[derive(Debug, Clone, Copy)]
pub struct Like {
    mate: bool,
    version: &'static str,
}

/// OPT-119: whether a message can be answered while a tool runs: `ping`, the list of the tools, and
/// tools that only read. Everything that changes something keeps its order.
#[must_use]
pub fn answers_beside(msg: &Value) -> bool {
    match msg["method"].as_str() {
        Some("ping" | "tools/list") => msg.get("id").is_some(),
        Some("tools/call") => {
            msg.get("id").is_some()
                && tools::answers_beside(msg["params"]["name"].as_str().unwrap_or(""))
        }
        _ => false,
    }
}

/// OPT-119: the request a `notifications/cancelled` is about.
#[must_use]
pub fn cancels(msg: &Value) -> Option<&Value> {
    (msg["method"] == "notifications/cancelled").then(|| &msg["params"]["requestId"])
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

#[allow(clippy::needless_pass_by_value)] // moved into the json! value
fn result(id: &Value, r: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": r })
}

impl<C: Core> Server<C> {
    /// Structured results (`outputSchema` / `structuredContent`) need protocol 2025-06-18+.
    fn structured(&self) -> bool {
        self.version >= "2025-06-18"
    }

    pub fn new(core: C) -> Self {
        Self {
            core,
            mate: false,
            cursor: None,
            fix: fix_loop::ToolLoop::default(),
            version: PROTOCOL_VERSIONS[0],
        }
    }

    /// OPT-119: what a second server on its own connection needs to answer like this one.
    #[must_use]
    pub fn like(&self) -> Like {
        Like {
            mate: self.mate,
            version: self.version,
        }
    }

    /// OPT-119: a server next to another one; only for messages that [`answers_beside`].
    pub fn beside(core: C, like: &Like) -> Self {
        let mut s = Self::new(core);
        s.mate = like.mate;
        s.version = like.version;
        s
    }

    /// Handles one message; `None` for notifications (nothing to send back).
    pub async fn handle(&mut self, msg: &Value) -> Option<Value> {
        let id = msg.get("id")?.clone();
        let Some(method) = msg["method"].as_str() else {
            return Some(error(&id, -32600, "not a request"));
        };
        let params = &msg["params"];
        Some(match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or("");
                self.version = PROTOCOL_VERSIONS
                    .iter()
                    .find(|v| **v == asked)
                    .copied()
                    .unwrap_or(PROTOCOL_VERSIONS[0]);
                result(
                    &id,
                    json!({
                        "protocolVersion": self.version,
                        "capabilities": { "tools": { "listChanged": false } },
                        "serverInfo": { "name": "tumr", "title": "Toolchain Universal Mobile Runtime", "version": env!("CARGO_PKG_VERSION") },
                        "instructions": (if self.fix.agent.as_ref().is_some_and(|a| a.0 == "codex") {
                            format!("{}{}", instructions::FINISH_FIRST, instructions::INSTRUCTIONS)
                        } else {
                            instructions::INSTRUCTIONS.to_string()
                        }) + if self.mate { instructions::MATE } else { "" },
                    }),
                )
            }
            "ping" => result(&id, json!({})),
            "tools/list" => {
                // CODEMODE-01: output schemas exist from protocol 2025-06-18 on
                let mut list = tools::catalogue(self.mate);
                if !self.structured() {
                    for t in &mut list {
                        if let Some(o) = t.as_object_mut() {
                            o.remove("outputSchema");
                        }
                    }
                }
                result(&id, json!({ "tools": list }))
            }
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                let args = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !tools::exists(name, self.mate) {
                    return Some(error(&id, -32602, &format!("unknown tool '{name}'")));
                }
                // CODEMODE-01: the result's JSON as `structuredContent` (matching the tool's
                // `outputSchema`), and failures with a stable error code a script can branch on
                let r = match tools::run(self, name, &args).await {
                    Ok(content) => {
                        let structured = content
                            .iter()
                            .rev()
                            .filter(|c| c["type"] == "text")
                            .find_map(|c| serde_json::from_str::<Value>(c["text"].as_str()?).ok())
                            .filter(Value::is_object);
                        let mut r = json!({ "content": content, "isError": false });
                        if let Some(mut v) = structured.filter(|_| self.structured()) {
                            let left_out = schema::fit(&mut v, &tools::output_schema(name));
                            if !left_out.is_empty() {
                                // stdout is the protocol; clients show stderr in their MCP log
                                eprintln!(
                                    "tumr: {name}: left out of the structured answer: {}",
                                    left_out.join(", ")
                                );
                            }
                            r["structuredContent"] = v;
                        }
                        r
                    }
                    Err(text) => {
                        let (code, message) = error_code(&text);
                        let mut r = json!({
                            "content": [tools::text(&format!("[{code}] {message}"))],
                            "isError": true,
                        });
                        if self.structured() {
                            r["structuredContent"] =
                                json!({ "error": { "code": code, "message": message } });
                        }
                        r
                    }
                };
                result(&id, r)
            }
            other => error(&id, -32601, &format!("method not found: {other}")),
        })
    }
}

/// CODEMODE-01: the stable error code of a failed tool call, from a `[code] message` prefix
/// (set by `tumr mcp` from the Core's error code, or by the tool for bad input); `failed` otherwise.
#[must_use]
pub fn error_code(text: &str) -> (String, String) {
    if let Some(rest) = text.strip_prefix('[') {
        if let Some((code, message)) = rest.split_once("] ") {
            if !code.is_empty() && code.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                return (code.to_string(), message.to_string());
            }
        }
    }
    ("failed".to_string(), text.to_string())
}

/// CODEMODE-01: the stable word for a Core error (`tumr_api::rpc::codes`), so scripts can tell a
/// refusal by the user from a missing device or a busy runtime.
#[must_use]
pub fn code_word(rpc_code: i64, message: &str) -> &'static str {
    match rpc_code {
        -32003 if message.contains("declined") => "declined",
        -32003 if message.contains("no answer") => "approval_timeout",
        -32003 => "forbidden",
        -32002 => "unauthenticated",
        -32602..=-32600 => "invalid_input",
        -32011 => "busy",
        -32012 => "disk_space",
        -32013 => "unavailable",
        -32014 => "untrusted",
        -32015 => "tools_missing",
        -32010 => "licence_required",
        _ => "failed",
    }
}

/// Standard base64 (RFC 4648) for image content.
#[must_use]
pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
