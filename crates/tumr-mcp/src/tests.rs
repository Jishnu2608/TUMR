#![allow(clippy::unused_async_trait_impl, clippy::needless_pass_by_value)]

use std::collections::VecDeque;
use std::fmt::Write as _;

use serde_json::{json, Value};

use crate::{base64, tools, Core, Server, PROTOCOL_VERSIONS};

/// Records calls and answers from a queue.
#[derive(Default)]
struct Fake {
    calls: Vec<(String, Value)>,
    answers: VecDeque<Result<Value, String>>,
}

impl Core for Fake {
    async fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.calls.push((method.to_string(), params));
        self.answers.pop_front().unwrap_or(Ok(json!({})))
    }

    fn read_file(&self, _path: &str) -> Result<Vec<u8>, String> {
        Ok(b"\x89PNG".to_vec())
    }
}

fn server(answers: Vec<Result<Value, String>>) -> Server<Fake> {
    Server::new(Fake {
        calls: Vec::new(),
        answers: answers.into(),
    })
}

fn call(tool: &str, args: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/call", "params": { "name": tool, "arguments": args } })
}

#[tokio::test]
async fn initialize_negotiates_the_version_and_sends_instructions() {
    let mut s = server(vec![]);
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }))
        .await
        .unwrap();
    assert_eq!(r["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(r["result"]["serverInfo"]["name"], "tumr");
    assert!(r["result"]["capabilities"]["tools"].is_object());
    assert!(r["result"]["instructions"]
        .as_str()
        .unwrap()
        .contains("runtime_status"));
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "initialize", "params": { "protocolVersion": "1999-01-01" } }))
        .await
        .unwrap();
    assert_eq!(
        r["result"]["protocolVersion"], PROTOCOL_VERSIONS[0],
        "unknown version → ours"
    );
    // notifications get no answer; unknown methods an error
    assert!(s
        .handle(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))
        .await
        .is_none());
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 3, "method": "resources/list" }))
        .await
        .unwrap();
    assert_eq!(r["error"]["code"], -32601);
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 4, "method": "ping" }))
        .await
        .unwrap();
    assert_eq!(r["result"], json!({}));
}

#[tokio::test]
async fn the_catalogue_is_well_formed() {
    let mut s = server(vec![]);
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .await
        .unwrap();
    let list = r["result"]["tools"].as_array().unwrap();
    assert_eq!(list.len(), 34);
    for t in list {
        let name = t["name"].as_str().unwrap();
        assert!(
            name.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{name}"
        );
        assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        assert!(t["description"].as_str().unwrap().len() > 15, "{name}");
        assert!(t["annotations"]["readOnlyHint"].is_boolean());
    }
    let r = s.handle(&call("no_such_tool", json!({}))).await.unwrap();
    assert_eq!(r["error"]["code"], -32602);
}

/// TMW-06: TUMR Mate's tools are there only when it is.
#[tokio::test]
async fn a_project_opens_in_tumr_mate() {
    let names = |r: &Value| -> Vec<String> {
        let all = r["result"]["tools"].as_array().unwrap().iter();
        all.map(|t| t["name"].as_str().unwrap().to_string())
            .collect()
    };
    let list = json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" });
    let mut s = server(vec![
        Ok(
            json!({ "answer": "limited", "opens": true, "kind": "expo", "project": "C:/p",
            "reasons": [{ "text": "Push messages do not arrive", "file": "package.json", "route": "limited" }] }),
        ),
        Ok(
            json!({ "status": "needs_choice", "choice": { "reason": "limits", "message": "parts of it will not work there",
            "reasons": [{ "text": "Push messages do not arrive", "file": "package.json", "route": "limited" }] } }),
        ),
        Ok(
            json!({ "status": "running", "adapter": "react-native", "package": "com.tumr.mate", "route": "preview", "seconds": 4.2 }),
        ),
    ]);
    assert!(!names(&s.handle(&list).await.unwrap()).contains(&"check_project".to_string()));
    let r = s
        .handle(&call("check_project", json!({ "path": "C:/p" })))
        .await;
    assert_eq!(r.unwrap()["error"]["code"], -32602);
    s.mate = true;
    let r = s.handle(&list).await.unwrap();
    assert!(names(&r).contains(&"check_project".to_string()));
    let all = r["result"]["tools"].as_array().unwrap();
    let run = all.iter().find(|t| t["name"] == "run_project").unwrap();
    assert!(run["inputSchema"]["properties"]["route"].is_object());

    let r = s
        .handle(&call("check_project", json!({ "path": "C:/p" })))
        .await
        .unwrap();
    assert!(r.to_string().contains("Push messages do not arrive"));
    let args = json!({ "path": "C:/p", "route": "preview" });
    let r = s.handle(&call("run_project", args)).await.unwrap();
    let t = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(t.contains("needs_choice") && t.contains("ask"), "{t}");
    let args = json!({ "path": "C:/p", "route": "preview", "accept_limits": true });
    let r = s.handle(&call("run_project", args)).await.unwrap();
    assert!(r.to_string().contains("TUMR Mate"));
    let (method, sent) = s.core.calls.last().unwrap();
    assert_eq!(method, "project.run");
    assert_eq!(
        (&sent["route"], &sent["accept_limits"]),
        (&json!("preview"), &json!(true))
    );
}

/// The website's MCP reference reads the committed tool list (CI has no `tumr.exe` to ask).
/// `TUMR_BLESS=1 cargo test -p tumr-mcp site_tool_list` rewrites it.
#[test]
fn site_tool_list_is_current() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../webapp/frontend/content/mcp-tools.json");
    let want = serde_json::to_string_pretty(&crate::tools::catalogue(false)).unwrap() + "\n";
    if std::env::var_os("TUMR_BLESS").is_some() {
        std::fs::write(&path, &want).unwrap();
    }
    // compared as JSON values: the key order depends on serde_json's features in this build
    let have: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_default())
            .unwrap_or_default();
    assert_eq!(
        have,
        serde_json::Value::Array(crate::tools::catalogue(false)),
        "webapp/frontend/content/mcp-tools.json is out of date: run TUMR_BLESS=1 cargo test -p tumr-mcp site_tool_list"
    );
}

#[tokio::test]
async fn runtime_status_keeps_its_cursor() {
    let mut s = server(vec![
        Ok(json!({ "cursor": "3.7", "hint": "x" })),
        Ok(json!({ "cursor": "4.9", "hint": "y" })),
        Ok(json!({ "cursor": "4.9", "hint": "z" })),
    ]);
    s.handle(&call("runtime_status", json!({}))).await.unwrap();
    let r = s.handle(&call("runtime_status", json!({}))).await.unwrap();
    assert_eq!(r["result"]["isError"], false);
    s.handle(&call("runtime_status", json!({ "reset": true })))
        .await
        .unwrap();
    let since: Vec<Value> = s
        .core
        .calls
        .iter()
        .map(|(_, p)| p["since"].clone())
        .collect();
    assert_eq!(since, [Value::Null, json!("3.7"), Value::Null]);
    assert_eq!(s.cursor.as_deref(), Some("4.9"));
}

#[tokio::test]
async fn tools_map_onto_core_methods() {
    let cases: Vec<(&str, Value, &str, Value)> = vec![
        (
            "tap",
            json!({"x": 10, "y": 20}),
            "device.input",
            json!({"action": "tap", "x": 10, "y": 20}),
        ),
        (
            "type_text",
            json!({"text": "hi"}),
            "device.input",
            json!({"action": "text", "text": "hi"}),
        ),
        (
            "press_key",
            json!({"key": "back"}),
            "device.input",
            json!({"action": "key", "key": "back"}),
        ),
        (
            "reload",
            json!({}),
            "project.reload",
            json!({"kind": "hot"}),
        ),
        (
            "reload",
            json!({"kind": "full"}),
            "project.reload",
            json!({"kind": "full"}),
        ),
        (
            "run_project",
            json!({"path": "C:/p"}),
            "project.run",
            json!({"path": "C:/p", "profile": null, "device": null, "module": null, "watch": true, "answer_after_ms": 50_000}),
        ),
        (
            "run_tests",
            json!({"path": "C:/p"}),
            "project.test",
            json!({"path": "C:/p", "module": null, "answer_after_ms": 50_000}),
        ),
        (
            "add_device_size",
            json!({"name": "nba", "width": 1080, "height": 2340, "density": 400}),
            "device.size_add",
            json!({"name": "nba", "width": 1080, "height": 2340, "density": 400}),
        ),
        (
            "remove_device_size",
            json!({"name": "nba"}),
            "device.size_remove",
            json!({"name": "nba"}),
        ),
        (
            "switch_device",
            json!({"profile": "large"}),
            "session.start",
            json!({"profile": "large"}),
        ),
        (
            "get_diagnostic",
            json!({"fingerprint": "ab"}),
            "diagnostics.get",
            json!({"fingerprint": "ab"}),
        ),
        ("stop_app", json!({}), "project.stop", json!({})),
    ];
    for (tool, args, method, params) in cases {
        let mut s = server(vec![]);
        s.handle(&call(tool, args)).await.unwrap();
        assert_eq!(s.core.calls[0], (method.to_string(), params), "{tool}");
    }
}

/// TB-74: a first build of 22 minutes left the agent and the owner without a word.
#[tokio::test]
async fn a_long_first_build_is_reported_and_its_failure_too() {
    let mut s = server(vec![
        Ok(json!({ "status": "busy", "running": "build (:app:x), 50 s so far", "waited_s": 50 })),
        Ok(json!({ "status": "not_running", "problems": [], "error": "'C:/p' has no app" })),
    ]);
    let r = s
        .handle(&call("run_project", json!({"path": "C:/p"})))
        .await
        .unwrap();
    assert_eq!(s.core.calls[0].1["answer_after_ms"], 50_000);
    let v = &r["result"]["structuredContent"];
    assert!(v["status"] == "busy" && v["running"].as_str().unwrap().contains(":app:x"));
    assert!(v["hint"].as_str().unwrap().contains("wait_for_app"));
    let r = s.handle(&call("wait_for_app", json!({}))).await.unwrap();
    let v = &r["result"]["structuredContent"];
    assert_eq!(v["error"], "'C:/p' has no app");
    assert!(v["hint"].as_str().unwrap().contains("the last run failed"));
}

#[tokio::test]
async fn errors_and_missing_arguments_are_tool_errors() {
    let mut s = server(vec![Err("needs the user's approval".into())]);
    let r = s
        .handle(&call("run_project", json!({"path": "C:/p"})))
        .await
        .unwrap();
    assert_eq!(r["result"]["isError"], true);
    // CODEMODE-01: an error without a known code is `failed`, with the code in the text too
    assert_eq!(r["result"]["structuredContent"]["error"]["code"], "failed");
    assert_eq!(
        r["result"]["content"][0]["text"],
        "[failed] needs the user's approval"
    );
    let r = s.handle(&call("tap", json!({"x": 1}))).await.unwrap();
    assert_eq!(r["result"]["isError"], true);
    assert!(r["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("'y'"));
}

#[tokio::test]
async fn screenshot_is_an_image_with_the_scale() {
    let mut s = server(vec![Ok(
        json!({ "path": "x.png", "width": 540, "height": 1200, "device_width": 1080, "device_height": 2400 }),
    )]);
    let r = s.handle(&call("screenshot", json!({}))).await.unwrap();
    let c = &r["result"]["content"];
    assert_eq!(c[0]["type"], "image");
    assert_eq!(c[0]["mimeType"], "image/png");
    assert_eq!(c[0]["data"], base64(b"\x89PNG"));
    assert!(c[1]["text"]
        .as_str()
        .unwrap()
        .contains("multiply image coordinates by 2.00"));
    // USB-601: on phones the Core refuses unless the app is in front
    assert_eq!(
        s.core.calls[0].1,
        json!({ "max_width": 540, "own_app_only": true })
    );
}

#[tokio::test]
async fn diagnostics_and_logs_are_compact() {
    let mut s = server(vec![
        Ok(
            json!({ "total": 1, "counts": {"build": 1}, "entries": [{ "fingerprint": "f1", "category": "build",
            "origin": "app", "file": "lib/main.dart", "line": 3, "message": "Expected ';'\nmore", "count": 2, "stack_frames": 0,
            "first_seen_ms": 1, "seq": 1 }] }),
        ),
        Ok(
            json!({ "lines": [{ "level": "E", "source": "logcat", "tag": "flutter", "text": "boom" }], "cursor": 1 }),
        ),
    ]);
    let r = s.handle(&call("get_diagnostics", json!({}))).await.unwrap();
    let t = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        t.contains("\"at\":\"lib/main.dart:3\"")
            && !t.contains("more")
            && !t.contains("first_seen"),
        "{t}"
    );
    let r = s.handle(&call("get_logs", json!({}))).await.unwrap();
    assert_eq!(
        r["result"]["structuredContent"]["lines"][0],
        json!({ "level": "E", "source": "logcat", "tag": "flutter", "text": "boom" })
    );
}

#[tokio::test]
async fn one_diagnostic_shows_the_code_around_it() {
    let mut s = server(vec![Ok(json!({
        "fingerprint": "f1", "category": "runtime", "origin": "app", "source": "react-native",
        "file": "App.tsx", "line": 80, "message": "Error: boom", "count": 1,
        "stack": ["at App (http://x/App.bundle:92:40)"],
        "code": { "first": 79, "line": 80, "lines": ["export default function App() {", "  throw new Error('boom');", "}"] }
    }))]);
    let r = s
        .handle(&call("get_diagnostic", json!({"fingerprint": "f1"})))
        .await
        .unwrap();
    let v = &r["result"]["structuredContent"];
    assert_eq!(v["at"], "App.tsx:80");
    assert_eq!(v["code"]["line"], 80);
    assert_eq!(v["code"]["lines"][1], "  throw new Error('boom');");
}

#[test]
fn base64_matches_rfc_4648_vectors() {
    for (i, o) in [
        ("", ""),
        ("f", "Zg=="),
        ("fo", "Zm8="),
        ("foo", "Zm9v"),
        ("foob", "Zm9vYg=="),
        ("fooba", "Zm9vYmE="),
        ("foobar", "Zm9vYmFy"),
    ] {
        assert_eq!(base64(i.as_bytes()), o);
    }
    assert!(tools::exists("runtime_status", false) && !tools::exists("shell", true));
}

/// USB-601: the device tools are read only, use opaque ids and pass the log-window note on.
#[tokio::test]
async fn device_tools_are_read_only_and_compact() {
    let mut s = server(vec![
        Ok(
            json!({ "registry": [{ "id": "d-0123456789ab", "kind": "usb", "status": "authorised",
            "model": "Pixel", "serial": "••••1234", "product": "x", "first_seen_unix": 1 }],
            "active": "d-0123456789ab", "notes": [] }),
        ),
        Ok(
            json!({ "device": "d-0123456789ab", "lines": [{ "level": "W", "tag": "Cam", "text": "busy" }],
            "cursor": 9, "streaming": true, "note": "This phone keeps only about 12 s of log" }),
        ),
    ]);
    let r = s.handle(&call("list_devices", json!({}))).await.unwrap();
    let t = r["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        t.contains("d-0123456789ab") && t.contains("••••1234") && !t.contains("product"),
        "{t}"
    );
    let r = s
        .handle(&call("device_logs", json!({ "level": "W" })))
        .await
        .unwrap();
    let t = r["result"]["content"][0]["text"].as_str().unwrap();
    let v = &r["result"]["structuredContent"];
    assert_eq!(v["lines"][0]["text"], "busy");
    assert!(
        v["note"].as_str().unwrap().starts_with("This phone keeps"),
        "{t}"
    );
    for name in [
        "list_devices",
        "device_info",
        "device_capabilities",
        "build_status",
        "device_logs",
        "app_permissions",
        "app_perf",
    ] {
        let t = crate::tools::catalogue(false)
            .into_iter()
            .find(|t| t["name"] == name)
            .unwrap();
        assert_eq!(t["annotations"]["readOnlyHint"], true, "{name}");
    }
}

/// USB-602: the mutating device tools call the right methods, deleting ones always confirm,
/// the package defaults to the running app's, and there is no shell tool.
#[tokio::test]
async fn mutating_tools_and_no_shell() {
    let mut s = server(vec![
        Ok(json!({ "run": { "package": "com.x.calc" } })),
        Ok(json!({ "serial": "d-0123456789ab", "package": "com.x.calc" })),
        Ok(json!({ "serial": "d-0123456789ab", "pid": 4242, "total_ms": 812 })),
    ]);
    let r = s.handle(&call("clear_app_data", json!({}))).await.unwrap();
    assert!(r["result"]["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("data cleared"));
    assert_eq!(s.core.calls[1].0, "app.clear_data");
    assert_eq!(
        s.core.calls[1].1,
        json!({ "package": "com.x.calc", "confirm": true })
    );
    s.handle(&call("restart_app", json!({ "package": "com.x.calc" })))
        .await
        .unwrap();
    assert_eq!(s.core.calls[2].0, "app.restart");
    assert_eq!(s.core.calls[2].1, json!({ "package": "com.x.calc" }));
    for t in crate::tools::catalogue(false) {
        let n = t["name"].as_str().unwrap();
        assert!(
            !["shell", "exec", "command", "adb"]
                .iter()
                .any(|w| n.contains(w)),
            "{n}"
        );
    }
}

/// CODEMODE-01: every tool declares an output schema, and a successful call returns
/// `structuredContent` whose top-level keys the schema names (what a generated type expects).
#[tokio::test]
async fn every_tool_has_an_output_schema_and_structured_results() {
    for t in crate::tools::catalogue(false) {
        let name = t["name"].as_str().unwrap();
        assert_eq!(t["outputSchema"]["type"], "object", "{name}");
    }
    let mut s = server(vec![
        Ok(
            json!({ "registry": [{ "id": "d-0123456789ab", "kind": "usb", "status": "authorised", "model": "Pixel", "serial": "••••1" }], "active": null, "notes": [] }),
        ),
        Ok(json!({})),
    ]);
    let r = s.handle(&call("list_devices", json!({}))).await.unwrap();
    let v = &r["result"]["structuredContent"];
    let schema = crate::tools::output_schema("list_devices");
    for k in v.as_object().unwrap().keys() {
        assert!(
            schema["properties"].get(k).is_some(),
            "list_devices: '{k}' not in the schema"
        );
    }
    assert_eq!(v["devices"][0]["device"], "d-0123456789ab");
    let r = s
        .handle(&call("tap", json!({ "x": 1, "y": 2 })))
        .await
        .unwrap();
    assert_eq!(
        r["result"]["structuredContent"],
        json!({ "done": "tap", "x": 1, "y": 2 })
    );
}

/// TB-39: strict clients (Grok Build) reject an answer whose value breaks the schema; these are
/// `null` while nothing happened yet, so the schema must allow it.
#[test]
fn values_that_can_be_empty_allow_null() {
    let null_ok = |tool: &str, path: &[&str]| {
        let mut v = crate::tools::output_schema(tool);
        for p in path {
            v = v["properties"][*p].clone();
        }
        v["type"]
            .as_array()
            .is_some_and(|t| t.iter().any(|x| x == "null"))
    };
    assert!(null_ok("runtime_status", &["last_event"]));
    assert!(null_ok("get_diagnostic", &["context"]));
}

/// CODEMODE-01: a script can tell a refusal by the user from a missing device or a busy runtime.
#[test]
fn errors_have_stable_codes() {
    assert_eq!(
        crate::code_word(-32003, "the user declined: clear app data"),
        "declined"
    );
    assert_eq!(
        crate::code_word(-32003, "no answer from the user within 120 s"),
        "approval_timeout"
    );
    assert_eq!(
        crate::code_word(-32013, "phone d-x is not connected"),
        "unavailable"
    );
    assert_eq!(crate::code_word(-32011, "busy"), "busy");
    assert_eq!(crate::code_word(-32602, "x"), "invalid_input");
    assert_eq!(
        crate::error_code("[declined] the user declined"),
        ("declined".to_string(), "the user declined".to_string())
    );
    assert_eq!(crate::error_code("plain").0, "failed");
}

/// CODEMODE-01: the catalogue turns into TypeScript declarations as a Code Mode client would
/// make them: every tool has an input and an output type, and nothing is left untyped.
#[test]
fn catalogue_generates_typescript_types() {
    fn ts(v: &Value) -> String {
        if let Some(any) = v["anyOf"].as_array() {
            return any.iter().map(ts).collect::<Vec<_>>().join(" | ");
        }
        let one = |t: &str| match t {
            "string" => v["enum"].as_array().map_or_else(
                || "string".to_string(),
                |e| {
                    e.iter()
                        .map(ToString::to_string)
                        .collect::<Vec<_>>()
                        .join(" | ")
                },
            ),
            "integer" | "number" => "number".to_string(),
            "boolean" => "boolean".to_string(),
            "null" => "null".to_string(),
            "array" => format!("Array<{}>", ts(&v["items"])),
            "object" => v["properties"].as_object().map_or_else(
                || "Record<string, unknown>".to_string(),
                |p| {
                    format!(
                        "{{ {} }}",
                        p.iter()
                            .map(|(k, x)| format!("{k}?: {}", ts(x)))
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                },
            ),
            other => panic!("untyped schema part: {other}"),
        };
        match &v["type"] {
            Value::String(t) => one(t),
            Value::Array(types) => types
                .iter()
                .map(|t| one(t.as_str().unwrap()))
                .collect::<Vec<_>>()
                .join(" | "),
            _ => panic!("schema without a type: {v}"),
        }
    }
    let mut out = String::new();
    for t in crate::tools::catalogue(false) {
        let name = t["name"].as_str().unwrap();
        assert!(
            t["description"].as_str().unwrap().len() < 700,
            "{name}: description too long for a type comment"
        );
        let _ = writeln!(
            out,
            "/** {} */\ndeclare function {name}(input: {}): Promise<{}>;\n",
            t["title"].as_str().unwrap(),
            ts(&t["inputSchema"]),
            ts(&t["outputSchema"])
        );
    }
    assert!(
        out.contains("declare function list_devices(input: {  }): Promise<{ "),
        "{out}"
    );
    assert!(
        out.contains(r#"status?: "ready" | "busy" | "not_running""#),
        "{out}"
    );
}

/// CODEMODE-01: clients on an older protocol get no output schemas or structured results.
#[tokio::test]
async fn older_protocols_get_plain_results() {
    let mut s = server(vec![Ok(json!({}))]);
    s.handle(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }))
        .await
        .unwrap();
    let r = s
        .handle(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .await
        .unwrap();
    assert!(r["result"]["tools"][0].get("outputSchema").is_none());
    let r = s
        .handle(&call("tap", json!({ "x": 1, "y": 2 })))
        .await
        .unwrap();
    assert!(r["result"].get("structuredContent").is_none());
}

// ---- LOOP-09: the fix loop inside wait_for_app --------------------------------------------------

#[allow(clippy::unnecessary_wraps)] // the shape of an answer of the Core
fn looked(saves: u64, cursor: u64, problems: Value) -> Result<Value, String> {
    Ok(
        json!({ "status": "ok", "problems": problems, "flagged": [], "cursor": cursor,
        "epoch": 7, "alive": true, "saves": saves, "waited_s": 1 }),
    )
}

fn crash(fp: &str, seq: u64) -> Value {
    json!({ "fp": fp, "category": "crash", "at": "a.kt:1", "msg": "boom", "seq": seq })
}

/// One `wait_for_app` call; the answer and what the Core was asked.
async fn wait(
    s: &mut Server<Fake>,
    answers: Vec<Result<Value, String>>,
) -> (Value, Vec<(String, Value)>) {
    s.core.answers = answers.into();
    s.core.calls.clear();
    let r = s.handle(&call("wait_for_app", json!({}))).await.unwrap();
    let text = r["result"]["content"][0]["text"].as_str().unwrap();
    (
        serde_json::from_str(text).unwrap(),
        std::mem::take(&mut s.core.calls),
    )
}

fn codex() -> Server<Fake> {
    let mut s = server(vec![]);
    s.fix.agent = Some(("codex".into(), "Codex".into()));
    s
}

const AUTO: &str = r#"{"mode":"auto","cap":10}"#;

#[allow(clippy::unnecessary_wraps)] // the shape of an answer of the Core
fn settings(text: &str) -> Result<Value, String> {
    Ok(serde_json::from_str(text).unwrap())
}

#[tokio::test]
async fn codex_is_told_the_last_step_first() {
    let hello = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} });
    let mut first = codex();
    let mut other = server(vec![]);
    let text = |r: Option<Value>| {
        r.unwrap()["result"]["instructions"]
            .as_str()
            .unwrap()
            .to_string()
    };
    assert!(text(first.handle(&hello).await).starts_with("Required last step"));
    assert!(text(other.handle(&hello).await).starts_with("Toolchain Universal"));
}

#[tokio::test]
async fn wait_for_app_keeps_codex_going_until_the_app_is_clean() {
    let mut s = codex();
    let (r, _) = wait(
        &mut s,
        vec![looked(1, 5, json!([crash("a", 5)])), settings(AUTO)],
    )
    .await;
    assert!(r["done"] == false && r["next"].as_str().unwrap().contains("Do not end your turn"));
    // asked again without a save: the same answer, and it does not count
    let (r, _) = wait(
        &mut s,
        vec![looked(1, 5, json!([crash("a", 5)])), settings(AUTO)],
    )
    .await;
    assert!(r["done"] == false && s.fix.looping.sends == 1);
    // saved, and the old crash did not come back: finished
    let (r, _) = wait(
        &mut s,
        vec![looked(2, 5, json!([crash("a", 5)])), settings(AUTO)],
    )
    .await;
    assert!(r["done"] == true && r["problems"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn wait_for_app_stops_codex_when_more_tries_do_not_help() {
    let mut s = codex();
    for n in 1..=5 {
        let (r, _) = wait(
            &mut s,
            vec![looked(n, n, json!([crash("a", n)])), settings(AUTO)],
        )
        .await;
        assert!(r["next"].as_str().unwrap().contains("Do not end"), "{n}");
    }
    let (r, calls) = wait(
        &mut s,
        vec![looked(6, 6, json!([crash("a", 6)])), settings(AUTO)],
    )
    .await;
    assert!(r["done"] == false && r["next"].as_str().unwrap().contains("Stop fixing"));
    let note = calls.iter().find(|c| c.0 == "agent.note").unwrap();
    assert!(note.1["message"].as_str().unwrap().contains("Codex back"));
    // still told to stop, and said once
    let (r, calls) = wait(
        &mut s,
        vec![looked(6, 6, json!([crash("a", 6)])), settings(AUTO)],
    )
    .await;
    assert!(r["next"].as_str().unwrap().contains("Stop fixing"));
    assert!(calls.iter().all(|c| c.0 != "agent.note"));
    // code saved later is new work
    let (r, _) = wait(
        &mut s,
        vec![looked(7, 7, json!([crash("a", 7)])), settings(AUTO)],
    )
    .await;
    assert!(r["next"].as_str().unwrap().contains("Do not end"));
}

#[tokio::test]
async fn wait_for_app_follows_the_users_loop_settings() {
    // the most tries per prompt
    let mut s = codex();
    let one = r#"{"mode":"auto","cap":1}"#;
    wait(
        &mut s,
        vec![looked(1, 1, json!([crash("a", 1)])), settings(one)],
    )
    .await;
    let (r, _) = wait(
        &mut s,
        vec![looked(2, 2, json!([crash("b", 2)])), settings(one)],
    )
    .await;
    assert!(r["next"].as_str().unwrap().contains("Stop fixing"));
    // Ask: the user is asked, and a no ends it
    let mut s = codex();
    let ask = r#"{"mode":"ask","cap":10}"#;
    let (r, calls) = wait(
        &mut s,
        vec![
            looked(1, 1, json!([crash("a", 1)])),
            settings(ask),
            Err("[declined] no".into()),
        ],
    )
    .await;
    assert!(calls.iter().any(|c| c.0 == "agent.loop.ask"));
    assert!(r["next"]
        .as_str()
        .unwrap()
        .contains("user wants you to stop"));
    // Off, and agents whose hook works: problems only
    let mut s = codex();
    let off = r#"{"mode":"off","cap":10}"#;
    let (r, _) = wait(
        &mut s,
        vec![looked(1, 1, json!([crash("a", 1)])), settings(off)],
    )
    .await;
    assert!(r.get("done").is_none() && r["problems"][0]["fp"] == "a");
    let mut s = server(vec![]);
    let (r, calls) = wait(&mut s, vec![looked(1, 1, json!([crash("a", 1)]))]).await;
    assert!(r.get("next").is_none() && calls.len() == 1);
}

/// OPT-119: what may be answered while a tool runs, and what keeps its order.
#[test]
fn only_reading_goes_beside_a_running_tool() {
    let call = |name: &str| json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name } });
    for name in ["get_logs", "build_status", "screenshot", "list_devices"] {
        assert!(crate::answers_beside(&call(name)), "{name}");
    }
    for name in [
        "run_project",
        "reload",
        "tap",
        "select_device",
        "runtime_status",
        "wait_for_app",
        "no_such_tool",
    ] {
        assert!(!crate::answers_beside(&call(name)), "{name}");
    }
    assert!(crate::answers_beside(&json!({ "id": 2, "method": "ping" })));
    assert!(!crate::answers_beside(
        &json!({ "id": 2, "method": "initialize" })
    ));
    let stop = json!({ "method": "notifications/cancelled", "params": { "requestId": 7 } });
    assert_eq!(crate::cancels(&stop), Some(&json!(7)));
    assert_eq!(crate::cancels(&call("tap")), None);
}
