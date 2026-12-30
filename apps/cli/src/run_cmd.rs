//! `tumr run`, `tumr reload`, `tumr adapter check` (Phase 3).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde_json::Value;
use tumr_api::methods;

use crate::core_process::CoreTarget;
use crate::fail;

fn abs(p: &Path) -> String {
    crate::session_cmd::absolute(p)
}

/// One event as a terminal line (progress and problems; plain log lines are left out).
pub(crate) fn event_line(e: &Value) -> Option<String> {
    match e["event"].as_str()? {
        "phase" => Some(format!(
            "  [{}] {}",
            e["phase"].as_str().unwrap_or("?"),
            e["message"].as_str().unwrap_or("")
        )),
        "problem" => {
            let loc = match (e["file"].as_str(), e["line"].as_u64()) {
                (Some(f), Some(l)) => format!("{f}:{l}: "),
                (Some(f), None) => format!("{f}: "),
                _ => String::new(),
            };
            Some(format!(
                "  {} {loc}{}",
                if e["severity"] == "warning" {
                    "warning"
                } else {
                    "ERROR"
                },
                e["message"].as_str().unwrap_or("")
            ))
        }
        "app_started" => Some(format!(
            "  app started: {}",
            e["package"].as_str().unwrap_or("?")
        )),
        "reloaded" => Some(format!(
            "  reloaded ({}) in {} ms",
            e["kind"].as_str().unwrap_or("?"),
            e["ms"]
        )),
        "app_stopped" => Some(format!(
            "  app stopped: {}",
            e["reason"].as_str().unwrap_or("")
        )),
        _ => None,
    }
}

/// Prints adapter events from a second connection while `call` runs.
pub(crate) async fn with_progress(
    target: &CoreTarget,
    method: &str,
    params: Value,
    quiet: bool,
) -> Result<Value, String> {
    let done = Arc::new(AtomicBool::new(false));
    let watcher = if quiet {
        None
    } else {
        let (mut w, _) = target.connect_or_start().await?;
        // the cursor before this call starts: events up to here belong to earlier runs
        let mut since = w
            .call::<Value>(
                methods::PROJECT_STATUS,
                serde_json::json!({ "since": 0, "limit": 0 }),
            )
            .await
            .ok()
            .and_then(|v| v["cursor"].as_u64())
            .unwrap_or(0);
        let d = done.clone();
        Some(tokio::spawn(async move {
            // phase lines repeat for every Gradle task: show at most one per second
            let mut last_phase: Option<std::time::Instant> = None;
            loop {
                let stop = d.load(Ordering::SeqCst);
                if let Ok(v) = w
                    .call::<Value>(
                        methods::PROJECT_STATUS,
                        serde_json::json!({ "since": since, "limit": 200 }),
                    )
                    .await
                {
                    let cursor = v["cursor"].as_u64().unwrap_or(since);
                    // EXPO-007: a new run starts a new event log (its cursor begins again at 0):
                    // read it from the start instead of skipping its first events
                    if cursor < since {
                        since = 0;
                        continue;
                    }
                    for e in v["events"].as_array().into_iter().flatten() {
                        let is_phase = e["event"] == "phase";
                        // only Gradle's task-by-task progress (`:app:compileDebugKotlin`) is
                        // thinned out; notes such as the first-build one always print (EXPO-007)
                        let progress =
                            is_phase && e["message"].as_str().is_some_and(|m| m.starts_with(':'));
                        if progress
                            && last_phase.is_some_and(|t| t.elapsed() < Duration::from_secs(1))
                        {
                            continue;
                        }
                        if let Some(l) = event_line(e) {
                            if progress {
                                last_phase = Some(std::time::Instant::now());
                            }
                            println!("{l}");
                        }
                    }
                    since = cursor;
                }
                if stop {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(700)).await;
            }
        }))
    };
    let mut c = target.connect_or_start().await.map(|(c, _)| c)?;
    let r = c
        .call::<Value>(method, params)
        .await
        .map_err(|e| e.to_string());
    done.store(true, Ordering::SeqCst);
    if let Some(w) = watcher {
        let _ = w.await;
    }
    r
}

fn print_problems(v: &Value) {
    let ps = v["problems"].as_array().map_or(&[][..], Vec::as_slice);
    if ps.is_empty() {
        return;
    }
    println!("Problems:");
    for p in ps {
        let mut e = p.clone();
        e["event"] = "problem".into();
        if let Some(l) = event_line(&e) {
            println!("{l}");
        }
    }
}

/// TB-18: `tumr build`.
pub async fn build(target: &CoreTarget, params: Value, json: bool) -> ExitCode {
    if !json {
        println!(
            "Building {} ...",
            params["path"].as_str().unwrap_or_default()
        );
    }
    let v = match with_progress(target, methods::PROJECT_BUILD, params, json).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let built = v["status"] == "built";
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else if let Some(files) = v["files"].as_array().filter(|_| built) {
        println!(
            "Built the release in {} s; nothing was installed.",
            v["seconds"]
        );
        for f in files {
            let signed = match f["signed"].as_str() {
                Some("own") => "signed with the project's own key",
                Some("debug") => {
                    "signed with a debug key: for testing, stores ask for your own key"
                }
                _ => "unsigned: sign it with your own key before you publish or install it",
            };
            println!("{}\n  {signed}", f["file"].as_str().unwrap_or_default());
        }
    } else if built {
        let how = if v["reused"] == true {
            "nothing changed since the last build".into()
        } else {
            format!("{} s", v["seconds"])
        };
        println!(
            "Built {} ({how}); nothing was installed.\n{}",
            v["package"].as_str().unwrap_or("the app"),
            v["apk"].as_str().unwrap_or_default()
        );
    } else {
        println!("{}", v["error"].as_str().unwrap_or("the build failed"));
        print_problems(&v);
    }
    if built {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// TB-77: `tumr test`.
pub async fn test(target: &CoreTarget, params: Value, json: bool) -> ExitCode {
    if !json {
        println!(
            "Testing {} ...",
            params["path"].as_str().unwrap_or_default()
        );
    }
    let v = match with_progress(target, methods::PROJECT_TEST, params, json).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    let status = v["status"].as_str().unwrap_or_default();
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        for p in v["failures"].as_array().into_iter().flatten() {
            let mut e = p.clone();
            e["event"] = "problem".into();
            if let Some(l) = event_line(&e) {
                println!("{l}");
            }
        }
        let skipped = match v["skipped"].as_u64() {
            Some(n) if n > 0 => format!(", {n} skipped"),
            _ => String::new(),
        };
        let seconds = &v["seconds"];
        match (status, v["passed"].as_u64()) {
            // the errors with file and line stand above
            ("build_failed", _) if v["failures"].as_array().is_some_and(|f| !f.is_empty()) => {
                println!("The tests did not build ({seconds} s)");
            }
            ("build_failed", _) => {
                println!("{}", v["error"].as_str().unwrap_or("the tests did not run"));
            }
            ("no_tests", _) => println!("This project has no unit tests yet."),
            ("failed", passed) => println!(
                "{} failed, {} passed{skipped} ({seconds} s)",
                v["failed"],
                passed.unwrap_or(0)
            ),
            (_, Some(n)) => println!("All {n} tests passed{skipped} ({seconds} s)"),
            (_, None) => println!("The project's test script passed ({seconds} s)"),
        }
    }
    if matches!(status, "passed" | "no_tests") {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// TB-25: `tumr key show` and `tumr key use`.
pub async fn key(
    target: &CoreTarget,
    path: &Path,
    use_key: Option<String>,
    json: bool,
) -> ExitCode {
    let params = serde_json::json!({ "path": abs(path), "use_key": use_key });
    let called = match target.connect_or_start().await {
        Ok((mut c, _)) => c
            .call::<Value>(methods::PROJECT_DEBUG_KEY, params)
            .await
            .map_err(|e| e.to_string()),
        Err(e) => Err(e),
    };
    let v = match called {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    for k in v["keys"].as_array().into_iter().flatten() {
        let name = match k["id"].as_str() {
            Some("tumr") => "TUMR's debug key",
            Some("studio") => "Android Studio's debug key",
            _ => "The chosen debug key",
        };
        println!("{name}: {}", k["file"].as_str().unwrap_or_default());
        match (k["sha1"].as_str(), k["sha256"].as_str()) {
            (Some(a), Some(b)) => println!("  SHA-1   {a}\n  SHA-256 {b}"),
            _ => println!("  made at the first build"),
        }
    }
    let uses = match v["uses"].as_str() {
        Some("studio") => "Android Studio's debug key",
        Some("chosen") => "the chosen debug key",
        _ => "the project's own debug key when it sets one, else TUMR's",
    };
    println!(
        "{} is signed with {uses}.",
        v["project"].as_str().unwrap_or("The project")
    );
    if let Some(s) = v["last_build"]["sha1"].as_str() {
        println!("Its last build has SHA-1 {s}.");
    }
    ExitCode::SUCCESS
}

#[allow(clippy::too_many_arguments, clippy::fn_params_excessive_bools)] // one per `tumr run` flag
pub async fn run(
    target: &CoreTarget,
    path: Option<PathBuf>,
    profile: Option<String>,
    device: Option<String>,
    cold: bool,
    gpu: Option<String>,
    module: Option<String>,
    watch: bool,
    timings: bool,
    json: bool,
) -> ExitCode {
    let dir = path.unwrap_or_else(|| PathBuf::from("."));
    let params = serde_json::json!({
        "path": abs(&dir), "profile": profile, "device": device, "cold": cold, "watch": watch,
        "gpu": gpu, "module": module,
    });
    if !json {
        println!("Running {} ...", abs(&dir));
    }
    let v = match with_progress(target, methods::PROJECT_RUN, params, json).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return if matches!(v["status"].as_str(), Some("running" | "installed")) {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        };
    }
    if v["status"] == "installed" {
        println!("{}.", v["note"].as_str().unwrap_or("Installed"));
        return ExitCode::SUCCESS;
    }
    if v["status"] == "running" {
        // AUD-P2-27: the whole wait, and what it was spent on
        let split = match (v["device_seconds"].as_f64(), v["app_seconds"].as_f64()) {
            (Some(d), Some(a)) => format!(": device {d} s, build and launch {a} s"),
            _ => String::new(),
        };
        println!(
            "{} is running on {} ({} adapter, {} s{split})",
            v["package"].as_str().unwrap_or("?"),
            v["serial"].as_str().unwrap_or("?"),
            v["adapter"].as_str().unwrap_or("?"),
            v["seconds"]
        );
        if timings {
            print_stages(&v["operation"]);
        }
        if let Some(line) = gpu_line(&v["gpu"]) {
            println!("{line}");
        }
        let c = &v["capabilities"];
        let mut kinds = vec!["full"];
        if c["hot_reload"] == true {
            kinds.insert(0, "hot");
        }
        if c["hot_restart"] == true {
            kinds.insert(kinds.len() - 1, "restart");
        }
        if v["watching"] == true {
            // PH-03: this command ends here, the watching does not
            println!(
                "The Runtime Core keeps watching for saved files and reloads the app by itself, after this command ends. `tumr reload [{}]` reloads by hand; `tumr run --stop` stops the app and the watching.",
                kinds.join("|")
            );
        } else {
            println!("Reload with `tumr reload [{}]`.", kinds.join("|"));
        }
        ExitCode::SUCCESS
    } else {
        print_failure(&v);
        if timings {
            print_stages(&v["operation"]);
        }
        ExitCode::FAILURE
    }
}

/// OPT-112: `tumr run --timings`: each stage of the run with its share.
fn stage_lines(op: &Value) -> Vec<String> {
    let mut sums: Vec<(String, u64)> = Vec::new();
    for s in op["steps"].as_array().into_iter().flatten() {
        let (Some(name), Some(from)) = (s["state"].as_str(), s["started_ms"].as_u64()) else {
            continue;
        };
        let name = match name {
            "validating" => "checks",
            "waiting_for_device" => "device",
            "building" => "build",
            "installing" => "install",
            "launching" => "start and first screen",
            other => other,
        };
        let ms = s["ended_ms"].as_u64().unwrap_or(from).saturating_sub(from);
        match sums.iter_mut().find(|(n, _)| n == name) {
            Some((_, sum)) => *sum += ms,
            None => sums.push((name.to_string(), ms)),
        }
    }
    let line = |(n, ms): &(String, u64)| format!("  {n:<24}{:>4}.{} s", ms / 1000, ms % 1000 / 100);
    sums.iter().map(line).collect()
}

fn print_stages(op: &Value) {
    for l in stage_lines(op) {
        println!("{l}");
    }
}

/// How a run that did not come up ended.
pub(crate) fn print_failure(v: &Value) {
    println!(
        "{}: {}",
        v["status"].as_str().unwrap_or("failed"),
        v["error"].as_str().unwrap_or("")
    );
    print_problems(v);
}

pub async fn stop(target: &CoreTarget) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    match c.call::<Value>(methods::PROJECT_STOP, Value::Null).await {
        Ok(v) if v["stopped"].is_null() => {
            if v["cancelled_build"] == true {
                println!("Stopped the start that was in progress.");
            } else if v["left_over"].as_u64().unwrap_or(0) > 0 {
                println!("Stopped a dev server that an earlier run had left behind.");
            } else {
                println!("Nothing was running.");
            }
            ExitCode::SUCCESS
        }
        Ok(v) => {
            println!(
                "Stopped {}.",
                v["stopped"]["package"].as_str().unwrap_or("?")
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

pub async fn reload(target: &CoreTarget, kind: Option<String>, json: bool) -> ExitCode {
    let params = serde_json::json!({ "kind": kind });
    let v = match with_progress(target, methods::PROJECT_RELOAD, params, json).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else if v["status"] == "reloaded" {
        println!(
            "Reloaded ({}) in {} ms.",
            v["kind"].as_str().unwrap_or("?"),
            v["ms"]
        );
    } else {
        println!(
            "{}: {}",
            v["status"].as_str().unwrap_or("failed"),
            v["error"].as_str().unwrap_or("")
        );
        print_problems(&v);
    }
    if v["status"] == "reloaded" {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

pub async fn check(
    target: &CoreTarget,
    path: Option<PathBuf>,
    profile: Option<String>,
    json: bool,
) -> ExitCode {
    let dir = path.unwrap_or_else(|| PathBuf::from("."));
    let params = serde_json::json!({ "path": abs(&dir), "profile": profile });
    if !json {
        println!(
            "Adapter contract check on {} (start, reloads, stop) ...",
            abs(&dir)
        );
    }
    let v = match with_progress(target, methods::ADAPTER_CHECK, params, true).await {
        Ok(v) => v,
        Err(e) => return fail(&e),
    };
    if json {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else {
        println!("Adapter {}", v["report"]["adapter"].as_str().unwrap_or("?"));
        for s in v["report"]["steps"].as_array().into_iter().flatten() {
            println!(
                "  [{}] {:<14} {:>7} ms  {}",
                if s["ok"] == true { "PASS" } else { "FAIL" },
                s["name"].as_str().unwrap_or("?"),
                s["ms"],
                s["detail"].as_str().unwrap_or("")
            );
        }
        println!(
            "{}",
            if v["passed"] == true {
                "CONTRACT: PASSED"
            } else {
                "CONTRACT: FAILED"
            }
        );
    }
    if v["passed"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// HW-02: says which GPU mode the emulator uses when it is not the plain default.
fn gpu_line(g: &serde_json::Value) -> Option<String> {
    let mode = g["mode"].as_str()?;
    let why = match g["source"].as_str() {
        Some("requested") => "as asked; later runs keep it",
        Some("settings") => "from [device] gpu in config.toml",
        // the plain default, also when remembered: nothing to say
        _ if mode == "host" => return None,
        Some("remembered") => "kept from an earlier run",
        Some("fallback") => "chosen because the graphics card did not draw the emulator's screen",
        _ => "already running",
    };
    let change = if mode == "host" {
        String::new()
    } else {
        " (software rendering, slower; `tumr run --gpu host` to use the graphics card again)".into()
    };
    Some(format!("Emulator GPU mode: {mode}, {why}{change}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_line_names_software_modes_and_stays_quiet_for_the_default() {
        let j = |m: &str, src: &str| serde_json::json!({ "mode": m, "source": src });
        assert_eq!(gpu_line(&j("host", "default")), None);
        assert_eq!(
            gpu_line(&serde_json::json!({ "mode": "host", "source": null })),
            None
        );
        assert_eq!(gpu_line(&j("host", "remembered")), None);
        let l = gpu_line(&j("swiftshader", "remembered")).unwrap();
        assert!(
            l.contains("kept from an earlier run") && l.contains("--gpu host"),
            "{l}"
        );
        let l = gpu_line(&j("host", "requested")).unwrap();
        assert!(!l.contains("software"), "{l}");
        assert_eq!(gpu_line(&serde_json::json!({ "mode": null })), None);
        let l = gpu_line(&j("swiftshader", "fallback")).unwrap();
        assert!(l.contains("did not draw"), "{l}");
    }

    #[test]
    fn event_lines() {
        let p = serde_json::json!({"event":"problem","severity":"error","message":"Unresolved reference 'x'","file":"app/src/A.kt","line":3,"source":"kotlinc"});
        assert_eq!(
            event_line(&p).unwrap(),
            "  ERROR app/src/A.kt:3: Unresolved reference 'x'"
        );
        let ph = serde_json::json!({"event":"phase","phase":"building","message":":app:compileDebugKotlin"});
        assert_eq!(
            event_line(&ph).unwrap(),
            "  [building] :app:compileDebugKotlin"
        );
        assert!(event_line(&serde_json::json!({"event":"log","line":"x"})).is_none());
    }
}
