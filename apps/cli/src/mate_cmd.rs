//! TMW-01: `tumr mate …`. Built so far: `status`, `check` (TMW-02), and the frame of `start` and `stop`. Hidden in
//! `tumr --help` until TUMR Mate has its first release.
//!
//! Exit codes: 0 done · 1 failed (device, Mate) · 2 wrong use · 3 a choice is needed.

use std::path::Path;
use std::process::ExitCode;

use serde_json::{json, Value};
use tumr_api::methods;

use crate::core_process::CoreTarget;
use crate::fail;

async fn call(target: &CoreTarget, method: &str, params: Value) -> Result<Value, String> {
    let (mut c, _) = target.connect_or_start().await?;
    c.call(method, params).await.map_err(|e| e.to_string())
}

/// `tumr mate status`: 0 when it could look, also without Mate; 1 without a device.
pub async fn status(target: &CoreTarget, device: Option<String>, as_json: bool) -> ExitCode {
    let v = match call(target, methods::MATE_STATUS, json!({ "target": device })).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", status_text(&v));
    }
    if v["device"].is_null() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn status_text(v: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(d) = v["device"].as_str() {
        let api = v["api"].as_u64().map(|a| format!(" (API {a})"));
        lines.push(format!("Device: {d}{}", api.unwrap_or_default()));
        let mates = v["mates"].as_array().map_or(&[][..], Vec::as_slice);
        if mates.is_empty() {
            lines.push("TUMR Mate: not installed".into());
        }
        for m in mates {
            let s = |k: &str| m[k].as_str().unwrap_or("?");
            let running = if m["running"] == true {
                ", running"
            } else {
                ""
            };
            lines.push(format!(
                "TUMR Mate: {} ({}, {}{running})",
                s("version"),
                s("kind"),
                s("package")
            ));
            for (name, version) in m["engines"].as_object().into_iter().flatten() {
                lines.push(format!("  {name}: {}", version.as_str().unwrap_or("?")));
            }
        }
    } else {
        let why = v["device_note"].as_str().unwrap_or("none in use");
        lines.push(format!("Device: {why}"));
    }
    let key = v["debug_key_sha256"].as_str();
    lines.push(format!(
        "TUMR's debug key (SHA-256): {}",
        key.unwrap_or("made with the first Android build")
    ));
    lines.join("\n") + "\n"
}

/// `tumr mate check`.
pub async fn check(
    target: &CoreTarget,
    path: &Path,
    device: Option<String>,
    mate: Option<String>,
    as_json: bool,
) -> ExitCode {
    let folder = crate::session_cmd::absolute(path);
    if !path.is_dir() {
        eprintln!("tumr: {folder} is not a folder");
        return ExitCode::from(2);
    }
    let params = json!({ "path": folder, "target": device, "package": mate });
    let v = match call(target, methods::MATE_CHECK, params).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", check_text(&v));
    }
    if v["opens"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(3)
    }
}

fn check_text(v: &Value) -> String {
    let project = v["project"].as_str().unwrap_or("The project");
    let run = format!("`tumr run \"{project}\"`");
    let (answer, meaning) = match v["answer"].as_str().unwrap_or_default() {
        "ready" => ("Ready", "nothing was found that TUMR Mate cannot do".into()),
        "limited" => (
            "Limited",
            format!("it opens in TUMR Mate; the parts below work in the app itself: {run}"),
        ),
        "custom-mate" => (
            "Needs a custom Mate",
            format!("TUMR Mate does not contain all of its modules. As its own app: {run}"),
        ),
        "full-only" => ("Full only", format!("it runs as its own app: {run}")),
        "not-on-this-device" => ("Not on this device", "it needs a newer Android".into()),
        _ => ("Not known yet", "not everything could be read".into()),
    };
    let mut lines = vec![format!("{project}: {answer} — {meaning}")];
    for r in v["reasons"].as_array().into_iter().flatten() {
        let s = |k: &str| r[k].as_str().unwrap_or_default();
        let note = if r["proven"] == false {
            " (from the documentation, not tested)"
        } else {
            ""
        };
        lines.push(format!("  - {}{note}  [{}]", s("text"), s("file")));
    }
    let expo = v["mate"]["expo"].as_str().unwrap_or("?");
    let sdk = expo.split('.').next().unwrap_or(expo);
    if v["mate"]["package"].is_null() {
        lines.push(format!(
            "Checked against the standard TUMR Mate for Expo SDK {sdk}; none is installed on a device."
        ));
    } else if let Some(m) = v["needs_mate"].as_str() {
        lines.push(format!(
            "Another standard TUMR Mate has the project's version: {m}. It is not on the device."
        ));
    }
    lines.join("\n") + "\n"
}

/// AP-04: `tumr mate install`: looks, shows, asks, installs.
pub async fn install(
    target: &CoreTarget,
    apk: &Path,
    device: Option<String>,
    yes: bool,
) -> ExitCode {
    use std::io::{IsTerminal, Write};
    if !apk.is_file() {
        eprintln!("tumr: {} does not exist", apk.display());
        return ExitCode::from(2);
    }
    let params = |confirmed: bool| json!({ "apk": crate::session_cmd::absolute(apk), "target": device, "confirmed": confirmed });
    let plan = match call(target, methods::MATE_INSTALL, params(false)).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if let Some(why) = plan["refused"].as_str() {
        eprintln!("tumr: {why}");
        return ExitCode::from(3);
    }
    println!("{}", install_text(&plan));
    if !yes {
        if !std::io::stdin().is_terminal() {
            eprintln!("tumr: nobody can answer here; nothing was installed (`--yes` installs without asking)");
            return ExitCode::from(3);
        }
        print!("Install it now? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if !matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
            println!("Nothing was installed.");
            return ExitCode::from(3);
        }
    }
    println!("Installing. A phone may ask you to allow it: look at its screen.");
    match call(target, methods::MATE_INSTALL, params(true)).await {
        Ok(v) if v["done"] == true => {
            println!(
                "TUMR Mate {} is on {}.",
                v["version"].as_str().unwrap_or("?"),
                v["device"].as_str().unwrap_or("the device")
            );
            ExitCode::SUCCESS
        }
        Ok(v) => fail(v["refused"].as_str().unwrap_or("it was not installed")),
        Err(e) => fail(&e),
    }
}

fn install_text(v: &Value) -> String {
    let s = |k: &str| v[k].as_str().unwrap_or("?");
    let what = match v["installed"].as_str() {
        Some(old) if old == s("version") => format!("install version {old} again"),
        Some(old) => format!("update from {old} to {}", s("version")),
        None => format!("install version {}", s("version")),
    };
    let key = match s("signed_by") {
        "release" => "signed with TUMR Mate's release key".to_string(),
        "tumr-debug" => "a test build, signed with TUMR's debug key on this PC".to_string(),
        _ => format!(
            "NOT signed by TUMR; its key has the SHA-256 {}",
            s("sha256")
        ),
    };
    let projects = if v["keeps_projects"] == true {
        "the projects in it stay"
    } else {
        "a new app on the device"
    };
    let megabytes = v["bytes"].as_u64().unwrap_or(0) / 1_000_000;
    format!(
        "TUMR Mate ({}) on {}: {what}\n  {megabytes} MB, {key}\n  {projects}",
        s("package"),
        s("device")
    )
}

/// `tumr mate start`: checks the folder, the device and Mate. Opening the project follows with
/// TMW-03; until then every way ends with a code and the command that runs the project today.
pub async fn start(target: &CoreTarget, path: &Path, device: Option<String>) -> ExitCode {
    let folder = crate::session_cmd::absolute(path);
    if !path.is_dir() {
        eprintln!("tumr: {folder} is not a folder");
        return ExitCode::from(2);
    }
    match call(target, methods::MATE_STATUS, json!({ "target": device })).await {
        Ok(v) => {
            let (code, message) = start_outcome(&v, &folder);
            eprintln!("tumr: {message}");
            ExitCode::from(code)
        }
        Err(e) => fail(&e),
    }
}

fn start_outcome(v: &Value, folder: &str) -> (u8, String) {
    let Some(device) = v["device"].as_str() else {
        let why = v["device_note"].as_str().unwrap_or("no device is in use");
        return (1, why.to_string());
    };
    let own_app = format!("To run the project as its own app: `tumr run \"{folder}\"`");
    if v["preview_supported"] == false {
        return (
            3,
            format!("TUMR Mate needs Android 11 or newer on {device}. {own_app}"),
        );
    }
    // a POC or other build is no Mate a project can be opened in
    let usable = v["mates"]
        .as_array()
        .is_some_and(|m| m.iter().any(|m| m["kind"] != "other"));
    if !usable {
        return (
            3,
            format!("TUMR Mate is not installed on {device}: `tumr mate install --apk <file>`. {own_app}"),
        );
    }
    (
        1,
        format!("this TUMR version does not open projects in TUMR Mate yet. {own_app}"),
    )
}

/// `tumr mate stop`: nothing can be open before `start` opens projects.
pub fn stop() -> ExitCode {
    println!("No project was opened with `tumr mate start`.");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on_device(kinds: &[&str]) -> Value {
        let mates: Vec<Value> = kinds
            .iter()
            .map(|k| json!({ "kind": k, "package": "p", "version": "1.0", "engines": { "expo": "58.1.0" } }))
            .collect();
        json!({ "device": "emulator-5554", "api": 36, "preview_supported": true, "mates": mates })
    }

    #[test]
    fn start_ends_with_the_documented_codes() {
        let code = |v: &Value| start_outcome(v, "C:/p").0;
        assert_eq!(code(&json!({ "device": null, "device_note": "none" })), 1);
        assert_eq!(code(&on_device(&[])), 3);
        assert_eq!(code(&on_device(&["other"])), 3);
        assert_eq!(code(&on_device(&["standard"])), 1);
        let mut old = on_device(&["standard"]);
        old["preview_supported"] = false.into();
        assert_eq!(code(&old), 3);
        let (_, m) = start_outcome(&on_device(&[]), "C:/my app");
        assert!(m.contains("tumr run \"C:/my app\""), "{m}");
    }

    #[test]
    fn the_question_names_device_version_key_and_projects() {
        let mut v = json!({ "device": "d-1", "package": "com.tumr.mate", "version": "0.2.0", "installed": null,
            "bytes": 203_191_069, "signed_by": "release", "sha256": "ab", "keeps_projects": false });
        let t = install_text(&v);
        for part in [
            "on d-1: install version 0.2.0",
            "203 MB",
            "release key",
            "a new app",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        v["installed"] = "0.1.0".into();
        v["keeps_projects"] = true.into();
        v["signed_by"] = "other".into();
        let t = install_text(&v);
        for part in [
            "update from 0.1.0 to 0.2.0",
            "NOT signed by TUMR",
            "projects in it stay",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
    }

    #[test]
    fn status_names_version_engines_device_and_key() {
        let mut v = on_device(&["standard", "custom"]);
        v["debug_key_sha256"] = "ab12".into();
        let t = status_text(&v);
        for part in [
            "emulator-5554 (API 36)",
            "1.0 (standard, p)",
            "1.0 (custom, p)",
            "expo: 58.1.0",
            "ab12",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        assert!(status_text(&on_device(&[])).contains("not installed"));
    }
}
