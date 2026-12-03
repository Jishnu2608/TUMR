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
        for d in &registry {
            let status = d["status"].as_str().unwrap_or("?");
            let detail = d["detail"]
                .as_str()
                .map(|x| format!(" ({x})"))
                .unwrap_or_default();
            println!(
                "  {:<16} {:<9} {:<16} {:<14} {}",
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
        println!(
            "  {:<9} {:<15} {:>4}\"  {}×{} @{}dpi{}{}  [{created}]",
            p["id"].as_str().unwrap_or("?"),
            p["class"].as_str().unwrap_or("?"),
            p["diagonal_in"],
            p["width"],
            p["height"],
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

pub async fn stop(target: &CoreTarget, profile: &str, api: Option<String>) -> ExitCode {
    let mut c = match target.connect_or_start().await {
        Ok((c, _)) => c,
        Err(e) => return fail(&e),
    };
    let params = serde_json::json!({ "profile": profile, "api": api });
    match c.call::<Value>(methods::DEVICE_STOP, params).await {
        Ok(v) if v["stopped"] == true => {
            println!("{} stopped", v["avd"].as_str().unwrap_or("?"));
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
