//! `tumr device use`, `tumr session`, `tumr app`, `tumr screenshot`, `tumr ui`, `tumr input`,
//! `tumr device posture` (steps 2.5 / 2.6).

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use serde_json::Value;
use tumr_api::methods;

use crate::core_process::CoreTarget;
use crate::fail;

/// Absolute form of a user-given path (relative to the current folder).
pub fn absolute(p: &Path) -> String {
    std::path::absolute(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .display()
        .to_string()
}

async fn call(target: &CoreTarget, method: &str, params: Value) -> Result<Value, String> {
    let mut c = target.connect_or_start().await.map(|(c, _)| c)?;
    c.call(method, params).await.map_err(|e| e.to_string())
}

/// Calls a method and prints the result as JSON.
pub async fn call_print(target: &CoreTarget, method: &str, params: Value) -> ExitCode {
    match call(target, method, params).await {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

fn print_session(v: &Value) {
    let s = &v["session"];
    if s.is_null() {
        println!("No session. Start one with `tumr device use <profile>`.");
        return;
    }
    println!(
        "Session {}  {}  [{}]",
        s["id"].as_str().unwrap_or("?"),
        s["avd"].as_str().unwrap_or("?"),
        s["state"].as_str().unwrap_or("?")
    );
    if let Some(serial) = s["serial"].as_str() {
        println!("  device: {serial}");
    }
    if let Some(app) = s["app"].as_str() {
        println!("  app:    {app}");
    }
    if let Some(d) = s["detail"].as_str() {
        println!("  note:   {d}");
    }
    let b = &v["boot"];
    if !b.is_null() {
        println!(
            "  boot:   {} in {} s (screen {})",
            b["mode"].as_str().unwrap_or("?"),
            b["seconds"],
            if b["health"]["ok"] == true {
                "renders"
            } else {
                "BLACK"
            }
        );
    }
}

/// USB-207: asks the user to type the package name before data is deleted. A terminal that
/// cannot ask (scripts, agents) refuses; `--yes` skips the question.
pub fn confirm_package(what: &str, package: &str) -> bool {
    use std::io::{BufRead, IsTerminal, Write};
    if !std::io::stdin().is_terminal() {
        eprintln!("tumr: this would {what} {package} on the device and cannot be undone; run it in a terminal to confirm, or add --yes");
        return false;
    }
    print!(
        "This will {what} {package} on the device. It cannot be undone.
Type the package name to continue: "
    );
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    if line.trim() == package {
        true
    } else {
        eprintln!("tumr: not confirmed; nothing was changed");
        false
    }
}

#[allow(clippy::fn_params_excessive_bools)]
pub async fn use_profile(
    target: &CoreTarget,
    profile: &str,
    api: Option<String>,
    cold: bool,
    apk: Option<PathBuf>,
    package: Option<String>,
    json: bool,
) -> ExitCode {
    if !json {
        println!("Starting a session on {profile}...");
    }
    // USB-106: a device ID names a phone
    let mut params = serde_json::json!({
        "profile": profile, "api": api, "cold": cold,
        "apk": apk.as_deref().map(absolute), "package": package,
    });
    if profile.starts_with("d-") {
        params["device"] = profile.into();
        params["profile"] = "standard".into();
    }
    match call(target, methods::SESSION_START, params).await {
        Ok(v) if json => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Ok(v) => {
            print_session(&v);
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// `tumr session follow`: one `session.wait` at a time (SES-002); prints each change.
pub async fn follow(target: &CoreTarget, json: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let mut since = 0u64;
    loop {
        let v: Value = match c
            .call(
                methods::SESSION_WAIT,
                serde_json::json!({ "since": since, "timeout_ms": 30_000 }),
            )
            .await
        {
            Ok(v) => v,
            Err(e) => return fail(&e.to_string()),
        };
        // the first answer is the current state; after that only changes are printed
        let first = since == 0;
        since = v["version"].as_u64().unwrap_or(since);
        if !first && v["changed"] != true {
            continue; // timed out without a change: ask again
        }
        if json {
            println!("{}", serde_json::to_string(&v).unwrap_or_default());
        } else {
            let s = &v["session"];
            if s.is_null() {
                println!("session: none");
            } else {
                println!(
                    "session {}: {}{}{}",
                    s["id"].as_str().unwrap_or("?"),
                    s["state"].as_str().unwrap_or("?"),
                    s["serial"]
                        .as_str()
                        .map(|x| format!(" on {x}"))
                        .unwrap_or_default(),
                    s["app"]
                        .as_str()
                        .map(|x| format!(" · {x}"))
                        .unwrap_or_default()
                );
            }
        }
    }
}

pub async fn status(target: &CoreTarget, json: bool) -> ExitCode {
    let v = match call(target, methods::SESSION_STATUS, Value::Null).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    print_session(&v);
    if let Some(ev) = v["events"].as_array().filter(|e| !e.is_empty()) {
        println!("  recent events:");
        for e in ev.iter().rev().take(6).rev() {
            println!(
                "    {} → {} ({}){}",
                e["from_state"].as_str().unwrap_or("?"),
                e["to_state"].as_str().unwrap_or("?"),
                e["event"].as_str().unwrap_or("?"),
                e["detail"]
                    .as_str()
                    .map(|d| format!(": {d}"))
                    .unwrap_or_default()
            );
        }
    }
    if let Some(ps) = v["processes"].as_array().filter(|p| !p.is_empty()) {
        println!("  supervised processes:");
        for p in ps {
            println!(
                "    {:<34} {:<10} pid {}  restarts {}",
                p["name"].as_str().unwrap_or("?"),
                p["state"].as_str().unwrap_or("?"),
                p["pid"],
                p["restarts"]
            );
        }
    }
    if let Some(ports) = v["ports"].as_array().filter(|p| !p.is_empty()) {
        let list: Vec<String> = ports
            .iter()
            .map(|p| format!("{} ({})", p["port"], p["owner"].as_str().unwrap_or("?")))
            .collect();
        println!("  ports: {}", list.join(", "));
    }
    ExitCode::SUCCESS
}

pub async fn stop(target: &CoreTarget) -> ExitCode {
    match call(target, methods::SESSION_STOP, Value::Null).await {
        Ok(v) => {
            print_session(&v);
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

pub async fn screenshot(
    target: &CoreTarget,
    out: Option<PathBuf>,
    serial: Option<String>,
    json: bool,
    any_app: bool,
) -> ExitCode {
    let v = match call(
        target,
        methods::DEVICE_SCREENSHOT,
        serde_json::json!({ "target": serial, "any_app": any_app }),
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let saved = v["path"].as_str().unwrap_or_default().to_string();
    if let Some(o) = &out {
        if let Err(e) = std::fs::copy(&saved, o) {
            return fail(&format!(
                "cannot copy the screenshot to {}: {e}",
                o.display()
            ));
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        println!(
            "{}x{} screenshot via {} in {} ms\n  {}",
            v["width"],
            v["height"],
            v["source"].as_str().unwrap_or("?"),
            v["ms"],
            out.as_deref().map_or(saved.clone(), absolute)
        );
    }
    ExitCode::SUCCESS
}

/// TB-29: a label as one line of `tumr ui`: whole with `full`, else its first 40 characters, with
/// "…" in place of the last one when there is more.
fn ui_label(text: &str, full: bool) -> String {
    const WIDTH: usize = 40;
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if full || line.chars().count() <= WIDTH {
        return line;
    }
    let cut: String = line.chars().take(WIDTH - 1).collect();
    format!("{}…", cut.trim_end())
}

pub async fn ui(
    target: &CoreTarget,
    serial: Option<String>,
    json: bool,
    any_app: bool,
    full: bool,
) -> ExitCode {
    let v = match call(
        target,
        methods::DEVICE_UI,
        serde_json::json!({ "target": serial, "any_app": any_app }),
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    println!("{} elements ({} ms)", v["count"], v["ms"]);
    if let Some(n) = v["note"].as_str() {
        println!("  note: {n}");
    }
    for n in v["nodes"].as_array().into_iter().flatten() {
        let label = [n["text"].as_str(), n["desc"].as_str(), n["id"].as_str()]
            .into_iter()
            .flatten()
            .find(|s| !s.is_empty())
            .unwrap_or("");
        println!(
            "  {:<14} {:<40} at {},{}{}",
            n["class"].as_str().unwrap_or("?"),
            ui_label(label, full),
            n["center"][0],
            n["center"][1],
            if n["clickable"] == true {
                "  (clickable)"
            } else {
                ""
            }
        );
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_cut_label_says_so() {
        // TB-29: half a sentence looked like the whole text
        let long = "Please read the whole sentence before you press the button";
        let cut = super::ui_label(long, false);
        assert_eq!(cut, "Please read the whole sentence before y…");
        assert_eq!(cut.chars().count(), 40);
        assert_eq!(super::ui_label(long, true), long);
        let exact = "x".repeat(40);
        assert_eq!(super::ui_label(&exact, false), exact);
        assert_eq!(super::ui_label("two\nlines", true), "two lines");
    }
}
