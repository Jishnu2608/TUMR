//! TMW-01: `tumr mate …`: `start` and `stop` (TMW-03), `status`, `check` (TMW-02), `install` (AP-04).
//! Hidden in `tumr --help` until TUMR Mate has its first release.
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
    if let Some(p) = v["open"].as_str() {
        lines.push(format!("Open in TUMR Mate: {p}"));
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
    apk: Option<&Path>,
    device: Option<String>,
    yes: bool,
) -> ExitCode {
    use std::io::{IsTerminal, Write};
    if let Some(apk) = apk.filter(|a| !a.is_file()) {
        eprintln!("tumr: {} does not exist", apk.display());
        return ExitCode::from(2);
    }
    // empty: TUMR Mate's release
    let file = apk.map(crate::session_cmd::absolute).unwrap_or_default();
    let params = |confirmed: bool| json!({ "apk": file, "target": device, "confirmed": confirmed });
    let looked =
        crate::run_cmd::with_progress(target, methods::MATE_INSTALL, params(false), false).await;
    let plan = match looked {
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

/// What `tumr mate start` was asked for.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub path: std::path::PathBuf,
    pub device: Option<String>,
    pub profile: Option<String>,
    /// Open it also when parts of it will not work in Mate.
    pub preview: bool,
    pub json: bool,
}

/// `tumr mate start`: opens the project in Mate and stays: it says what happens to the project and
/// closes it at Ctrl+C. Without a person at the terminal it ends as soon as the project is open.
pub async fn start(target: &CoreTarget, a: Start) -> ExitCode {
    use std::io::IsTerminal;
    let folder = crate::session_cmd::absolute(&a.path);
    if !a.path.is_dir() {
        eprintln!("tumr: {folder} is not a folder");
        return ExitCode::from(2);
    }
    let person = !a.json && std::io::stdin().is_terminal();
    let mut limits = a.preview;
    let v = loop {
        let params = json!({ "path": folder, "route": "preview", "accept_limits": limits,
            "device": a.device, "profile": a.profile });
        if !a.json {
            println!("Opening {folder} in TUMR Mate ...");
        }
        let run = crate::run_cmd::with_progress(target, methods::PROJECT_RUN, params, a.json).await;
        let v = match run {
            Ok(v) => v,
            Err(e) => return fail(&e),
        };
        if v["status"] != "needs_choice" {
            break v;
        }
        if a.json {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            return ExitCode::from(3);
        }
        let choice = &v["choice"];
        println!("{}", choice_text(choice, &folder));
        // MATE-082: a phone without Mate can also get it with its camera
        if choice["reason"] == "no-mate" {
            if let Some(code) = install_code(target).await.filter(|_| person) {
                println!("{code}");
            }
        }
        if choice["reason"] != "limits" || !person || !yes("Open it in TUMR Mate anyway?") {
            return ExitCode::from(3);
        }
        limits = true;
    };
    if a.json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    }
    if v["status"] != "running" {
        if !a.json {
            crate::run_cmd::print_failure(&v);
        }
        return ExitCode::FAILURE;
    }
    let name = v["shown_in"]["name"].as_str().unwrap_or("The project");
    let device = v["serial"].as_str().unwrap_or("the device");
    if a.json {
        return ExitCode::SUCCESS;
    }
    println!(
        "{name} is open in TUMR Mate on {device} ({} s). Saved changes show at once.",
        v["seconds"]
    );
    if !person {
        println!("`tumr mate stop` closes it.");
        return ExitCode::SUCCESS;
    }
    println!("Press Ctrl+C to close it.");
    stay(target, name).await
}

/// The QR code that installs TUMR Mate from its release, with the address below it for copying.
async fn install_code(target: &CoreTarget) -> Option<String> {
    let r = call(target, methods::MATE_RELEASE, Value::Null)
        .await
        .ok()?;
    Some(format!(
        "\nInstall TUMR Mate on a phone: scan with the phone's camera. Android asks to allow installs from your browser.\n\n{}{}\nOr plug the phone in: TUMR installs it over USB with `tumr mate install`.",
        r["terminal"].as_str()?,
        r["url"].as_str()?
    ))
}

/// `tumr mate qr`.
pub async fn qr(target: &CoreTarget) -> ExitCode {
    if let Some(code) = install_code(target).await {
        println!("{code}");
        ExitCode::SUCCESS
    } else {
        println!("TUMR Mate has no release yet.");
        ExitCode::FAILURE
    }
}

fn yes(question: &str) -> bool {
    use std::io::Write;
    print!("{question} [y/N] ");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    matches!(answer.trim().to_lowercase().as_str(), "y" | "yes")
}

/// Why the project did not open, and what to do.
fn choice_text(c: &Value, folder: &str) -> String {
    let own_app = format!("As its own app: `tumr run \"{folder}\"`");
    let mut lines = vec![format!(
        "{}.",
        c["message"].as_str().unwrap_or("It did not open")
    )];
    for r in c["reasons"].as_array().into_iter().flatten() {
        let s = |k: &str| r[k].as_str().unwrap_or_default();
        lines.push(format!("  - {}  [{}]", s("text"), s("file")));
    }
    lines.push(match c["reason"].as_str() {
        Some("no-mate") => format!("Install it with `tumr mate install`. {own_app}"),
        Some("limits") => format!("To open it anyway: `tumr mate start --preview`. {own_app}"),
        _ => own_app,
    });
    lines.join("\n")
}

/// One line per event, until Ctrl+C or until the project is closed on the device.
async fn stay(target: &CoreTarget, name: &str) -> ExitCode {
    let mut events = cursor(target, methods::PROJECT_STATUS).await;
    let mut problems = cursor(target, methods::DIAGNOSTICS_LIST).await;
    let quit = tokio::signal::ctrl_c();
    tokio::pin!(quit);
    loop {
        tokio::select! {
            _ = &mut quit => {
                println!("Closing {name} ...");
                return match call(target, methods::PROJECT_STOP, Value::Null).await {
                    Ok(_) => ExitCode::SUCCESS,
                    Err(e) => fail(&e),
                };
            }
            () = tokio::time::sleep(std::time::Duration::from_millis(500)) => {}
        }
        let Ok(v) = call(
            target,
            methods::PROJECT_STATUS,
            json!({ "since": events, "limit": 200 }),
        )
        .await
        else {
            continue;
        };
        for e in v["events"].as_array().into_iter().flatten() {
            // problems come below, once each and with their place in the source
            if e["event"] != "problem" {
                if let Some(l) = crate::run_cmd::event_line(e) {
                    println!("{l}");
                }
            }
        }
        events = v["cursor"].as_u64().unwrap_or(events);
        if let Ok(d) = call(
            target,
            methods::DIAGNOSTICS_LIST,
            json!({ "since": problems }),
        )
        .await
        {
            for p in d["entries"].as_array().into_iter().flatten() {
                println!("{}", problem_line(p));
            }
            problems = d["cursor"].as_u64().unwrap_or(problems);
        }
        // a reload keeps the run; only a closed project has none
        if v["run"].is_null() || v["run"]["route"] != "preview" {
            println!("{name} was closed.");
            return ExitCode::SUCCESS;
        }
    }
}

async fn cursor(target: &CoreTarget, method: &str) -> u64 {
    call(target, method, json!({ "since": 0, "limit": 1 }))
        .await
        .ok()
        .and_then(|v| v["cursor"].as_u64())
        .unwrap_or(0)
}

fn problem_line(p: &Value) -> String {
    let at = match (p["file"].as_str(), p["line"].as_u64()) {
        (Some(f), Some(l)) => format!("{f}:{l}  "),
        (Some(f), None) => format!("{f}  "),
        _ => String::new(),
    };
    let level = if p["severity"] == "warning" {
        "warning"
    } else {
        "ERROR"
    };
    format!("  {level}  {at}{}", p["message"].as_str().unwrap_or(""))
}

/// `tumr mate stop`: closes the open project and its dev server.
pub async fn stop(target: &CoreTarget) -> ExitCode {
    let run = match call(target, methods::PROJECT_STATUS, json!({ "limit": 0 })).await {
        Ok(v) => v["run"].clone(),
        Err(e) => return fail(&e),
    };
    if run["route"] != "preview" {
        println!("No project is open in TUMR Mate.");
        return ExitCode::SUCCESS;
    }
    match call(target, methods::PROJECT_STOP, Value::Null).await {
        Ok(_) => {
            println!("Closed {}.", run["project"].as_str().unwrap_or("it"));
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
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
    fn a_choice_names_the_reasons_and_the_ways() {
        let t = choice_text(
            &json!({ "reason": "limits", "message": "parts of it will not work",
                "reasons": [{ "text": "Push messages do not arrive", "file": "package.json" }] }),
            "C:/my app",
        );
        for part in [
            "parts of it will not work.",
            "Push messages do not arrive  [package.json]",
            "tumr mate start --preview",
            "tumr run \"C:/my app\"",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        let t = choice_text(&json!({ "reason": "no-mate", "message": "none" }), "x");
        assert!(
            t.contains("tumr mate install") && !t.contains("--preview"),
            "{t}"
        );
    }

    #[test]
    fn a_problem_is_one_line_with_its_place() {
        let p = json!({ "severity": "error", "file": "App.tsx", "line": 7, "message": "boom" });
        assert_eq!(problem_line(&p), "  ERROR  App.tsx:7  boom");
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
