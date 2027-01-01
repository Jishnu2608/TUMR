//! `tumr device list` (DEV-001/007).

use std::process::ExitCode;

use serde_json::Value;
use tumr_api::methods;

use crate::core_process::CoreTarget;
use crate::fail;

pub async fn list(target: &CoreTarget, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let v: Value = match c.call(methods::DEVICE_LIST, Value::Null).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    let server = &v["server"];
    println!(
        "adb server  port {} (private) · protocol {} · {}",
        server["port"],
        server["protocol"]
            .as_u64()
            .map_or_else(|| "?".into(), |p| p.to_string()),
        if server["connected"] == true {
            "tracking"
        } else {
            "not connected"
        }
    );
    if let Some(e) = server["last_error"].as_str() {
        println!("            {e}");
    }
    // USB-101: the typed registry (opaque ID, kind, status, masked serial); older Cores send only
    // `devices`
    let registry = v["registry"].as_array().cloned().unwrap_or_default();
    let devices = v["devices"].as_array().cloned().unwrap_or_default();
    if registry.is_empty() && devices.is_empty() {
        println!("\nNo devices. Emulators TUMR starts and phones on USB (with USB debugging on) appear here.");
    } else if registry.is_empty() {
        println!();
        for d in &devices {
            let model = d["model"].as_str().unwrap_or("");
            println!(
                "  {:<22} {:<13} {model}",
                d["serial"].as_str().unwrap_or("?"),
                d["state"].as_str().unwrap_or("?")
            );
        }
    } else {
        println!();
        let active = v["active"].as_str().unwrap_or("");
        for d in &registry {
            let status = d["status"].as_str().unwrap_or("?");
            let detail = d["detail"]
                .as_str()
                .map(|x| format!(" ({x})"))
                .unwrap_or_default();
            let mark = if d["id"].as_str() == Some(active) {
                "*"
            } else {
                " "
            };
            println!(
                "{mark} {:<16} {:<9} {:<16} {:<14} {}",
                d["id"].as_str().unwrap_or("?"),
                d["kind"].as_str().unwrap_or("?"),
                d["serial"].as_str().unwrap_or("?"),
                format!("{status}{detail}"),
                d["model"].as_str().unwrap_or("")
            );
            if status == "unauthorized" {
                println!(
                    "{:>19}Accept \"Allow USB debugging?\" on the phone; `tumr device authorize {}` shows the steps and waits.",
                    "",
                    d["id"].as_str().unwrap_or("<id>")
                );
            }
        }
    }
    for n in v["notes"].as_array().into_iter().flatten() {
        if let Some(n) = n.as_str() {
            println!("\n{n}");
        }
    }
    let others = v["coexistence"]["servers"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    // newer Cores already say this in `notes`
    let noted = v["notes"].as_array().is_some_and(|n| !n.is_empty());
    for s in others.iter().filter(|_| !noted) {
        println!(
            "\nOther adb server on port {} (protocol {}, {} devices): left alone — probably Android Studio or your own `adb`.",
            s["port"], s["protocol"], s["devices"]
        );
    }
    ExitCode::SUCCESS
}

/// `tumr device authorize <id>` (USB-103): shows the steps first, then waits.
pub async fn authorize(target: &CoreTarget, id: &str, timeout: u64, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let call = |t: u64| serde_json::json!({ "id": id, "timeout_s": t });
    // first only the state and the steps, so the user sees them while TUMR waits
    let first: Value = match c.call(methods::DEVICE_AUTHORIZE, call(0)).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    let v = if first["authorised"] == true || timeout == 0 {
        first
    } else {
        if !json_out {
            println!(
                "{} {} is {}.",
                first["id"].as_str().unwrap_or("?"),
                first["serial"].as_str().unwrap_or("?"),
                first["status"].as_str().unwrap_or("?")
            );
            for (n, s) in first["steps"].as_array().into_iter().flatten().enumerate() {
                println!("  {}. {}", n + 1, s.as_str().unwrap_or(""));
            }
            println!("Waiting up to {timeout} s...");
        }
        match c.call(methods::DEVICE_AUTHORIZE, call(timeout)).await {
            Ok(v) => v,
            Err(e) => return fail(&e.to_string()),
        }
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
    } else if v["authorised"] == true {
        println!(
            "{} authorised ({} s).",
            v["id"].as_str().unwrap_or("?"),
            v["waited_s"]
        );
    } else {
        println!(
            "Not authorised yet (status {}). Run the command again after accepting on the phone.",
            v["status"].as_str().unwrap_or("?")
        );
    }
    if v["authorised"] == true {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// `tumr device select <id>` / `--clear` (USB-105).
pub async fn select(target: &CoreTarget, id: Option<String>) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let cleared = id.is_none();
    match c
        .call::<Value>(methods::DEVICE_SELECT, serde_json::json!({ "id": id }))
        .await
    {
        Ok(v) => {
            match v["active"].as_str() {
                Some(a) => println!("Active device: {a}"),
                None if cleared => println!("No active device."),
                None => println!("No active device."),
            }
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

/// `tumr device logs` options (USB-401).
#[allow(clippy::struct_excessive_bools)]
pub struct LogsArgs {
    pub id: Option<String>,
    pub follow: bool,
    pub package: Option<String>,
    pub pid: Option<u32>,
    pub level: Option<String>,
    pub tag: Option<String>,
    pub grep: Option<String>,
    pub minutes: Option<u64>,
    pub clear: bool,
    pub export: bool,
    pub delete: bool,
    pub all: bool,
    pub yes: bool,
    pub json: bool,
}

/// `tumr device logs` (USB-401).
pub async fn logs(target: &CoreTarget, a: LogsArgs) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let mut params = serde_json::json!({ "id": a.id });
    if a.delete {
        let what = if a.all {
            "all devices".to_string()
        } else {
            a.id.clone()
                .unwrap_or_else(|| "the session's device".into())
        };
        if !a.yes
            && !crate::session_cmd::confirm_package("delete the retained device logs of", &what)
        {
            return ExitCode::from(3);
        }
        params["confirm"] = true.into();
        params["all"] = a.all.into();
        return match c.call::<Value>(methods::DEVICE_LOGS_DELETE, params).await {
            Ok(v) => {
                println!("Deleted {} retained log file(s).", v["deleted"]);
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e.to_string()),
        };
    }
    if a.clear {
        return match c.call::<Value>(methods::DEVICE_LOGS_CLEAR, params).await {
            Ok(_) => {
                println!("TUMR's view of the log is empty now (the phone's log and the retained files are unchanged).");
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e.to_string()),
        };
    }
    if a.export {
        return match c.call::<Value>(methods::DEVICE_LOGS_EXPORT, params).await {
            Ok(v) => {
                println!(
                    "{}

Sanitised export ({} run(s)): {}",
                    v["warning"].as_str().unwrap_or(""),
                    v["runs"],
                    v["path"].as_str().unwrap_or("?")
                );
                ExitCode::SUCCESS
            }
            Err(e) => fail(&e.to_string()),
        };
    }
    params["package"] = a.package.clone().into();
    params["pid"] = a.pid.into();
    params["level"] = a.level.clone().into();
    params["tag"] = a.tag.clone().into();
    params["grep"] = a.grep.clone().into();
    if let Some(m) = a.minutes {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(0));
        params["from_ms"] = now.saturating_sub(m * 60_000).into();
    }
    let mut since = 0u64;
    loop {
        params["since"] = since.into();
        let v: Value = match c.call(methods::DEVICE_LOGS, params.clone()).await {
            Ok(v) => v,
            Err(e) => return fail(&e.to_string()),
        };
        if v["streaming"] == false && since == 0 && !a.json {
            println!("TUMR is not reading this device's log now (it does while a session uses the device).");
        }
        if let (Some(n), 0, false) = (v["note"].as_str(), since, a.json) {
            println!("Note: {n}");
        }
        for l in v["lines"].as_array().into_iter().flatten() {
            if a.json {
                println!("{l}");
            } else {
                println!(
                    "{} {:>6} {} {}: {}",
                    l["at_ms"],
                    l["pid"],
                    l["level"].as_str().unwrap_or("?"),
                    l["tag"].as_str().unwrap_or(""),
                    l["text"].as_str().unwrap_or("")
                );
            }
        }
        since = v["cursor"].as_u64().unwrap_or(since);
        if !a.follow {
            return ExitCode::SUCCESS;
        }
        tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    }
}

/// `tumr device watch` (USB-108): prints each device change from `device.wait`.
pub async fn watch(target: &CoreTarget, seconds: Option<u64>) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let end = seconds.map(|s| std::time::Instant::now() + std::time::Duration::from_secs(s));
    let mut since = 0u64;
    let mut last = String::new();
    loop {
        let left = end.map_or(25_000, |e| {
            u64::try_from(
                e.saturating_duration_since(std::time::Instant::now())
                    .as_millis(),
            )
            .unwrap_or(0)
            .min(25_000)
        });
        if end.is_some() && left == 0 {
            return ExitCode::SUCCESS;
        }
        let v: Value = match c
            .call(
                methods::DEVICE_WAIT,
                serde_json::json!({ "since": since, "timeout_ms": left }),
            )
            .await
        {
            Ok(v) => v,
            Err(e) => return fail(&e.to_string()),
        };
        since = v["version"].as_u64().unwrap_or(since);
        let rows: Vec<String> = v["registry"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|d| {
                format!(
                    "{} {} {}",
                    d["id"].as_str().unwrap_or("?"),
                    d["kind"].as_str().unwrap_or("?"),
                    d["status"].as_str().unwrap_or("?")
                )
            })
            .collect();
        let now = rows.join(" | ");
        if now != last {
            let t = chrono_like_now();
            println!(
                "{t}  {}",
                if now.is_empty() {
                    "no devices".into()
                } else {
                    now.clone()
                }
            );
            last = now;
        }
    }
}

/// Local time `HH:MM:SS` without a date library.
fn chrono_like_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    format!(
        "{:02}:{:02}:{:02} UTC",
        (secs / 3600) % 24,
        (secs / 60) % 60,
        secs % 60
    )
}

/// `tumr device doctor` (USB-104).
pub async fn doctor(target: &CoreTarget, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let v: Value = match c.call(methods::DEVICE_DOCTOR, Value::Null).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    for p in v["usb_phones"].as_array().into_iter().flatten() {
        let adb = match (p["adb_interface"].as_bool(), p["driver_problem"].as_u64()) {
            (Some(true), Some(code)) => format!("ADB interface, driver problem {code}"),
            (Some(true), None) => "ADB interface OK".into(),
            _ => "no ADB interface".into(),
        };
        println!(
            "USB  {} ({})  ·  {adb}",
            p["name"].as_str().unwrap_or("?"),
            p["usb_id"].as_str().unwrap_or("?")
        );
    }
    let findings = v["findings"].as_array().cloned().unwrap_or_default();
    if findings.is_empty() {
        println!("\nNo USB problems found.");
    }
    for f in &findings {
        let phone = f["phone"].as_str().unwrap_or("");
        println!(
            "\n{}{}",
            f["summary"].as_str().unwrap_or("?"),
            if phone.is_empty() {
                String::new()
            } else {
                format!("  [{phone}]")
            }
        );
        for (n, s) in f["steps"].as_array().into_iter().flatten().enumerate() {
            println!("  {}. {}", n + 1, s.as_str().unwrap_or(""));
        }
    }
    ExitCode::SUCCESS
}

/// `tumr device capabilities <id>` (USB-501).
pub async fn capabilities(target: &CoreTarget, id: &str, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let v: Value = match c
        .call(
            methods::DEVICE_CAPABILITIES,
            serde_json::json!({ "id": id }),
        )
        .await
    {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    println!("Hardware reported by {id} (read only; not yet used by your app):");
    for cap in v["capabilities"].as_array().into_iter().flatten() {
        let status = cap["status"].as_str().unwrap_or("?").replace('_', " ");
        println!(
            "  {:<24} {:<22} {}",
            cap["name"].as_str().unwrap_or("?"),
            status,
            cap["evidence"].as_str().unwrap_or("")
        );
        if let Some(n) = cap["note"].as_str() {
            println!("  {:<24} {:<22} {n}", "", "");
        }
    }
    ExitCode::SUCCESS
}

/// `tumr device info <id>` (USB-102).
pub async fn info(target: &CoreTarget, id: &str, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let v: Value = match c
        .call(methods::DEVICE_INFO, serde_json::json!({ "id": id }))
        .await
    {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    let info = &v["info"];
    let text = |k: &str| info[k].as_str().unwrap_or("?").to_string();
    let name = info["market_name"]
        .as_str()
        .map_or_else(|| text("model"), |m| format!("{m} ({})", text("model")));
    println!(
        "{}  {} {name}  ·  {}  {}",
        v["id"].as_str().unwrap_or("?"),
        text("manufacturer"),
        v["kind"].as_str().unwrap_or("?"),
        v["serial"].as_str().unwrap_or("?")
    );
    println!(
        "  Android   {} (API {})  ·  {}",
        text("android"),
        info["api"],
        text("abi")
    );
    let screen = &info["screen"];
    if screen.is_object() {
        let panel = if screen["width"] == screen["physical_width"]
            && screen["density"] == screen["physical_density"]
        {
            String::new()
        } else {
            format!(
                "  (panel {}×{} @ {} dpi)",
                screen["physical_width"], screen["physical_height"], screen["physical_density"]
            )
        };
        println!(
            "  Screen    {}×{} @ {} dpi{panel}",
            screen["width"], screen["height"], screen["density"]
        );
    }
    let battery = &info["battery"];
    if battery.is_object() {
        let power = battery["powered_by"]
            .as_str()
            .map(|p| format!(", powered by {p}"))
            .unwrap_or_default();
        println!(
            "  Battery   {} % ({}{power})",
            battery["level"],
            battery["status"].as_str().unwrap_or("?")
        );
    }
    let storage = &info["storage"];
    if let (Some(t), Some(f)) = (
        storage["total_bytes"].as_u64(),
        storage["free_bytes"].as_u64(),
    ) {
        #[allow(clippy::cast_precision_loss)]
        let gb = |b: u64| b as f64 / 1e9;
        println!("  Storage   {:.0} GB free of {:.0} GB", gb(f), gb(t));
    }
    ExitCode::SUCCESS
}

pub async fn profiles(target: &CoreTarget, json_out: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let v: Value = match c.call(methods::DEVICE_PROFILES, Value::Null).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    let api = v["api"].as_str().unwrap_or("none installed");
    println!("System image API {api}\n");
    // DEVP-01/02: one aligned column, also with the longer ids of the user's own sizes
    let width = v["profiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| i["profile"]["id"].as_str().map(str::len))
        .max()
        .unwrap_or(8)
        .max(8);
    for item in v["profiles"].as_array().into_iter().flatten() {
        let p = &item["profile"];
        let fold = match p["fold"]["kind"].as_str() {
            Some(k) => format!("  {k} foldable"),
            None => String::new(),
        };
        let created = if item["avd"]["exists"] == true {
            "created"
        } else {
            "not created yet"
        };
        // DEVP-01: the size from the catalogue, in one aligned column next to the name
        println!(
            "  {:<width$} {:<26} {:<15} @{}dpi{}{}  [{created}]",
            p["id"].as_str().unwrap_or("?"),
            item["size"].as_str().unwrap_or("?"),
            p["class"].as_str().unwrap_or("?"),
            p["density"],
            if p["default"] == true {
                "  (default)"
            } else {
                ""
            },
            fold
        );
    }
    ExitCode::SUCCESS
}

pub async fn create(target: &CoreTarget, profile: &str, api: Option<String>) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let params = serde_json::json!({ "profile": profile, "api": api });
    match c.call::<Value>(methods::DEVICE_CREATE, params).await {
        Ok(v) => {
            println!(
                "{} ready (API {})\n  {}",
                v["name"].as_str().unwrap_or("?"),
                v["api"].as_str().unwrap_or("?"),
                v["dir"].as_str().unwrap_or("")
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}

pub async fn boot(
    target: &CoreTarget,
    profile: &str,
    api: Option<String>,
    cold: bool,
    window: bool,
    gpu: Option<String>,
    json_out: bool,
) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    if !json_out {
        println!("Booting {profile} (this takes up to a few minutes on a cold boot)...");
    }
    let params = serde_json::json!({ "profile": profile, "api": api, "cold": cold, "window": window, "gpu": gpu });
    let v: Value = match c.call(methods::DEVICE_BOOT, params).await {
        Ok(v) => v,
        Err(e) => return fail(&e.to_string()),
    };
    if json_out {
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return ExitCode::SUCCESS;
    }
    println!(
        "{} running as {} ({} boot, {} s; boot completed after {} s)",
        v["avd"].as_str().unwrap_or("?"),
        v["serial"].as_str().unwrap_or("?"),
        v["mode"].as_str().unwrap_or("?"),
        v["seconds"],
        v["boot_completed_seconds"]
    );
    if let Some(r) = v["cold_reason"].as_str() {
        println!("  cold boot because: {r}");
    }
    let gone: Vec<&str> = v["apps_gone"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    if !gone.is_empty() {
        println!(
            "  not on it any more, with their data: {} (the last state was not saved)",
            gone.join(", ")
        );
    }
    println!(
        "  screen check: {} ({}x{}, {:.0} % lit)",
        if v["health"]["ok"] == true {
            "renders"
        } else {
            "BLACK"
        },
        v["health"]["width"],
        v["health"]["height"],
        v["health"]["lit"].as_f64().unwrap_or(0.0) * 100.0
    );
    if v["snapshot_saved"] == true {
        println!(
            "  warm snapshot saved (GPU mode {})",
            v["gpu"].as_str().unwrap_or("?")
        );
    }
    ExitCode::SUCCESS
}

pub async fn stop(target: &CoreTarget, profile: &str, api: Option<String>, now: bool) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let params = serde_json::json!({ "profile": profile, "api": api, "now": now });
    match c.call::<Value>(methods::DEVICE_STOP, params).await {
        Ok(v) if v["stopped"] == true => {
            println!("{} stopped", v["avd"].as_str().unwrap_or("?"));
            if v["saving"] == true && !now {
                println!("TUMR keeps it ready for a while: start it again, and it is back within seconds. To free its memory now: tumr device stop {profile} --now");
            }
            ExitCode::SUCCESS
        }
        Ok(v) => {
            println!(
                "{} was not running (started by the product)",
                v["avd"].as_str().unwrap_or("?")
            );
            ExitCode::SUCCESS
        }
        Err(e) => fail(&e.to_string()),
    }
}
