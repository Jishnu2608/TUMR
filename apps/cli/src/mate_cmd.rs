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
        if v["preview_supported"] == false {
            lines.push("TUMR Mate: needs Android 11 (API 30) or newer; `tumr run` runs projects here as their own app".into());
        } else if mates.is_empty() {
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
            // MATE-139
            let also: Vec<String> = m["older"]
                .as_object()
                .into_iter()
                .flatten()
                .filter(|(name, _)| *name != "flutter")
                .map(|(name, version)| format!("{name} {}", version.as_str().unwrap_or("?")))
                .collect();
            if !also.is_empty() {
                lines.push(format!("  also opens: {}", also.join(", ")));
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
            format!("TUMR Mate lacks its modules or its version of React Native. A Mate made for it: `tumr mate build \"{project}\"`. As its own app: {run}"),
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
        lines.push(format!("  - {}{}{note}{}", s("text"), silent(r), place(r)));
    }
    let expo = v["mate"]["expo"].as_str().unwrap_or("?");
    let sdk = expo.split('.').next().unwrap_or(expo);
    if v["mate"]["package"].is_null() {
        lines.push(format!(
            "Checked against the standard TUMR Mate for Expo SDK {sdk}; none is installed on a device."
        ));
    } else if v["needs_mate"].is_string() {
        lines.push(
            "The TUMR Mate on the device is too old for this project: update it with `tumr mate install`."
                .into(),
        );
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
    use std::io::IsTerminal;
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
        if !matches!(ask("Install it now? [y/N] ").as_str(), "y" | "yes") {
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

/// What `tumr mate build` was asked for.
#[derive(Debug, Clone, Default)]
pub struct Build {
    pub paths: Vec<std::path::PathBuf>,
    pub only: bool,
    pub source: Option<std::path::PathBuf>,
    pub device: Option<String>,
    pub yes: bool,
    pub json: bool,
}

/// TMW-05: `tumr mate build`: looks, shows, asks, builds, installs.
pub async fn build(target: &CoreTarget, a: Build) -> ExitCode {
    use std::io::IsTerminal;
    if let Some(p) = a.paths.iter().find(|p| !p.is_dir()) {
        eprintln!("tumr: {} is not a folder", p.display());
        return ExitCode::from(2);
    }
    let paths: Vec<String> = a
        .paths
        .iter()
        .map(|p| crate::session_cmd::absolute(p))
        .collect();
    let source = a.source.as_deref().map(crate::session_cmd::absolute);
    let params = |confirmed: bool| {
        json!({ "paths": paths, "only": a.only, "source": source, "target": a.device,
            "confirmed": confirmed })
    };
    let show = |v: &Value| {
        if a.json {
            println!("{}", serde_json::to_string_pretty(v).unwrap_or_default());
        }
    };
    let plan = match call(target, methods::MATE_BUILD, params(false)).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if !a.json {
        println!("{}", build_text(&plan));
    }
    if plan["needless"] == true {
        show(&plan);
        return ExitCode::SUCCESS;
    }
    if plan["tools_missing"].is_string() {
        show(&plan);
        return ExitCode::from(3);
    }
    if !a.yes {
        if a.json || !std::io::stdin().is_terminal() {
            show(&plan);
            eprintln!(
                "tumr: nobody can answer here; nothing was built (`--yes` builds without asking)"
            );
            return ExitCode::from(3);
        }
        if !matches!(ask("Build it now? [y/N] ").as_str(), "y" | "yes") {
            println!("Nothing was built.");
            return ExitCode::from(3);
        }
    }
    let done =
        crate::run_cmd::with_progress(target, methods::MATE_BUILD, params(true), a.json).await;
    match done {
        Ok(v) => {
            show(&v);
            if !a.json {
                let on = v["device"].as_str().map_or_else(
                    || {
                        format!(
                            "No device is in use; its file: {}",
                            v["apk"].as_str().unwrap_or("?")
                        )
                    },
                    |d| format!("It is on {d}, beside the standard TUMR Mate."),
                );
                println!(
                    "{} is ready ({}). {on}",
                    v["name"].as_str().unwrap_or("The custom Mate"),
                    duration(v["seconds"].as_u64().unwrap_or(0))
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

fn duration(seconds: u64) -> String {
    if seconds < 90 {
        format!("{seconds} s")
    } else {
        format!("{} min {} s", seconds / 60, seconds % 60)
    }
}

fn build_text(v: &Value) -> String {
    let list = |x: &Value| {
        let all = x.as_array().into_iter().flatten();
        all.filter_map(Value::as_str).collect::<Vec<_>>().join(", ")
    };
    let projects = list(&v["projects"]);
    if v["needless"] == true {
        return format!(
            "{projects}: TUMR Mate has all native parts already; no custom Mate is needed."
        );
    }
    let mut lines = vec![format!(
        "{} for {projects}, with:",
        v["name"].as_str().unwrap_or("A custom TUMR Mate")
    )];
    if let Some(rn) = v["react_native"].as_str() {
        lines.push(format!("  React Native {rn}, the project's own"));
    }
    for p in v["parts"].as_array().into_iter().flatten() {
        lines.push(format!(
            "  {} {} (for {})",
            p["name"].as_str().unwrap_or("?"),
            p["version"].as_str().unwrap_or("?"),
            list(&p["projects"])
        ));
    }
    lines.push("  An app of its own on the device; the standard TUMR Mate stays as it is.".into());
    if let Some(m) = v["tools_missing"].as_str() {
        lines.push(format!("  {m}"));
    }
    // MATE-123
    let gb = |k: &str| v[k].as_u64().map(|b| b / 1_000_000_000);
    if let (Some(needs), Some(free)) = (gb("needs_bytes"), gb("free_bytes")) {
        let drive = v["folder"].as_str().and_then(|f| f.get(..2)).unwrap_or("");
        lines.push(format!(
            "  Building needs {needs} GB on {drive} ({free} GB are free). About 1 GB stays; the rest goes a day after the last build, or with `tumr clean`."
        ));
    }
    lines.push(match v["last_seconds"].as_u64() {
        Some(s) if s > 0 => format!("  The last build took {}.", duration(s)),
        _ => "  The first build takes some minutes; later ones are shorter.".into(),
    });
    lines.join("\n")
}

/// What `tumr mate start` was asked for.
#[derive(Debug, Clone, Default)]
pub struct Start {
    pub path: std::path::PathBuf,
    pub device: Option<String>,
    pub profile: Option<String>,
    /// `preview` (with its limits), `full`, or `auto`: the way chosen last.
    pub route: &'static str,
    pub show_icon: Option<bool>,
    /// Install a missing Mate without asking.
    pub yes: bool,
    pub json: bool,
}

/// What a person chose where the project does not simply open.
enum Way {
    Preview,
    Full,
    Install,
    /// A custom Mate, then in it (TMW-05).
    Build,
    /// The Flutter that TUMR Mate carries, then in it (MATE-144).
    Flutter,
    /// The project's `android` folder, then its own app (MATE-126).
    Prebuild,
}

/// `tumr mate start`: opens the project and stays: it says what happens to the project and closes
/// it at Ctrl+C. Without a person at the terminal it ends as soon as the project is open.
#[allow(clippy::too_many_lines)] // one command from its options to its exit code
pub async fn start(target: &CoreTarget, a: Start) -> ExitCode {
    use std::io::IsTerminal;
    let folder = crate::session_cmd::absolute(&a.path);
    if !a.path.is_dir() {
        eprintln!("tumr: {folder} is not a folder");
        return ExitCode::from(2);
    }
    let person = !a.json && std::io::stdin().is_terminal();
    // MATE-166: "TUMR Mate on my phone" was chosen in the setup, and no device was named
    let mut a = a;
    if a.route == "preview" && a.device.is_none() && a.profile.is_none() {
        if let Some((id, name)) = first_here(target).await {
            if !a.json {
                println!("On {name}, the first of your devices that is here.");
            }
            a.device = Some(id);
        }
    }
    let mut route = a.route;
    let mut installed = false;
    let mut built = false;
    let mut flutter = false;
    let mut prebuild = false;
    let v = loop {
        let params = json!({ "path": folder, "route": route, "accept_limits": route == "preview",
            "show_icon": a.show_icon, "device": a.device, "profile": a.profile, "prebuild": prebuild });
        if !a.json {
            println!("Opening {folder} ...");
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
        if choice["reason"] == "no-mate" && !a.yes {
            if let Some(code) = install_code(target).await.filter(|_| person) {
                println!("{code}");
            }
        }
        let own_app = choice["own_app"] != false;
        match choose(
            choice["reason"].as_str().unwrap_or_default(),
            person,
            a.yes,
            own_app,
        ) {
            Some(Way::Preview) => route = "preview",
            Some(Way::Full) => route = "full",
            Some(Way::Prebuild) if !prebuild => {
                route = "full";
                prebuild = true;
            }
            Some(Way::Install) if !installed => {
                let done = install(target, None, a.device.clone(), a.yes).await;
                if done != ExitCode::SUCCESS {
                    return done;
                }
                installed = true;
            }
            Some(Way::Flutter) if !flutter => {
                let what = json!({ "path": folder, "mate_flutter": true });
                let done = crate::install_cmd::install_params(target, what, true).await;
                if done != ExitCode::SUCCESS {
                    return done;
                }
                flutter = true;
            }
            Some(Way::Build) if !built => {
                let done = build(
                    target,
                    Build {
                        paths: vec![a.path.clone()],
                        device: a.device.clone(),
                        yes: a.yes,
                        ..Build::default()
                    },
                )
                .await;
                if done != ExitCode::SUCCESS {
                    return done;
                }
                built = true;
            }
            _ => return ExitCode::from(3),
        }
    };
    if a.json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    }
    if v["status"] == "installed" {
        if !a.json {
            println!("{}.", v["note"].as_str().unwrap_or("Installed"));
        }
        return ExitCode::SUCCESS;
    }
    if v["status"] != "running" {
        if !a.json {
            crate::run_cmd::print_failure(&v);
        }
        return ExitCode::FAILURE;
    }
    if a.json {
        return ExitCode::SUCCESS;
    }
    let name = Path::new(&folder)
        .file_name()
        .map_or_else(|| "The project".into(), |n| n.to_string_lossy());
    let device = v["serial"].as_str().unwrap_or("the device");
    let how = if v["route"] == "full" {
        "runs as its own app"
    } else {
        "is open in TUMR Mate"
    };
    println!(
        "{name} {how} on {device} ({} s). Saved changes show at once.",
        v["seconds"]
    );
    if let Some(note) = v["note"].as_str() {
        println!("{note}.");
    }
    if !person {
        println!("`tumr mate stop` closes it.");
        return ExitCode::SUCCESS;
    }
    println!("Press Ctrl+C to close it.");
    stay(target, &name, v["route"] == "full").await
}

/// Asks the person what to do; without one only `--yes` installs Mate.
fn choose(reason: &str, person: bool, install: bool, own_app: bool) -> Option<Way> {
    let or_own = |first: &str, letter: &str| {
        if own_app {
            format!("{first}, or run it as its own app? [{letter}/f/N] ")
        } else {
            format!("{first}? [{letter}/N] ")
        }
    };
    let full = |answer: &str| (own_app && matches!(answer, "f" | "full")).then_some(Way::Full);
    match reason {
        "no-mate" if install => Some(Way::Install),
        "flutter" if install => Some(Way::Flutter),
        _ if !person => None,
        "no-mate" => match ask(&or_own("Install TUMR Mate now", "i")).as_str() {
            "i" | "install" => Some(Way::Install),
            other => full(other),
        },
        "custom-mate" => match ask(&or_own("Build a TUMR Mate for it", "b")).as_str() {
            "b" | "build" => Some(Way::Build),
            other => full(other),
        },
        "flutter" => match ask(&or_own("Install that Flutter now", "i")).as_str() {
            "i" | "install" => Some(Way::Flutter),
            other => full(other),
        },
        "limits" => match ask(&or_own("Open it in TUMR Mate anyway", "p")).as_str() {
            "p" | "preview" => Some(Way::Preview),
            other => full(other),
        },
        "prebuild" => matches!(
            ask("Make the android folder and run it as its own app? [y/N] ").as_str(),
            "y" | "yes"
        )
        .then_some(Way::Prebuild),
        // its packages come first; nothing to choose
        "packages" => None,
        _ if !own_app => None,
        _ => matches!(ask("Run it as its own app? [y/N] ").as_str(), "y" | "yes")
            .then_some(Way::Full),
    }
}

/// `tumr mate list`.
pub async fn list(target: &CoreTarget, device: Option<String>, as_json: bool) -> ExitCode {
    let v = match call(target, methods::MATE_LIST, json!({ "target": device })).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if as_json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        print!("{}", list_text(&v));
    }
    ExitCode::SUCCESS
}

fn list_text(v: &Value) -> String {
    let device = v["device"].as_str().unwrap_or("the device");
    let all = v["projects"].as_array().map_or(&[][..], Vec::as_slice);
    if all.is_empty() {
        return format!("No projects on {device} yet. `tumr mate start <folder>` opens one.\n");
    }
    let mut lines = vec![format!("On {device}, the last used first:")];
    for p in all {
        let s = |k: &str| p[k].as_str().unwrap_or_default();
        let mut at = Vec::new();
        if p["in_mate"].is_string() {
            at.push(if p["mate_gone"] == true {
                "was in TUMR Mate, which is not installed any more".to_string()
            } else {
                "in TUMR Mate".to_string()
            });
        }
        if let Some(app) = p["app"].as_str() {
            at.push(format!("own app {app}"));
        }
        let next = if s("route") == "full" {
            "own app"
        } else {
            "TUMR Mate"
        };
        lines.push(format!(
            "  {} ({}): {}; opens next: {next}\n    {}",
            s("name"),
            match s("kind") {
                "gradle-android" => "Kotlin or Java",
                "flutter" => "Flutter",
                "react-native" => "React Native or Expo",
                other => other,
            },
            at.join(", "),
            s("folder")
        ));
    }
    lines.join("\n") + "\n"
}

/// `tumr mate clean`: looks, shows, asks, removes.
pub async fn clean(
    target: &CoreTarget,
    projects: Vec<String>,
    device: Option<String>,
    yes: bool,
) -> ExitCode {
    use std::io::IsTerminal;
    // a folder as it is typed here; a name stays a name
    let projects: Vec<String> = projects
        .into_iter()
        .map(|p| {
            if Path::new(&p).is_dir() {
                crate::session_cmd::absolute(Path::new(&p))
            } else {
                p
            }
        })
        .collect();
    let params = |confirmed: bool| {
        json!({ "target": device, "projects": projects,
            "forget": !projects.is_empty(), "confirmed": confirmed })
    };
    let plan = match call(target, methods::MATE_CLEAN, params(false)).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if plan["items"].as_array().is_none_or(Vec::is_empty) {
        println!("TUMR has installed no own apps there. Nothing to remove.");
        return ExitCode::SUCCESS;
    }
    println!("{}", clean_text(&plan));
    if !yes {
        if !std::io::stdin().is_terminal() {
            eprintln!(
                "tumr: nobody can answer here; nothing was removed (`--yes` removes without asking)"
            );
            return ExitCode::from(3);
        }
        if !matches!(ask("Remove them now? [y/N] ").as_str(), "y" | "yes") {
            println!("Nothing was removed.");
            return ExitCode::from(3);
        }
    }
    let done = match call(target, methods::MATE_CLEAN, params(true)).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let mut failed = false;
    for i in done["items"].as_array().into_iter().flatten() {
        let name = i["name"].as_str().unwrap_or("?");
        if let Some(e) = i["error"].as_str() {
            failed = true;
            eprintln!("tumr: {name}: {e}");
        } else {
            println!("Removed {name}.");
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

fn clean_text(v: &Value) -> String {
    let device = v["device"].as_str().unwrap_or("the device");
    let mut lines = vec![format!("This is removed from {device}, for good:")];
    for i in v["items"].as_array().into_iter().flatten() {
        let name = i["name"].as_str().unwrap_or("?");
        if let Some(app) = i["app"].as_str() {
            lines.push(format!("  - {name}: its own app {app} and that app's data"));
        }
        if i["forget"] == true {
            lines.push(format!("  - {name}: its files and data in TUMR Mate"));
        }
    }
    lines.push("The projects on this PC stay as they are.".into());
    lines.join("\n")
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

/// `tumr mate pair`: connects a phone over Wi-Fi.
#[derive(Debug, Clone, Default)]
pub struct Pair {
    pub list: bool,
    pub forget: Option<String>,
    pub first: Option<String>,
    pub together: Option<bool>,
    pub on: Option<bool>,
}

pub async fn pair(target: &CoreTarget, a: Pair) -> ExitCode {
    use std::io::IsTerminal;
    let state = match call(
        target,
        methods::MATE_WIFI,
        json!({ "on": a.on, "together": a.together }),
    )
    .await
    {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let phones = |v: &Value| v["phones"].as_array().cloned().unwrap_or_default();
    if let Some(wanted) = a.forget.as_ref().or(a.first.as_ref()) {
        let found = phones(&state).into_iter().find(|p| {
            [&p["name"], &p["id"], &p["device"]]
                .iter()
                .any(|v| v.as_str().is_some_and(|s| s.eq_ignore_ascii_case(wanted)))
        });
        let Some(p) = found else {
            return fail(&format!(
                "no paired phone is called {wanted}; `tumr mate pair --list` shows them"
            ));
        };
        if a.first.is_some() {
            let order = json!({ "order": [p["id"]] });
            return match call(target, methods::MATE_WIFI, order).await {
                Ok(v) => {
                    println!("{}", phones_text(&v));
                    ExitCode::SUCCESS
                }
                Err(e) => fail(&e),
            };
        }
        return match call(target, methods::MATE_WIFI, json!({ "forget": p["id"] })).await {
            Ok(_) => {
                println!(
                    "{} is no longer paired.",
                    p["name"].as_str().unwrap_or(wanted)
                );
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e),
        };
    }
    if a.list || a.on.is_some() || a.together.is_some() {
        println!("{}", phones_text(&state));
        return ExitCode::SUCCESS;
    }
    if !std::io::stdin().is_terminal() {
        eprintln!("tumr: a code connects whoever scans it, so only a person can show it: run `tumr mate pair` in a terminal, or press \"Phone\" in TUMR's window");
        return ExitCode::from(3);
    }
    println!("This shows a code that connects one phone in your network (Wi-Fi, the phone's hotspot, or USB tethering) to TUMR on this PC. Show it only to your own phone.");
    if state["blocked"] == true {
        println!("Windows Firewall may keep your phone out. To allow it in the local network: `tumr admin allow-phones` (Windows asks for permission).");
    }
    if !matches!(ask("Show the code? [y/N] ").as_str(), "y" | "yes") {
        println!("Nothing was shown.");
        return ExitCode::from(3);
    }
    let offer = match call(target, methods::MATE_PAIR, Value::Null).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    println!(
        "\nConnect to this PC\n\n{}\nBoth in one network. Scan with the phone's camera and open the code in TUMR Mate. It shows the number {}.\nWorks once, for 5 minutes. Waiting for the phone (Ctrl+C ends it) ...",
        offer["terminal"].as_str().unwrap_or_default(),
        offer["digits"].as_str().unwrap_or("?")
    );
    let before = state["paired"].as_u64().unwrap_or(0);
    let hide = || call(target, methods::MATE_WIFI, json!({ "hide_code": true }));
    let quit = tokio::signal::ctrl_c();
    tokio::pin!(quit);
    loop {
        tokio::select! {
            _ = &mut quit => {
                let _ = hide().await;
                println!("The code no longer works.");
                return ExitCode::from(3);
            }
            () = tokio::time::sleep(std::time::Duration::from_secs(1)) => {}
        }
        let Ok(v) = call(target, methods::MATE_WIFI, json!({})).await else {
            continue;
        };
        if v["paired"].as_u64().unwrap_or(0) > before {
            println!("Paired: {}.", v["last"].as_str().unwrap_or("the phone"));
            println!("{}", phones_text(&v));
            return ExitCode::SUCCESS;
        }
        if v["code_seconds"].is_null() {
            println!("Code expired. Run `tumr mate pair` again.");
            return ExitCode::FAILURE;
        }
    }
}

/// The device that a project goes to by itself: its id and name.
async fn first_here(target: &CoreTarget) -> Option<(String, String)> {
    let chosen = call(target, methods::SETTINGS_RUN_ON, Value::Null).await;
    if chosen.ok()?["mate"] != true {
        return None;
    }
    let v = call(target, methods::MATE_WIFI, json!({})).await.ok()?;
    let id = v["first"].as_str()?.to_string();
    let phones = v["phones"].as_array()?;
    let p = phones.iter().find(|p| p["device"] == id.as_str())?;
    Some((id, p["name"].as_str()?.to_string()))
}

fn phones_text(v: &Value) -> String {
    let phones = v["phones"].as_array().cloned().unwrap_or_default();
    if phones.is_empty() {
        return "No phone is paired. `tumr mate pair` shows a code for one.".into();
    }
    let mut lines = vec![if v["on"] == true && v["together"] == true {
        "Your devices, in your order. A project opens on all of them that are here:".to_string()
    } else if v["on"] == true {
        "Your devices, in your order. The first one that is here gets a project:".to_string()
    } else {
        "Phones paired over Wi-Fi (switched off; `tumr mate pair --on`):".to_string()
    }];
    for (i, p) in phones.iter().enumerate() {
        let s = |k: &str| p[k].as_str().unwrap_or("?");
        lines.push(format!(
            "  {}. {:<24} {}  {}",
            i + 1,
            s("name"),
            s("device"),
            if p["connected"] == true {
                "connected"
            } else {
                "not here now; open TUMR Mate on it"
            }
        ));
    }
    lines.push("Open a project on another one: tumr mate start --device <id>".into());
    if phones.len() > 1 {
        lines.push("Put one first: tumr mate pair --first <name>".into());
        lines.push(
            if v["together"] == true {
                "Only on the first one: tumr mate pair --together off"
            } else {
                "On all of them at the same time: tumr mate pair --together on"
            }
            .into(),
        );
    }
    lines.join("\n")
}

/// `tumr mate demo`.
pub async fn demo(target: &CoreTarget, path: &std::path::Path, device: Option<String>) -> ExitCode {
    let folder = crate::session_cmd::absolute(path);
    let params = json!({ "path": folder, "target": device });
    match crate::run_cmd::with_progress(target, methods::MATE_DEMO, params, false).await {
        Ok(v) => {
            println!(
                "The demo is open on {} ({} MB). It stays in TUMR Mate's list and runs without this PC.",
                v["device"].as_str().unwrap_or("the device"),
                v["bytes"].as_u64().unwrap_or(0).div_ceil(1_000_000)
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e),
    }
}

/// What the person types, in lower case.
fn ask(question: &str) -> String {
    use std::io::Write;
    print!("{question}");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    let _ = std::io::stdin().read_line(&mut answer);
    answer.trim().to_lowercase()
}

/// Why the project did not open, and what to do.
fn choice_text(c: &Value, folder: &str) -> String {
    let own_app = if c["own_app"] == false {
        String::new()
    } else {
        format!("As its own app: `tumr mate start --full \"{folder}\"`")
    };
    let mut lines = vec![format!(
        "{}.",
        c["message"].as_str().unwrap_or("It did not open")
    )];
    for r in c["reasons"].as_array().into_iter().flatten() {
        let s = |k: &str| r[k].as_str().unwrap_or_default();
        lines.push(format!("  - {}{}{}", s("text"), silent(r), place(r)));
    }
    lines.push(match c["reason"].as_str() {
        Some("no-mate") => format!("Install it with `tumr mate install`. {own_app}"),
        Some("custom-mate") => {
            format!("A TUMR Mate made for it: `tumr mate build \"{folder}\"`. {own_app}")
        }
        Some("flutter") => {
            format!("Run `tumr mate start \"{folder}\"` in a terminal to install it. {own_app}")
        }
        Some("packages" | "prebuild") => return lines.join("\n"),
        Some("limits") => format!("To open it anyway: `tumr mate start --preview`. {own_app}"),
        _ => own_app,
    });
    lines.join("\n").trim_end().to_string()
}

/// The file a reason comes from; one about the device has none.
fn place(reason: &Value) -> String {
    match reason["file"].as_str() {
        Some(f) if !f.is_empty() => format!("  [{f}]"),
        _ => String::new(),
    }
}

/// MATE-073: what a person has to know before, as nothing tells later.
fn silent(reason: &Value) -> &'static str {
    if reason["silent"] == true {
        " (TUMR may not notice this while the project runs)"
    } else {
        ""
    }
}

/// One line per event, until Ctrl+C or until the project is closed on the device.
async fn stay(target: &CoreTarget, name: &str, was_full: bool) -> ExitCode {
    let mut events = cursor(target, methods::PROJECT_STATUS).await;
    let mut problems = cursor(target, methods::DIAGNOSTICS_LIST).await;
    let mut own_app = false;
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
        // chosen on the device, at something that TUMR Mate cannot do
        if v["run"]["route"] == "full" && !std::mem::replace(&mut own_app, true) && !was_full {
            println!("{name} runs as its own app now.");
        }
        // a reload keeps the run, and the change to its own app is an operation without one
        let runs = matches!(v["run"]["route"].as_str(), Some("preview" | "full"));
        if !runs && v["operation"].is_null() {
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
    if !matches!(run["route"].as_str(), Some("preview" | "full")) {
        // TB-112: nothing is open yet while a start is in progress; an open app stays
        if run.is_null() {
            match call(target, methods::PROJECT_STOP, Value::Null).await {
                Ok(v) if v["cancelled_build"] == true => {
                    println!("Stopped the start that was in progress.");
                    return ExitCode::SUCCESS;
                }
                Ok(_) => {}
                Err(e) => return fail(&e),
            }
        }
        println!("No project is open.");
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
            "tumr mate start --full \"C:/my app\"",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        let web = json!({ "reason": "limits", "message": "m", "own_app": false });
        assert!(!choice_text(&web, "x").contains("own app"));
        let expo = json!({ "reason": "prebuild", "message": "needs an android folder", "own_app": true,
            "reasons": [{ "text": "may change app.json" }] });
        assert_eq!(
            choice_text(&expo, "x"),
            "needs an android folder.\n  - may change app.json"
        );
        let t = choice_text(&json!({ "reason": "no-mate", "message": "none" }), "x");
        assert!(
            t.contains("tumr mate install") && !t.contains("--preview"),
            "{t}"
        );
        let t = choice_text(
            &json!({ "reason": "packages", "message": "run `npm install`" }),
            "x",
        );
        assert!(t.contains("npm install") && !t.contains("--full"), "{t}");
    }

    #[test]
    fn the_list_and_the_clean_up_name_each_project_and_what_goes() {
        let t = list_text(&json!({ "device": "d-1", "projects": [
            { "name": "shop", "kind": "expo", "folder": "D:/shop", "route": "full", "in_mate": "com.tumr.mate", "app": "com.shop" },
            { "name": "calc", "kind": "android", "folder": "D:/calc", "route": "preview", "in_mate": "com.tumr.mate", "mate_gone": true },
        ] }));
        for part in [
            "in TUMR Mate, own app com.shop; opens next: own app",
            "not installed any more",
            "D:/calc",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        assert!(list_text(&json!({ "projects": [] })).contains("No projects"));
        let t = clean_text(
            &json!({ "device": "d-1", "items": [{ "name": "shop", "app": "com.shop", "forget": true }] }),
        );
        for part in [
            "for good",
            "com.shop and that app's data",
            "data in TUMR Mate",
            "on this PC stay",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
    }

    #[test]
    fn nobody_is_asked_without_a_terminal() {
        // MATE-126: no way installs or changes anything without a person
        for reason in [
            "limits",
            "not-in-mate",
            "custom-mate",
            "prebuild",
            "packages",
        ] {
            assert!(choose(reason, false, true, true).is_none(), "{reason}");
        }
        assert!(choose("packages", true, false, true).is_none());
        assert!(choose("not-in-mate", true, false, false).is_none(), "web");
        assert!(choose("no-mate", false, false, true).is_none());
        assert!(matches!(
            choose("no-mate", false, true, true),
            Some(Way::Install)
        ));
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
        v["mates"][0]["older"] = json!({ "expo": "57.0.34", "flutter": "3.50.0" });
        let t = status_text(&v);
        for part in [
            "also opens: expo 57.0.34\n",
            "emulator-5554 (API 36)",
            "1.0 (standard, p)",
            "1.0 (custom, p)",
            "expo: 58.1.0",
            "ab12",
        ] {
            assert!(t.contains(part), "{part} in {t}");
        }
        assert!(status_text(&on_device(&[])).contains("not installed"));
        let mut old = on_device(&[]);
        old["preview_supported"] = false.into();
        let t = status_text(&old);
        assert!(
            t.contains("needs Android 11") && !t.contains("not installed"),
            "{t}"
        );
    }
}
