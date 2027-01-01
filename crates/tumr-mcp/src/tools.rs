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
//! | `run_tests` | `project.test` | control (+ user approval for new folders) |
//! | USB-602: `select_device` | `device.select` | control + the user's approval |
//! | USB-602: `start_app`, `restart_app` | `app.launch`, `app.restart` | control |
//! | USB-602: `clear_app_data`, `uninstall_app` | `app.clear_data`, `app.uninstall` | control + the user's approval **every time** |
//!
//! There is no shell tool: agents reach the device only through these tools.
//!
//! Results are compact text (and a PNG for `screenshot`); errors come back as tool errors
//! (`isError`) with the Core's message, so the agent can read and react.

use serde_json::{json, Value};

use crate::fix_loop::Look;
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

/// TMW-06: only with TUMR Mate at hand ([`Server::mate`]); hidden before its first release.
const CHECK_PROJECT: Tool = Tool {
    name: "check_project",
    title: "Check a project for TUMR Mate",
    description: "What of a project folder will not work in TUMR Mate, before anything is built: `answer` (ready, limited, custom-mate, full-only, not-on-this-device, not-known-yet) and each reason with its file. Reads files only. ready: run_project with route `preview` opens it without an install.",
    schema: || json!({ "type": "object", "properties": {
        "path": { "type": "string", "description": "Absolute project folder." } },
        "required": ["path"] }),
    read_only: true,
};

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
        description: "Device sizes available for switch_device (phone, foldable, tablet …), including the user's own (`custom-<name>`).",
        schema: no_args,
        read_only: true,
    },
    Tool {
        name: "list_devices",
        title: "Devices",
        description: "Emulators and USB phones TUMR sees: opaque id (use it as `device`), kind (emulator / usb), status (authorised, unauthorized — the user must tap Allow on the phone —, offline), model, which one is active, and notes.",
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
        description: "The app's permissions diagnosed (denied, permanently denied, not declared, restricted by the Android version, hardware missing or off, granted but failing) with a fix each, and per hardware whether the app really used it. TUMR never grants permissions.",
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
        description: "Press a device key: back, home, recents, volume, enter, delete, arrows … (no power key: on a phone only the user unlocks the screen)",
        schema: || json!({ "type": "object", "properties": { "key": { "type": "string", "enum": [
            "back", "home", "recents", "volume_up", "volume_down", "enter", "delete", "tab", "escape", "menu", "up", "down", "left", "right"] } },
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
        description: "Apply code changes: hot (keep state; Flutter / React Native / web hot reload; a plain web page reloads), restart (restart the app's state) or full (rebuild, reinstall, relaunch — needed for Kotlin/Java and native changes).",
        schema: || json!({ "type": "object", "properties": { "kind": { "type": "string", "enum": ["hot", "restart", "full"] } } }),
        read_only: false,
    },
    Tool {
        name: "wait_for_app",
        title: "Wait for the app",
        description: "Wait until the rebuild or reload your last saves started has finished (Gradle builds can take minutes), then list the app's open problems. Waits up to `seconds` (default 50) per call: while it answers `busy`, call it again. When the answer has `done`, the task is finished only at `done: true`; otherwise do what `next` says.",
        schema: || json!({ "type": "object", "properties": {
            "seconds": { "type": "integer", "minimum": 1, "maximum": 55, "description": "Longest wait for this call; default 50." } } }),
        read_only: true,
    },
    Tool {
        name: "run_project",
        title: "Run project",
        description: "Build, install and launch a project folder on the device (stops what runs). A long build (the first one can take many minutes) answers `busy` with its step after 50 s and goes on: call wait_for_app until it is ready. `device` (an id from list_devices) runs it on that phone or emulator.",
        schema: || json!({ "type": "object", "properties": {
            "path": { "type": "string", "description": "Absolute project folder." },
            "device": { "type": "string", "description": "id from list_devices; default: the active device" },
            "profile": { "type": "string", "description": "Device profile; default: the current one." },
            "module": { "type": "string", "description": "App module to build when the project has several (e.g. `wear`); default `app`, else the first app module. Kept for the folder's later runs." } },
            "required": ["path"] }),
        read_only: false,
    },
    Tool {
        name: "run_tests",
        title: "Run unit tests",
        description: "Run a project folder's unit tests on the PC (Gradle, `flutter test`, or the package.json `test` script with Jest or Vitest): counts, and each failed test with `file:line`. No device needed; the running app stays. After 50 s it answers `busy` and the tests go on: call it again for the result.",
        schema: || json!({ "type": "object", "properties": {
            "path": { "type": "string", "description": "Absolute project folder." },
            "module": { "type": "string", "description": "Gradle projects: only this module's tests; default: every module with tests." } },
            "required": ["path"] }),
        read_only: false,
    },
    Tool {
        name: "select_device",
        title: "Select device",
        description: "Make a device (an id from list_devices) the active one: app, screenshot and input tools then act on it. Waits for the user's approval. Omit `device` to clear the selection.",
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
        description: "Delete the app's data and cache on the device (logins, settings, databases). Cannot be undone; the user approves it every time.",
        schema: || json!({ "type": "object", "properties": { "package": { "type": "string" } } }),
        read_only: false,
    },
    Tool {
        name: "uninstall_app",
        title: "Uninstall app",
        description: "Remove the app and its data from the device. Cannot be undone; the user approves it every time. run_project installs it again.",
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
    Tool {
        name: "add_device_size",
        title: "Add a device size",
        description: "A device size of your own: name (a-z, 0-9, -), width and height in pixels (320 to 3840, at most 3 times as long as wide), density in dpi (120 to 640), optional diagonal in inches. Default fast: shown on the standard emulator, switching takes seconds, a wide size looks less sharp. `exact: true`: an emulator of its own with exactly this screen; each switch to it starts it fresh (about half a minute), 6 GB of free disk space while it runs, about 1 GB of it stays. Then switch_device with `custom-<name>`.",
        schema: || json!({ "type": "object", "properties": {
            "name": { "type": "string" }, "width": { "type": "integer" }, "height": { "type": "integer" },
            "density": { "type": "integer" }, "diagonal_in": { "type": "number" },
            "exact": { "type": "boolean" } },
            "required": ["name", "width", "height", "density"] }),
        read_only: false,
    },
    Tool {
        name: "remove_device_size",
        title: "Remove a device size",
        description: "Delete a device size of your own by name.",
        schema: || json!({ "type": "object", "properties": { "name": { "type": "string" } }, "required": ["name"] }),
        read_only: false,
    },
];

/// CODEMODE-01: the JSON shape of each tool's `structuredContent` (MCP `outputSchema`), so a
/// Code Mode client can generate exact types. Kept loose where the Core may add fields
/// (`additionalProperties` stays allowed).
#[must_use]
#[allow(
    clippy::too_many_lines,
    clippy::many_single_char_names,
    clippy::match_same_arms
)] // one schema per tool, kept together
pub fn output_schema(name: &str) -> Value {
    let o = |props: Value| json!({ "type": "object", "properties": props });
    let s = json!({ "type": "string" });
    let i = json!({ "type": "integer" });
    let n = json!({ "type": "number" });
    let b = json!({ "type": "boolean" });
    let any_obj = json!({ "type": "object" });
    let arr = |items: Value| json!({ "type": "array", "items": items });
    let nul = |t: &str| json!({ "type": [t, "null"] });
    let problem =
        o(json!({ "fp": s.clone(), "category": s.clone(), "at": nul("string"), "msg": s.clone() }));
    let op = o(json!({
        "id": s.clone(), "kind": s.clone(), "device": nul("string"), "state": s.clone(),
        "steps": arr(o(json!({ "step": s.clone(), "ok": nul("boolean") }))), "error": nul("object"),
    }));
    let line = o(
        json!({ "level": s.clone(), "source": s.clone(), "tag": nul("string"), "text": s.clone() }),
    );
    match name {
        "runtime_status" => o(json!({
            "cursor": s.clone(), "state": s.clone(), "device": nul("string"), "app": nul("string"), "alive": nul("boolean"),
            "counts": any_obj.clone(), "new": arr(any_obj.clone()), "last_event": nul("string"), "hint": s.clone(),
        })),
        "get_diagnostics" => o(json!({
            "total": i.clone(), "by_category": any_obj.clone(),
            "problems": arr(o(json!({ "fp": s.clone(), "category": s.clone(), "origin": s.clone(), "at": nul("string"), "msg": s.clone(), "count": i.clone(), "stack_frames": i.clone(), "may_remain": b.clone(), "severity": s.clone() }))),
        })),
        "get_diagnostic" => o(json!({
            "fp": s.clone(), "category": s.clone(), "origin": s.clone(), "source": s.clone(), "count": i.clone(), "at": nul("string"),
            "message": s.clone(), "stack": arr(s.clone()), "more_frames": i.clone(), "context": nul("object"), "may_remain": b.clone(),
            "code": o(json!({ "first": i.clone(), "line": i.clone(), "lines": arr(s.clone()) })),
        })),
        "get_logs" => o(json!({ "lines": arr(line.clone()) })),
        "device_logs" => {
            o(json!({ "streaming": b.clone(), "note": s.clone(), "lines": arr(line.clone()) }))
        }
        "screenshot" => o(
            json!({ "width": i.clone(), "height": i.clone(), "device_width": i.clone(), "device_height": i.clone(), "scale": n.clone(), "note": s.clone() }),
        ),
        "ui_tree" => o(json!({
            "count": i.clone(), "note": s.clone(),
            "elements": arr(o(json!({ "center": arr(i.clone()), "class": s.clone(), "text": s.clone(), "id": s.clone(), "desc": s.clone(), "clickable": b.clone(), "scrollable": b.clone() }))),
        })),
        "list_device_profiles" => o(
            json!({ "profiles": arr(o(json!({ "profile": s.clone(), "size": s.clone(), "class": s.clone(), "exists": b.clone() }))) }),
        ),
        "tap" | "swipe" | "type_text" | "press_key" => o(
            json!({ "done": s.clone(), "x": i.clone(), "y": i.clone(), "chars": i.clone(), "key": s.clone() }),
        ),
        "rotate" => any_obj,
        "fingerprint" => o(
            json!({ "touched": s.clone(), "finger": i.clone(), "locked": nul("boolean"), "sensor_waiting": nul("boolean"), "enrolled": nul("integer") }),
        ),
        "fold" => o(
            json!({ "angle": n.clone(), "posture": s.clone(), "label": s.clone(), "cover_screen": any_obj.clone(), "android_state": nul("string") }),
        ),
        "reload" => o(
            json!({ "status": s.clone(), "kind": s.clone(), "ms": nul("integer"), "error": s.clone(), "problems": arr(problem.clone()) }),
        ),
        "wait_for_app" => o(json!({
            "status": json!({ "type": "string", "enum": ["ready", "busy", "not_running"] }),
            "waited_s": n.clone(), "app_alive": nul("boolean"), "running": s.clone(), "hint": s.clone(), "error": s.clone(),
            "problems": arr(problem.clone()), "done": b.clone(), "next": s.clone(),
        })),
        "check_project" => o(json!({
            "answer": s.clone(), "opens": b.clone(), "kind": nul("string"),
            "reasons": arr(o(json!({ "msg": s.clone(), "at": s.clone(), "route": s.clone() }))),
        })),
        "run_project" => o(json!({
            "in": s.clone(), "reason": s.clone(), "reasons": arr(any_obj.clone()),
            "status": s.clone(), "adapter": nul("string"), "package": nul("string"), "device": nul("string"),
            "seconds": nul("number"), "watching": nul("boolean"), "error": s.clone(), "problems": arr(problem.clone()),
            "running": s.clone(), "waited_s": n.clone(), "hint": s.clone(),
        })),
        "run_tests" => o(json!({
            "status": json!({ "type": "string", "enum": ["passed", "failed", "no_tests", "build_failed", "busy"] }),
            "passed": nul("integer"), "failed": i.clone(), "skipped": i.clone(), "seconds": n.clone(),
            "failures": arr(o(json!({ "at": nul("string"), "msg": s.clone() }))), "more": i.clone(),
            "error": s.clone(), "running": s.clone(), "hint": s.clone(),
        })),
        "stop_app" => o(json!({ "stopped": b.clone() })),
        "switch_device" => o(
            json!({ "profile": nul("string"), "state": s.clone(), "device": nul("string"), "app": nul("string") }),
        ),
        "select_device" => o(json!({ "active": nul("string"), "previous": nul("string") })),
        "add_device_size" => o(json!({ "id": s.clone(), "size": s.clone(), "mode": s.clone() })),
        "remove_device_size" => o(json!({ "removed": b.clone() })),
        "start_app" | "restart_app" | "clear_app_data" | "uninstall_app" => o(json!({
            "package": s.clone(), "result": s.clone(), "device": nul("string"), "pid": i.clone(), "ms": i.clone(), "how": s.clone(),
        })),
        "list_devices" => o(json!({
            "devices": arr(o(json!({ "device": s.clone(), "kind": s.clone(), "status": s.clone(), "model": nul("string"), "serial": s.clone() }))),
            "active": nul("string"), "notes": arr(s.clone()),
        })),
        "device_info" => {
            o(json!({ "device": s.clone(), "status": s.clone(), "info": any_obj.clone() }))
        }
        "device_capabilities" => o(json!({
            "device": s.clone(),
            "capabilities": arr(o(json!({ "id": s.clone(), "status": s.clone(), "note": s.clone() }))),
        })),
        "build_status" => o(
            json!({ "running": json!({ "anyOf": [op.clone(), { "type": "null" }] }), "recent": arr(op.clone()), "app_alive": nul("boolean") }),
        ),
        "app_permissions" => o(json!({
            "package": s.clone(),
            "findings": arr(o(json!({ "case": s.clone(), "permission": s.clone(), "msg": s.clone(), "fix": s.clone() }))),
            "hardware": arr(o(json!({ "hw": s.clone(), "phone": s.clone(), "permission": s.clone(), "used": s.clone() }))),
        })),
        "app_perf" => {
            o(json!({ "perf": any_obj.clone(), "startup_ms": nul("integer"), "limits": s.clone() }))
        }
        _ => any_obj,
    }
}

fn reasons_brief(v: &Value) -> Vec<Value> {
    let all = v.as_array().into_iter().flatten().take(12);
    all.map(|r| json!({ "msg": first_line(r["text"].as_str().unwrap_or(""), 240), "at": r["file"], "route": r["route"] }))
        .collect()
}

/// TMW-06: the project did not simply open in TUMR Mate; what is left is the user's choice.
fn choice(c: &Value) -> Value {
    let hint = match c["reason"].as_str().unwrap_or("") {
        "limits" => "tell the user what will not work and ask: in TUMR Mate all the same (run_project again with accept_limits), or as its own app (route `app`)",
        "no-mate" => "TUMR Mate is not on the device. Ask the user: they install it with `tumr mate install`, or you run the project as its own app (route `app`)",
        "custom-mate" => "TUMR Mate lacks native modules of this project. Ask the user: they build one that has them with `tumr mate build <folder>`, or you run the project as its own app (route `app`)",
        "flutter" => "TUMR's Flutter is older than the one TUMR Mate carries. Ask the user: `tumr mate start` in the project's folder installs the right one after their yes (about 1.8 GB), or you run the project as its own app (route `app`)",
        "prebuild" => "making the android folder changes the user's project: tell them what the reasons say and ask. After their yes run `npx expo prebuild --platform android` in its folder, then run_project again",
        "packages" => "install the project's packages with the command in `error`, then run_project again",
        _ if c["own_app"] == false => "tell the user the reasons; a web project opens in the device's browser with route `app`",
        _ => "tell the user the reasons and ask whether to install it as its own app; after their yes: route `app`",
    };
    json!({ "status": "needs_choice", "reason": c["reason"], "error": c["message"],
        "reasons": reasons_brief(&c["reasons"]), "hint": hint })
}

/// `tools/list` entries.
#[must_use]
pub fn catalogue(mate: bool) -> Vec<Value> {
    let mut all: Vec<Value> = TOOLS
        .iter()
        .chain(mate.then_some(&CHECK_PROJECT))
        .map(|t| {
            json!({
                "name": t.name,
                "title": t.title,
                "description": t.description,
                "inputSchema": (t.schema)(),
                "outputSchema": output_schema(t.name),
                "annotations": { "title": t.title, "readOnlyHint": t.read_only,
                    // USB-603: deleting tools say so, so agents' UIs can warn
                    "destructiveHint": matches!(t.name, "clear_app_data" | "uninstall_app"),
                    "openWorldHint": false },
            })
        })
        .collect();
    if let Some(run) = all.iter_mut().find(|t| mate && t["name"] == "run_project") {
        run["inputSchema"]["properties"]["route"] = json!({ "type": "string", "enum": ["app", "preview", "full", "auto"],
            "description": "`app` (default): installed as its own app. `preview`: inside TUMR Mate, without an install. `full`: its own app, listed in TUMR Mate. `auto`: the way chosen last for this project, else preview." });
        run["inputSchema"]["properties"]["accept_limits"] = json!({ "type": "boolean",
            "description": "With `preview`, after status `needs_choice` with reason `limits`: open it although the listed parts do not work there. The user approves it once per project." });
    }
    all
}

#[must_use]
pub fn exists(name: &str, mate: bool) -> bool {
    TOOLS.iter().any(|t| t.name == name) || (mate && name == CHECK_PROJECT.name)
}

/// OPT-119: whether this tool may answer while another one runs: it only reads, and it keeps
/// nothing from call to call (`runtime_status` has its cursor, `wait_for_app` the fix loop).
#[must_use]
pub fn answers_beside(name: &str) -> bool {
    !matches!(name, "runtime_status" | "wait_for_app")
        && TOOLS
            .iter()
            .chain([&CHECK_PROJECT])
            .any(|t| t.name == name && t.read_only)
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
        .ok_or_else(|| format!("[invalid_input] '{k}' (integer) is required"))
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

/// TB-74: `run_project` answers after this time at the latest, as `wait_for_app` does; some agents
/// give up on a tool call after a minute, and no person knows whether a silent one still works.
const RUN_ANSWER_MS: u64 = 50_000;
/// Failed tests in one `run_tests` answer.
const TEST_FAILURES: usize = 10;

/// LOOP-09: for an agent without a working stop hook, what the app's state means: whether the
/// task is finished and what to do next. The user's settings (Auto / Ask / Off, the most
/// send-backs per prompt) apply as in the hook. Other agents get all problems and no verdict.
async fn fix_step<C: Core>(s: &mut Server<C>, v: &Value) -> (Vec<Value>, Option<(bool, String)>) {
    let all = || v["problems"].as_array().cloned().unwrap_or_default();
    let Some((client, name)) = s.fix.agent.clone() else {
        return (all(), None);
    };
    let settings = s
        .core
        .call("agent.loop", json!({ "client": client }))
        .await
        .unwrap_or_default();
    let mode = settings["mode"].as_str().unwrap_or("auto");
    if mode == "off" {
        return (all(), None);
    }
    let cap = settings["cap"].as_u64().unwrap_or(10);
    let (look, open) = s.fix.look(v);
    let first = open
        .first()
        .map(|p| first_line(p["msg"].as_str().unwrap_or("a problem"), 160))
        .unwrap_or_default();
    let why = match look {
        Look::Clean => {
            let next = "The app is clean. Finish the user's task; after any further code change \
                        call wait_for_app again before you end your turn.";
            return (open, Some((true, next.into())));
        }
        Look::Again(said) => return (open, Some((false, said))),
        Look::GiveUp(w) => Some(w.message(&name, &first)),
        Look::GoOn if u64::from(s.fix.looping.sends) >= cap => Some(format!(
            "Stopped sending {name} back after {cap} tries for this prompt (your limit); the problems are still in Problems"
        )),
        Look::GoOn if mode == "ask" => {
            let detail = open[0]["at"]
                .as_str()
                .map_or_else(|| first.clone(), |a| format!("{a}: {first}"));
            s.core
                .call(
                    "agent.loop.ask",
                    json!({ "action": format!("let {name} go on fixing the app"), "detail": detail }),
                )
                .await
                .err()
                .map(|_| String::new())
        }
        Look::GoOn => None,
    };
    let next = match &why {
        None => "Do not end your turn yet: fix these problems in the code and save, then call \
                 wait_for_app again. get_diagnostic with the fp gives the full message and stack. \
                 Leave a problem only if the user named that code as off limits or it cannot be \
                 fixed in the code; then end your turn and say why."
            .to_string(),
        Some(w) if w.is_empty() => {
            "The user wants you to stop here. End your turn and list the open problems.".into()
        }
        Some(_) => "More tries do not help. Stop fixing, end your turn and tell the user which \
                    problems are open and what you tried."
            .into(),
    };
    if let Some(w) = why.as_ref().filter(|w| !w.is_empty()) {
        let _ = s
            .core
            .call("agent.note", json!({ "kind": "gave_up", "message": w }))
            .await;
    }
    s.fix.said(&next, why.is_some());
    (open, Some((false, next)))
}

/// Runs one tool.
#[allow(clippy::too_many_lines, clippy::many_single_char_names)] // one flat match over the catalogue
pub async fn run<C: Core>(
    s: &mut Server<C>,
    name: &str,
    args: &Value,
) -> Result<Vec<Value>, String> {
    match name {
        "check_project" => {
            let path = args["path"]
                .as_str()
                .ok_or("[invalid_input] 'path' is required")?;
            let v = s.core.call("mate.check", json!({ "path": path })).await?;
            Ok(vec![text(&compact(&json!({
                "answer": v["answer"], "opens": v["opens"], "kind": v["kind"],
                "reasons": reasons_brief(&v["reasons"]),
            })))])
        }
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
                    let mut p = json!({ "fp": e["fingerprint"], "category": e["category"], "origin": e["origin"],
                        "at": location(e), "msg": first_line(e["message"].as_str().unwrap_or(""), 240),
                        "count": e["count"], "stack_frames": e["stack_frames"] });
                    if e["severity"] == "warning" {
                        p["severity"] = json!("warning"); // TB-76: the app works all the same
                    }
                    if e["may_remain"] == true {
                        p["may_remain"] = json!(true); // TB-48
                    }
                    p
                })
                .collect();
            Ok(vec![text(&compact(
                &json!({ "total": v["total"], "by_category": v["counts"], "problems": entries }),
            ))])
        }
        "get_diagnostic" => {
            let fp = args["fingerprint"]
                .as_str()
                .ok_or("[invalid_input] 'fingerprint' is required")?;
            let e = s
                .core
                .call("diagnostics.get", json!({ "fingerprint": fp }))
                .await?;
            let frames: Vec<&str> = e["stack"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            let mut r = json!({
                "fp": fp, "category": e["category"], "origin": e["origin"], "source": e["source"],
                "count": e["count"], "at": location(&e), "message": e["message"],
                "stack": frames.iter().take(40).collect::<Vec<_>>(),
                "more_frames": frames.len().saturating_sub(40),
            });
            if !e["context"].is_null() {
                r["context"] = e["context"].clone();
            }
            if e["may_remain"] == true {
                r["may_remain"] = json!(true);
            }
            // AUD-P1-11: the source lines around the location, when the Core could read them
            if let Some(lines) = e["code"]["lines"].as_array() {
                r["code"] = json!({ "first": e["code"]["first"], "line": e["code"]["line"], "lines": lines });
            }
            Ok(vec![text(&compact(&r))])
        }
        "get_logs" => {
            let limit = args["limit"].as_u64().unwrap_or(50).clamp(1, 200);
            let v = s.core
                .call(
                    "logs.tail",
                    json!({ "limit": limit, "source": args["source"].as_str(), "level": args["level"].as_str(), "grep": args["grep"].as_str() }),
                )
                .await?;
            let lines: Vec<Value> = v["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|l| {
                    json!({ "level": l["level"].as_str().unwrap_or("I"), "source": l["source"], "tag": l["tag"],
                        "text": first_line(l["text"].as_str().unwrap_or(""), 400) })
                })
                .collect();
            Ok(vec![text(&compact(&json!({ "lines": lines })))])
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
            let mut info = json!({ "width": w, "height": h });
            if let (Some(dw), Some(dh)) = (v["device_width"].as_u64(), v["device_height"].as_u64())
            {
                info["device_width"] = json!(dw);
                info["device_height"] = json!(dh);
                if w > 0 {
                    #[allow(clippy::cast_precision_loss)]
                    let f = dw as f64 / w as f64;
                    info["scale"] = json!((f * 100.0).round() / 100.0);
                    info["note"] = json!(format!("tap/swipe take device pixels: multiply image coordinates by {f:.2} (or use ui_tree centres)"));
                }
            }
            Ok(vec![
                json!({ "type": "image", "data": crate::base64(&png), "mimeType": "image/png" }),
                text(&compact(&info)),
            ])
        }
        "ui_tree" => {
            let v = s
                .core
                .call("device.ui", json!({ "own_app_only": true }))
                .await?;
            let elements: Vec<Value> = v["nodes"]
                .as_array()
                .into_iter()
                .flatten()
                .take(150)
                .map(|n| {
                    let mut e = json!({ "center": n["center"], "class": n["class"],
                        "clickable": n["clickable"] == true, "scrollable": n["scrollable"] == true });
                    for k in ["text", "id", "desc"] {
                        if let Some(x) = n[k].as_str().filter(|x| !x.is_empty()) {
                            e[k] = json!(first_line(x, 80));
                        }
                    }
                    e
                })
                .collect();
            // TB-10: the runtime says when a web page gave no content
            let note = v["note"].as_str().map_or_else(
                || "centre in device pixels".to_string(),
                |n| format!("centre in device pixels; {n}"),
            );
            Ok(vec![text(&compact(
                &json!({ "count": v["count"], "elements": elements, "note": note }),
            ))])
        }
        "list_device_profiles" => {
            let v = s.core.call("device.profiles", json!({})).await?;
            let p: Vec<Value> = v["profiles"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|p| json!({ "profile": p["profile"]["id"], "size": p["size"], "class": p["profile"]["class"], "exists": !p["avd"].is_null() }))
                .collect();
            Ok(vec![text(&compact(&json!({ "profiles": p })))])
        }
        "tap" => {
            let (x, y) = (int(args, "x")?, int(args, "y")?);
            s.core
                .call("device.input", json!({ "action": "tap", "x": x, "y": y }))
                .await?;
            Ok(vec![text(&compact(
                &json!({ "done": "tap", "x": x, "y": y }),
            ))])
        }
        "swipe" => {
            let p = json!({ "action": "swipe", "x": int(args, "x")?, "y": int(args, "y")?,
                "x2": int(args, "x2")?, "y2": int(args, "y2")?, "ms": args["ms"].as_u64() });
            s.core.call("device.input", p).await?;
            Ok(vec![text(&compact(&json!({ "done": "swipe" })))])
        }
        "type_text" => {
            let t = args["text"]
                .as_str()
                .ok_or("[invalid_input] 'text' is required")?;
            s.core
                .call("device.input", json!({ "action": "text", "text": t }))
                .await?;
            Ok(vec![text(&compact(
                &json!({ "done": "type_text", "chars": t.chars().count() }),
            ))])
        }
        "press_key" => {
            let k = args["key"]
                .as_str()
                .ok_or("[invalid_input] 'key' is required")?;
            s.core
                .call("device.input", json!({ "action": "key", "key": k }))
                .await?;
            Ok(vec![text(&compact(
                &json!({ "done": "press_key", "key": k }),
            ))])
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
                    let mut r =
                        json!({ "status": "not_running", "hint": "nothing runs: use run_project" });
                    if let Some(e) = v["error"].as_str() {
                        r["error"] = json!(first_line(e, 300));
                        r["hint"] = json!("the last run failed: see `error` and get_diagnostics, then run_project again");
                    }
                    r
                }
                _ => {
                    let (problems, verdict) = fix_step(s, &v).await;
                    let mut r = json!({ "status": "ready", "waited_s": v["waited_s"],
                        "app_alive": v["alive"],
                        "problems": problems.iter().take(5).map(|p| json!({
                            "fp": p["fp"], "category": p["category"], "at": p["at"],
                            "msg": first_line(p["msg"].as_str().unwrap_or(""), 160) })).collect::<Vec<_>>() });
                    if let Some((done, next)) = verdict {
                        r["done"] = json!(done);
                        r["next"] = json!(next);
                    }
                    r
                }
            };
            Ok(vec![text(&compact(&r))])
        }
        "run_project" => {
            let path = args["path"]
                .as_str()
                .ok_or("[invalid_input] 'path' is required")?;
            let mut params = json!({ "path": path, "profile": args["profile"].as_str(), "device": args["device"].as_str(), "module": args["module"].as_str(), "watch": true, "answer_after_ms": RUN_ANSWER_MS });
            if let Some(route) = args["route"].as_str() {
                params["route"] = json!(route);
                params["accept_limits"] = json!(args["accept_limits"] == true);
            }
            let v = s.core.call("project.run", params).await?;
            if v["status"] == "busy" {
                return Ok(vec![text(&compact(
                    &json!({ "status": "busy", "running": v["running"], "waited_s": v["waited_s"],
                    "hint": "the build goes on: call wait_for_app until it is ready; tell the user what is running if it takes long" }),
                ))]);
            }
            if v["status"] == "needs_choice" {
                return Ok(vec![text(&compact(&choice(&v["choice"])))]);
            }
            let mut r = json!({ "status": v["status"], "adapter": v["adapter"], "package": v["package"],
                "device": v["serial"], "seconds": v["seconds"], "watching": v["watching"] });
            if v["route"] == "preview" {
                r["in"] = json!("TUMR Mate");
            }
            if v["note"].is_string() {
                r["note"] = v["note"].clone();
            }
            if let Some(e) = v["error"].as_str() {
                r["error"] = json!(first_line(e, 300));
                r["problems"] = json!(problems_brief(&v["problems"], 5));
            }
            Ok(vec![text(&compact(&r))])
        }
        "run_tests" => {
            let path = args["path"]
                .as_str()
                .ok_or("[invalid_input] 'path' is required")?;
            let v = s
                .core
                .call(
                    "project.test",
                    json!({ "path": path, "module": args["module"].as_str(), "answer_after_ms": RUN_ANSWER_MS }),
                )
                .await?;
            let mut r = json!({ "status": v["status"], "seconds": v["seconds"] });
            match v["status"].as_str() {
                Some("busy") => {
                    r["running"] = v["running"].clone();
                    r["hint"] = json!("the tests go on: call run_tests again for the result");
                }
                Some("no_tests") => {
                    r["hint"] = json!("the project has no unit tests yet");
                }
                _ => {
                    for k in ["passed", "failed", "skipped"] {
                        if !v[k].is_null() {
                            r[k] = v[k].clone();
                        }
                    }
                    let all = v["failures"].as_array().map_or(&[][..], Vec::as_slice);
                    if !all.is_empty() {
                        r["failures"] = all
                            .iter()
                            .take(TEST_FAILURES)
                            .map(|p| json!({ "at": location(p), "msg": first_line(p["message"].as_str().unwrap_or(""), 300) }))
                            .collect();
                    }
                    if all.len() > TEST_FAILURES {
                        r["more"] = json!(all.len() - TEST_FAILURES);
                    }
                    if let Some(e) = v["error"].as_str() {
                        r["error"] = json!(first_line(e, 600));
                    }
                }
            }
            Ok(vec![text(&compact(&r))])
        }
        "stop_app" => {
            let v = s.core.call("project.stop", json!({})).await?;
            Ok(vec![text(&compact(
                &json!({ "stopped": !v["stopped"].is_null() }),
            ))])
        }
        "add_device_size" => {
            let v = s.core.call("device.size_add", args.clone()).await?;
            Ok(vec![text(&compact(&v))])
        }
        "remove_device_size" => {
            let v = s.core.call("device.size_remove", args.clone()).await?;
            Ok(vec![text(&compact(&v))])
        }
        "switch_device" => {
            let p = args["profile"]
                .as_str()
                .ok_or("[invalid_input] 'profile' is required")?;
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
            let d = args["device"]
                .as_str()
                .ok_or("[invalid_input] 'device' is required")?;
            let v = s.core.call("device.info", json!({ "id": d })).await?;
            Ok(vec![text(&compact(
                &json!({ "device": d, "status": v["status"], "info": v["info"] }),
            ))])
        }
        "device_capabilities" => {
            let d = args["device"]
                .as_str()
                .ok_or("[invalid_input] 'device' is required")?;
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
            let lines: Vec<Value> = all[all
                .len()
                .saturating_sub(usize::try_from(limit).unwrap_or(50))..]
                .iter()
                .map(|l| {
                    json!({ "level": l["level"].as_str().unwrap_or("I"), "tag": l["tag"],
                        "text": first_line(l["text"].as_str().unwrap_or(""), 400) })
                })
                .collect();
            let mut r = json!({ "streaming": v["streaming"] != false, "lines": lines });
            if let Some(n) = v["note"].as_str() {
                r["note"] = json!(n);
            }
            Ok(vec![text(&compact(&r))])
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

#[cfg(test)]
mod choice_tests {
    use super::choice;
    use serde_json::json;

    /// MATE-126: an app of its own lands on the user's device, so the agent asks first.
    #[test]
    fn every_way_to_an_own_app_asks_the_user() {
        for reason in [
            "limits",
            "no-mate",
            "custom-mate",
            "flutter",
            "not-in-mate",
            "prebuild",
        ] {
            let hint = choice(&json!({ "reason": reason }))["hint"].to_string();
            assert!(
                hint.contains("ask") || hint.contains("Ask"),
                "{reason}: {hint}"
            );
        }
        let web = choice(&json!({ "reason": "not-in-mate", "own_app": false }));
        assert!(!web["hint"].to_string().contains("own app;"), "{web}");
        assert!(!web["hint"].to_string().contains("install it as"), "{web}");
    }
}
