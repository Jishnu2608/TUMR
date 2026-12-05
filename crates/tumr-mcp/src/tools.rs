//! MCP-002: the tool catalogue and how each tool maps onto the Core API.
//!
//! | Tool | Core method | Scope |
//! |---|---|---|
//! | `runtime_status` | `runtime.digest` (cursor kept by the server) | observe |
//! | `get_diagnostics`, `get_diagnostic` | `diagnostics.list`, `diagnostics.get` | observe |
//! | `get_logs` | `logs.tail` | observe |
//! | `screenshot`, `ui_tree`, `list_device_profiles` | `device.screenshot` (scaled), `device.ui`, `device.profiles` (on phones: only while the app is in front) | observe |
//! | USB-601: `list_devices`, `device_info`, `device_capabilities` | `device.list`, `device.info`, `device.capabilities` | observe |
//! | USB-601: `build_status`, `device_logs`, `app_permissions`, `app_perf` | `project.status`, `device.logs`, `app.permissions`, `app.perf` | observe |
//! | `tap`, `swipe`, `type_text`, `press_key`, `rotate` | `device.input`, `device.rotate` | interact |
//! | `fingerprint` | `device.fingerprint` (+ `device.auth_state` after the touch) | interact |
//! | `fold` | `device.posture` (hinge angle; closed = cover screen) | interact |
//! | `reload`, `run_project`, `stop_app`, `switch_device` | `project.reload`, `project.run`, `project.stop`, `session.start` | control (+ user approval for new folders / device switches) |
//! | USB-602: `select_device` | `device.select` | control + the user's approval |
//! | USB-602: `start_app`, `restart_app` | `app.launch`, `app.restart` | control |
//! | USB-602: `clear_app_data`, `uninstall_app` | `app.clear_data`, `app.uninstall` | control + the user's approval **every time** |
//!
//! There is no shell tool: agents reach the device only through these tools.
//!
//! Results are compact text (and a PNG for `screenshot`); errors come back as tool errors
//! (`isError`) with the Core's message, so the agent can read and react.

use std::fmt::Write as _;

use serde_json::{json, Value};

use crate::{Core, Server};

struct Tool {
    name: &'static str,
    title: &'static str,
    description: &'static str,
    schema: fn() -> Value,
    read_only: bool,
}

fn no_args() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

const TOOLS: &[Tool] = &[
    Tool {
        name: "runtime_status",
        title: "Runtime status",
        description: "What runs (device, app, alive) and what changed since your last call: problem counts by category, up to 3 new problems with their fp, the last event and a hint. ≤ 1 KB. Call after every edit.",
        schema: || json!({ "type": "object", "properties": {
            "reset": { "type": "boolean", "description": "Report everything, not only what changed since the last call." } } }),
        read_only: true,
    },
    Tool {
        name: "get_diagnostics",
        title: "Problems",
        description: "The current run's problems, classified (build, runtime, crash, environment, device, network) and deduplicated: fp, category, origin (app = your code, environment = toolchain/device/network), file:line, message, count.",
        schema: || json!({ "type": "object", "properties": {
            "category": { "type": "string", "enum": ["environment", "build", "runtime", "crash", "device", "network"] },
            "limit": { "type": "integer", "minimum": 1, "maximum": 50, "description": "Default 20 (most recently seen)." } } }),
        read_only: true,
    },
    Tool {
        name: "get_diagnostic",
        title: "Problem details",
        description: "One problem by its fp, with the full message and stack.",
        schema: || json!({ "type": "object", "properties": { "fingerprint": { "type": "string" } }, "required": ["fingerprint"] }),
        read_only: true,
    },
    Tool {
        name: "get_logs",
        title: "Logs",
        description: "Recent log lines: the app's device log (logcat), the build/framework tool's output (tool) and runtime progress (tumr).",
        schema: || json!({ "type": "object", "properties": {
            "source": { "type": "string", "enum": ["logcat", "tool", "tumr"] },
            "level": { "type": "string", "enum": ["V", "D", "I", "W", "E", "F"], "description": "Lowest level shown." },
            "grep": { "type": "string", "description": "Case-insensitive text or tag filter." },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Default 50." } } }),
        read_only: true,
    },
    Tool {
        name: "screenshot",
        title: "Screenshot",
        description: "PNG of the device screen, scaled down (default 540 px wide). The text part gives the device size: tap/swipe take device pixels.",
        schema: || json!({ "type": "object", "properties": {
            "max_width": { "type": "integer", "minimum": 200, "maximum": 1440 } } }),
        read_only: true,
    },
    Tool {
        name: "ui_tree",
        title: "UI tree",
        description: "Visible UI elements of the current screen: class, text, id, description, centre and bounds in device pixels, clickable/scrollable. Takes 1–3 s. Use the centre for tap.",
        schema: no_args,
        read_only: true,
    },
    Tool {
        name: "list_device_profiles",
        title: "Device profiles",
        description: "Device sizes available for switch_device (phone, foldable, tablet …).",
        schema: no_args,
        read_only: true,
    },
    Tool {
        name: "list_devices",
        title: "Devices",
        description: "Emulators and USB phones TUMR sees: opaque id (use it as `device`), kind (emulator / usb), status (authorised, unauthorized — the user must tap Allow on the phone —, offline), model, which one is active, and notes. Phone serials are never shown.",
        schema: no_args,
        read_only: true,
    },
    Tool {
        name: "device_info",
        title: "Device details",
        description: "One device by id: model, maker, Android version and API level, ABI, screen size and density, battery, free storage.",
        schema: || json!({ "type": "object", "properties": { "device": { "type": "string", "description": "id from list_devices" } }, "required": ["device"] }),
        read_only: true,
    },
    Tool {
        name: "device_capabilities",
        title: "Device hardware",
        description: "What hardware the device reports and whether it is on: cameras, microphone, fingerprint, face, location, sensors, Bluetooth, Wi-Fi, NFC, vibration, storage. Status: available, unavailable, user_action_required (switched off or blocked: only the user can change it), unknown.",
        schema: || json!({ "type": "object", "properties": { "device": { "type": "string", "description": "id from list_devices" } }, "required": ["device"] }),
        read_only: true,
    },
    Tool {
        name: "build_status",
        title: "Build / deploy status",
        description: "The build-install-launch operation in progress (if any) and the last ones: id, kind (run, reload), device, state, which steps passed, and the error with its stage when one failed.",
        schema: no_args,
        read_only: true,
    },
    Tool {
        name: "device_logs",
        title: "Device log",
        description: "The whole device's log as TUMR reads it live while a session runs (sanitised): filter by package, level, text; `minutes` back. Some phones keep only seconds of log: the `note` says so. For the app's own lines see get_logs.",
        schema: || json!({ "type": "object", "properties": {
            "device": { "type": "string", "description": "id from list_devices; default: the session's device" },
            "package": { "type": "string" },
            "level": { "type": "string", "enum": ["V", "D", "I", "W", "E", "F"], "description": "Lowest level shown: W = warnings and errors." },
            "grep": { "type": "string" },
            "minutes": { "type": "integer", "minimum": 1, "maximum": 1440 },
            "limit": { "type": "integer", "minimum": 1, "maximum": 200, "description": "Default 50 (newest)." } } }),
        read_only: true,
    },
    Tool {
        name: "app_permissions",
        title: "Permissions and hardware use",
        description: "The app's permissions diagnosed (denied, permanently denied, not declared, restricted by the Android version, hardware missing or off, granted but failing) with a fix each, and per hardware whether the app really used it. TUMR never grants permissions: the user answers the prompts on the phone.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string", "description": "default: the running app" } } }),
        read_only: true,
    },
    Tool {
        name: "app_perf",
        title: "App memory / CPU",
        description: "A basic snapshot of the app: memory (PSS, RSS, heaps), CPU, last start-up time. Not a profiler.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string", "description": "default: the running app" } } }),
        read_only: true,
    },
    Tool {
        name: "tap",
        title: "Tap",
        description: "Tap at device pixels (x, y).",
        schema: || json!({ "type": "object", "properties": { "x": { "type": "integer" }, "y": { "type": "integer" } }, "required": ["x", "y"] }),
        read_only: false,
    },
    Tool {
        name: "swipe",
        title: "Swipe",
        description: "Swipe from (x, y) to (x2, y2) in device pixels.",
        schema: || json!({ "type": "object", "properties": {
            "x": { "type": "integer" }, "y": { "type": "integer" }, "x2": { "type": "integer" }, "y2": { "type": "integer" },
            "ms": { "type": "integer", "minimum": 50, "maximum": 5000, "description": "Duration, default 300." } },
            "required": ["x", "y", "x2", "y2"] }),
        read_only: false,
    },
    Tool {
        name: "type_text",
        title: "Type text",
        description: "Type text into the focused field.",
        schema: || json!({ "type": "object", "properties": { "text": { "type": "string" } }, "required": ["text"] }),
        read_only: false,
    },
    Tool {
        name: "press_key",
        title: "Press key",
        description: "Press a device key: back, home, recents, enter, delete, arrows …",
        schema: || json!({ "type": "object", "properties": { "key": { "type": "string", "enum": [
            "back", "home", "recents", "enter", "delete", "tab", "escape", "menu", "up", "down", "left", "right"] } },
            "required": ["key"] }),
        read_only: false,
    },
    Tool {
        name: "rotate",
        title: "Rotate",
        description: "Rotate the device by 90°.",
        schema: no_args,
        read_only: false,
    },
    Tool {
        name: "fingerprint",
        title: "Fingerprint",
        description: "Touch the emulator's fingerprint sensor with enrolled finger 1 (or `finger`): unlocks the lock screen or answers the app's BiometricPrompt, e.g. to test fingerprint login. `touch`: tap (default), down or up (hold while Settings enrols a finger). Needs a screen lock and an enrolled finger; the result says whether the device is still locked and how many fingers are enrolled.",
        schema: || json!({ "type": "object", "properties": {
            "touch": { "type": "string", "enum": ["tap", "down", "up"] },
            "finger": { "type": "integer", "minimum": 1, "maximum": 10 } } }),
        read_only: false,
    },
    Tool {
        name: "fold",
        title: "Fold (hinge angle)",
        description: "Foldable emulators only (fold, flip): set the hinge angle in degrees (0 closed, 90 half open / tabletop, 180 open flat). Android's posture and Jetpack WindowManager's FoldingFeature follow the angle; closed, the app moves to the cover screen. Without `angle` it reports the hinge as it is.",
        schema: || json!({ "type": "object", "properties": {
            "angle": { "type": "number", "minimum": 0, "maximum": 180 } } }),
        read_only: false,
    },
    Tool {
        name: "reload",
        title: "Reload",
        description: "Apply code changes: hot (keep state; Flutter / React Native), restart (restart the app's state) or full (rebuild, reinstall, relaunch — needed for Kotlin/Java and native changes).",
        schema: || json!({ "type": "object", "properties": { "kind": { "type": "string", "enum": ["hot", "restart", "full"] } } }),
        read_only: false,
    },
    Tool {
        name: "wait_for_app",
        title: "Wait for the app",
        description: "Wait until the rebuild or reload your last saves started has finished (Gradle builds can take minutes), then list the app's open problems. Waits up to `seconds` (default 50) per call: while it answers `busy`, call it again.",
        schema: || json!({ "type": "object", "properties": {
            "seconds": { "type": "integer", "minimum": 1, "maximum": 55, "description": "Longest wait for this call; default 50." } } }),
        read_only: true,
    },
    Tool {
        name: "run_project",
        title: "Run project",
        description: "Build, install and launch a project folder on the device (stops what runs). Takes up to a few minutes. A folder the user has not granted yet waits for their approval. `device` (an id from list_devices) runs it on that phone or emulator.",
        schema: || json!({ "type": "object", "properties": {
            "path": { "type": "string", "description": "Absolute project folder." },
            "device": { "type": "string", "description": "id from list_devices; default: the active device" },
            "profile": { "type": "string", "description": "Device profile; default: the current one." } },
            "required": ["path"] }),
        read_only: false,
    },
    Tool {
        name: "select_device",
        title: "Select device",
        description: "Make a device (an id from list_devices) the active one: app, screenshot and input tools then act on it. Waits for the user's approval. Omit `device` to clear the selection. A phone is never picked without this.",
        schema: || json!({ "type": "object", "properties": { "device": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "start_app",
        title: "Start app",
        description: "Launch the app (default: the running project's app) on the active device without rebuilding.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "restart_app",
        title: "Restart app",
        description: "Force-stop and launch the app again (default: the running project's app), e.g. to test a cold start. No rebuild.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "clear_app_data",
        title: "Clear app data",
        description: "Delete the app's data and cache on the device (logins, settings, databases). Cannot be undone, so the user approves it every time; it waits for their answer.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "uninstall_app",
        title: "Uninstall app",
        description: "Remove the app and its data from the device. Cannot be undone, so the user approves it every time; it waits for their answer. run_project installs it again.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "stop_app",
        title: "Stop app",
        description: "Stop the running app and its build tools (the device keeps running).",
        schema: no_args,
        read_only: false,
    },
    Tool {
        name: "switch_device",
        title: "Switch device",
        description: "Switch to (and boot) another device profile, keeping the session. Waits for the user's approval.",
        schema: || json!({ "type": "object", "properties": { "profile": { "type": "string" } }, "required": ["profile"] }),
        read_only: false,
    },
];

/// `tools/list` entries.
#[must_use]
pub fn catalogue() -> Vec<Value> {
    TOOLS
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "annotations": { "title": t.title, "readOnlyHint": t.read_only,
                    // USB-603: deleting tools say so, so agents' UIs can warn
                    "destructiveHint": matches!(t.name, "clear_app_data" | "uninstall_app"),
                    "openWorldHint": false },
            })
        })
        .collect()
}

#[must_use]
pub fn exists(name: &str) -> bool {
    TOOLS.iter().any(|t| t.name == name)
}

#[must_use]
pub fn text(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}

fn compact(v: &Value) -> String {
    serde_json::to_string(v).unwrap_or_default()
}

fn int(args: &Value, k: &str) -> Result<i64, String> {
    args[k]
        .as_i64()
        .ok_or_else(|| format!("'{k}' (integer) is required"))
}

fn first_line(s: &str, n: usize) -> String {
    let l = s.lines().next().unwrap_or("");
    if l.chars().count() > n {
        format!("{}…", l.chars().take(n).collect::<String>())
    } else {
        l.to_string()
    }
}

fn location(e: &Value) -> Option<String> {
    match (e["file"].as_str(), e["line"].as_u64()) {
        (Some(f), Some(l)) => Some(format!("{f}:{l}")),
        (Some(f), None) => Some(f.to_string()),
        _ => None,
    }
}

fn problems_brief(list: &Value, n: usize) -> Vec<Value> {
    list.as_array()
        .into_iter()
        .flatten()
        .take(n)
        .map(|p| json!({ "at": location(p), "msg": first_line(p["message"].as_str().unwrap_or(""), 160), "source": p["source"] }))
        .collect()
}

/// Runs one tool.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // one flat match over the catalogue
pub async fn run<C: Core>(
    s: &mut Server<C>,
    name: &str,
    args: &Value,
) -> Result<Vec<Value>, String> {
    match name {
        "runtime_status" => {
            let since = if args["reset"].as_bool() == Some(true) {
                None
            } else {
                s.cursor.clone()
            };
            let d = s
                .core
                .call("runtime.digest", json!({ "since": since }))
                .await?;
            s.cursor = d["cursor"].as_str().map(String::from);
            Ok(vec![text(&compact(&d))])
        }
        "get_diagnostics" => {
            let limit = args["limit"].as_u64().unwrap_or(20).clamp(1, 50);
            let v = s
                .core
                .call(
                    "diagnostics.list",
                    json!({ "category": args["category"].as_str(), "limit": limit }),
                )
                .await?;
            let entries: Vec<Value> = v["entries"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|e| {
                    json!({ "fp": e["fingerprint"], "category": e["category"], "origin": e["origin"],
                        "at": location(e), "msg": first_line(e["message"].as_str().unwrap_or(""), 240),
                        "count": e["count"], "stack_frames": e["stack_frames"] })
                })
                .collect();
            Ok(vec![text(&compact(
                &json!({ "total": v["total"], "by_category": v["counts"], "problems": entries }),
            ))])
        }
        "get_diagnostic" => {
            let fp = args["fingerprint"]
                .as_str()
                .ok_or("'fingerprint' is required")?;
            let e = s
                .core
                .call("diagnostics.get", json!({ "fingerprint": fp }))
                .await?;
            let mut out = format!(
                "{} · origin {} · {} · seen {}×\n",
                e["category"].as_str().unwrap_or("?"),
                e["origin"].as_str().unwrap_or("?"),
                e["source"].as_str().unwrap_or("?"),
                e["count"]
            );
            if let Some(at) = location(&e) {
                let _ = writeln!(out, "at {at}");
            }
            out.push_str(e["message"].as_str().unwrap_or(""));
            let frames: Vec<&str> = e["stack"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            for f in frames.iter().take(40) {
                let _ = write!(out, "\n    {f}");
            }
            if frames.len() > 40 {
                let _ = write!(out, "\n    … {} more frames", frames.len() - 40);
            }
            // AUD-P1-11: the source lines around the location, when the Core could read them
            if let Some(lines) = e["code"]["lines"].as_array() {
                let first = e["code"]["first"].as_u64().unwrap_or(1);
                let at = e["code"]["line"].as_u64().unwrap_or(0);
                out.push_str("\ncode:");
                for (n, l) in (first..).zip(lines) {
                    let mark = if n == at { ">" } else { " " };
                    let _ = write!(out, "\n{mark} {n:>5} | {}", l.as_str().unwrap_or(""));
                }
            }
            Ok(vec![text(&out)])
        }
        "get_logs" => {
            let limit = args["limit"].as_u64().unwrap_or(50).clamp(1, 200);
            let v = s.core
                .call(
                    "logs.tail",
                    json!({ "limit": limit, "source": args["source"].as_str(), "level": args["level"].as_str(), "grep": args["grep"].as_str() }),
                )
                .await?;
            let lines: Vec<String> = v["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    format!(
                        "{} {} {}{}",
                        l["level"].as_str().unwrap_or("I"),
                        l["source"].as_str().unwrap_or(""),
                        l["tag"]
                            .as_str()
                            .map_or_else(String::new, |t| format!("{t}: ")),
                        first_line(l["text"].as_str().unwrap_or(""), 400)
                    )
                })
                .collect();
            Ok(vec![text(&if lines.is_empty() {
                "no log lines".to_string()
            } else {
                lines.join("\n")
            })])
        }
        "screenshot" => {
            let max = args["max_width"].as_u64().unwrap_or(540).clamp(200, 1440);
            let v = s
                .core
                .call(
                    "device.screenshot",
                    json!({ "max_width": max, "own_app_only": true }),
                )
                .await?;
            let path = v["path"]
                .as_str()
                .ok_or("the Core returned no screenshot path")?;
            let png = s.core.read_file(path)?;
            let (w, h) = (
                v["width"].as_u64().unwrap_or(0),
                v["height"].as_u64().unwrap_or(0),
            );
            let note = match (v["device_width"].as_u64(), v["device_height"].as_u64()) {
                (Some(dw), Some(dh)) if w > 0 => {
                    #[allow(clippy::cast_precision_loss)]
                    let f = dw as f64 / w as f64;
                    format!("Screenshot {w}×{h} of a {dw}×{dh} screen. tap/swipe take device pixels: multiply image coordinates by {f:.2} (or use ui_tree centres).")
                }
                _ => format!("Screenshot {w}×{h} (device pixels)."),
            };
            Ok(vec![
                json!({ "type": "image", "data": crate::base64(&png), "mimeType": "image/png" }),
                text(&note),
            ])
        }
        "ui_tree" => {
            let v = s
                .core
                .call("device.ui", json!({ "own_app_only": true }))
                .await?;
            let nodes: Vec<String> = v["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .take(150)
                .map(|n| {
                    let mut l = format!(
                        "[{},{}] {}",
                        n["center"][0],
                        n["center"][1],
                        n["class"].as_str().unwrap_or("?")
                    );
                    for (k, f) in [("text", "\"{}\""), ("id", "#{}"), ("desc", "({})")] {
                        if let Some(x) = n[k].as_str().filter(|x| !x.is_empty()) {
                            l.push(' ');
                            l.push_str(&f.replace("{}", &first_line(x, 80)));
                        }
                    }
                    if n["clickable"] == true {
                        l.push_str(" clickable");
                    }
                    if n["scrollable"] == true {
                        l.push_str(" scrollable");
                    }
                    l
                })
                .collect();
            Ok(vec![text(&format!(
                "{} elements (centre in device pixels):\n{}",
                v["count"],
                nodes.join("\n")
            ))])
        }
        "list_device_profiles" => {
            let v = s.core.call("device.profiles", json!({})).await?;
            let p: Vec<Value> = v["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| json!({ "profile": p["profile"]["id"], "class": p["profile"]["class"], "exists": !p["avd"].is_null() }))
                .collect();
            Ok(vec![text(&compact(&json!({ "profiles": p })))])
        }
        "tap" => {
            let (x, y) = (int(args, "x")?, int(args, "y")?);
            s.core
                .call("device.input", json!({ "action": "tap", "x": x, "y": y }))
                .await?;
            Ok(vec![text(&format!("tapped {x},{y}"))])
        }
        "swipe" => {
            let p = json!({ "action": "swipe", "x": int(args, "x")?, "y": int(args, "y")?,
                "x2": int(args, "x2")?, "y2": int(args, "y2")?, "ms": args["ms"].as_u64() });
            s.core.call("device.input", p).await?;
            Ok(vec![text("swiped")])
        }
        "type_text" => {
            let t = args["text"].as_str().ok_or("'text' is required")?;
            s.core
                .call("device.input", json!({ "action": "text", "text": t }))
                .await?;
            Ok(vec![text("typed")])
        }
        "press_key" => {
            let k = args["key"].as_str().ok_or("'key' is required")?;
            s.core
                .call("device.input", json!({ "action": "key", "key": k }))
                .await?;
            Ok(vec![text(&format!("pressed {k}"))])
        }
        "rotate" => {
            let v = s.core.call("device.rotate", json!({})).await?;
            Ok(vec![text(&compact(&v))])
        }
        "fingerprint" => {
            let touch = args["touch"].as_str().unwrap_or("tap");
            let finger = args["finger"].as_i64().unwrap_or(1);
            let v = s
                .core
                .call(
                    "device.fingerprint",
                    json!({ "touch": touch, "id": finger }),
                )
                .await?;
            // the Core reads the lock state again after the touch: did it unlock?
            let a = &v["after"];
            Ok(vec![text(&compact(
                &json!({ "touched": touch, "finger": finger,
                "locked": a["locked"], "sensor_waiting": a["sensor_active"], "enrolled": a["enrolled"] }),
            ))])
        }
        "fold" => {
            let params = match args["angle"].as_f64() {
                Some(a) => json!({ "angle": a }),
                None => json!({}),
            };
            let v = s.core.call("device.posture", params).await?;
            Ok(vec![text(&compact(&json!({
                "angle": v["angle"], "posture": v["posture"], "label": v["label"],
                "cover_screen": v["cover"], "android_state": v["device_state"] })))])
        }
        "reload" => {
            let kind = args["kind"].as_str().unwrap_or("hot");
            let v = s
                .core
                .call("project.reload", json!({ "kind": kind }))
                .await?;
            let mut r = json!({ "status": v["status"], "kind": kind, "ms": v["ms"] });
            if let Some(e) = v["error"].as_str() {
                r["error"] = json!(first_line(e, 300));
                r["problems"] = json!(problems_brief(&v["problems"], 5));
            }
            Ok(vec![text(&compact(&r))])
        }
        "wait_for_app" => {
            let secs = args["seconds"].as_u64().unwrap_or(50).clamp(1, 55);
            let v = s
                .core
                .call(
                    "agent.check",
                    json!({ "project": "", "since": 0, "probe": true, "timeout_ms": secs * 1000 }),
                )
                .await?;
            let r = match v["status"].as_str() {
                Some("busy") => {
                    json!({ "status": "busy", "running": v["running"], "waited_s": v["waited_s"],
                    "hint": "still building: call wait_for_app again" })
                }
                Some("not_running") => {
                    json!({ "status": "not_running", "hint": "nothing runs: use run_project" })
                }
                _ => json!({ "status": "ready", "waited_s": v["waited_s"], "app_alive": v["alive"],
                    "problems": v["problems"].as_array().into_iter().flatten().take(5).map(|p| json!({
                        "fp": p["fp"], "category": p["category"], "at": p["at"],
                        "msg": first_line(p["msg"].as_str().unwrap_or(""), 160) })).collect::<Vec<_>>() }),
            };
            Ok(vec![text(&compact(&r))])
        }
        "run_project" => {
            let path = args["path"].as_str().ok_or("'path' is required")?;
            let v = s
                .core
                .call(
                    "project.run",
                    json!({ "path": path, "profile": args["profile"].as_str(), "device": args["device"].as_str(), "watch": true }),
                )
                .await?;
            let mut r = json!({ "status": v["status"], "adapter": v["adapter"], "package": v["package"],
                "device": v["serial"], "seconds": v["seconds"], "watching": v["watching"] });
            if let Some(e) = v["error"].as_str() {
                r["error"] = json!(first_line(e, 300));
                r["problems"] = json!(problems_brief(&v["problems"], 5));
            }
            Ok(vec![text(&compact(&r))])
        }
        "stop_app" => {
            let v = s.core.call("project.stop", json!({})).await?;
            Ok(vec![text(if v["stopped"].is_null() {
                "nothing was running"
            } else {
                "stopped"
            })])
        }
        "switch_device" => {
            let p = args["profile"].as_str().ok_or("'profile' is required")?;
            let v = s
                .core
                .call("session.start", json!({ "profile": p }))
                .await?;
            let s = &v["session"];
            Ok(vec![text(&compact(
                &json!({ "profile": s["profile"], "state": s["state"], "device": s["serial"], "app": s["app"] }),
            ))])
        }
        "select_device" => {
            let v = s
                .core
                .call("device.select", json!({ "id": args["device"].as_str() }))
                .await?;
            Ok(vec![text(&compact(
                &json!({ "active": v["active"], "previous": v["previous"] }),
            ))])
        }
        "start_app" | "restart_app" | "clear_app_data" | "uninstall_app" => {
            let package = match args["package"].as_str() {
                Some(p) if !p.is_empty() => p.to_string(),
                _ => {
                    let st = s
                        .core
                        .call("project.status", json!({ "since": u64::MAX, "limit": 1 }))
                        .await?;
                    st["run"]["package"]
                        .as_str()
                        .ok_or("which app? pass `package`, or run a project first")?
                        .to_string()
                }
            };
            let (method, confirm) = match name {
                "start_app" => ("app.launch", false),
                "restart_app" => ("app.restart", false),
                "clear_app_data" => ("app.clear_data", true),
                _ => ("app.uninstall", true),
            };
            let mut p = json!({ "package": package });
            if confirm {
                p["confirm"] = json!(true);
            }
            let v = s.core.call(method, p).await?;
            let done = match name {
                "start_app" => "started",
                "restart_app" => "restarted",
                "clear_app_data" => "data cleared",
                _ => "uninstalled",
            };
            let mut r = json!({ "package": package, "result": done, "device": v["serial"] });
            if let Some(pid) = v["pid"].as_u64() {
                r["pid"] = json!(pid);
            }
            if let Some(how) = v["how"].as_str() {
                r["how"] = json!(how);
            }
            if let Some(ms) = v["total_ms"].as_u64() {
                r["ms"] = json!(ms);
            }
            Ok(vec![text(&compact(&r))])
        }
        "list_devices" => {
            let v = s.core.call("device.list", json!({})).await?;
            let devices: Vec<Value> = v["registry"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|d| {
                    json!({ "device": d["id"], "kind": d["kind"], "status": d["status"],
                    "model": d["model"], "serial": d["serial"] })
                })
                .collect();
            Ok(vec![text(&compact(
                &json!({ "devices": devices, "active": v["active"], "notes": v["notes"] }),
            ))])
        }
        "device_info" => {
            let d = args["device"].as_str().ok_or("'device' is required")?;
            let v = s.core.call("device.info", json!({ "id": d })).await?;
            Ok(vec![text(&compact(
                &json!({ "device": d, "status": v["status"], "info": v["info"] }),
            ))])
        }
        "device_capabilities" => {
            let d = args["device"].as_str().ok_or("'device' is required")?;
            let v = s
                .core
                .call("device.capabilities", json!({ "id": d }))
                .await?;
            let caps: Vec<Value> = v["capabilities"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| {
                    let mut o = json!({ "id": c["id"], "status": c["status"] });
                    if !c["note"].is_null() {
                        o["note"] = c["note"].clone();
                    }
                    o
                })
                .collect();
            Ok(vec![text(&compact(
                &json!({ "device": d, "capabilities": caps }),
            ))])
        }
        "build_status" => {
            let v = s
                .core
                .call("project.status", json!({ "since": u64::MAX, "limit": 1 }))
                .await?;
            let brief = |o: &Value| {
                json!({ "id": o["id"], "kind": o["kind"], "device": o["device"], "state": o["state"],
                    "steps": o["steps"].as_array().into_iter().flatten()
                        .map(|st| json!({ "step": st["state"], "ok": st["ok"] })).collect::<Vec<_>>(),
                    "error": o["error"] })
            };
            let recent: Vec<Value> = v["operations"]
                .as_array()
                .into_iter()
                .flatten()
                .take(3)
                .map(brief)
                .collect();
            Ok(vec![text(&compact(&json!({
                "running": v["operation"].as_object().map(|_| brief(&v["operation"])),
                "recent": recent, "app_alive": v["alive"] })))])
        }
        "device_logs" => {
            let limit = args["limit"].as_u64().unwrap_or(50).clamp(1, 200);
            let mut p = json!({ "limit": 5000, "package": args["package"].as_str(),
                "level": args["level"].as_str(), "grep": args["grep"].as_str() });
            if let Some(d) = args["device"].as_str() {
                p["id"] = json!(d);
            }
            if let Some(m) = args["minutes"].as_u64() {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
                p["from_ms"] = json!(now.saturating_sub(m * 60_000));
            }
            let v = s.core.call("device.logs", p).await?;
            let all: Vec<&Value> = v["lines"].as_array().into_iter().flatten().collect();
            let lines: Vec<String> = all[all
                .len()
                .saturating_sub(usize::try_from(limit).unwrap_or(50))..]
                .iter()
                .map(|l| {
                    format!(
                        "{} {}: {}",
                        l["level"].as_str().unwrap_or("I"),
                        l["tag"].as_str().unwrap_or(""),
                        first_line(l["text"].as_str().unwrap_or(""), 400)
                    )
                })
                .collect();
            let mut out = if v["streaming"] == false {
                "TUMR is not reading this device's log now (it does while a session uses the device).".to_string()
            } else if lines.is_empty() {
                "no matching lines".to_string()
            } else {
                lines.join("\n")
            };
            if let Some(n) = v["note"].as_str() {
                let _ = write!(out, "\nnote: {n}");
            }
            Ok(vec![text(&out)])
        }
        "app_permissions" => {
            let v = s
                .core
                .call(
                    "app.permissions",
                    json!({ "package": args["package"].as_str().unwrap_or("") }),
                )
                .await?;
            let findings: Vec<Value> = v["findings"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| json!({ "case": f["kind"], "permission": f["permission"], "msg": f["message"], "fix": f["fix"] }))
                .collect();
            let hardware: Vec<Value> = v["hardware"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|h| h["permission"].is_string())
                .map(|h| json!({ "hw": h["capability"], "phone": h["phone"], "permission": h["permission_state"], "used": h["app_use"] }))
                .collect();
            Ok(vec![text(&compact(
                &json!({ "package": v["package"], "findings": findings, "hardware": hardware }),
            ))])
        }
        "app_perf" => {
            let v = s
                .core
                .call(
                    "app.perf",
                    json!({ "package": args["package"].as_str().unwrap_or("") }),
                )
                .await?;
            Ok(vec![text(&compact(
                &json!({ "perf": v["perf"], "startup_ms": v["startup_ms"], "limits": v["limits"] }),
            ))])
        }
        other => Err(format!("unknown tool '{other}'")),
    }
}
