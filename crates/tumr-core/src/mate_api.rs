//! TMW-01: `mate.status`: which TUMR Mate apps are on the device, the engines they carry, and the
//! debug key TUMR signs builds with. Reads only: it starts no device, no app and installs nothing.
//! TMW-02: `mate.check`: what of a project will not work in Preview (`tumr_mate::check`).
//! TB-13: `mate.send`: hands a project to Mate through the link (`tumr_mate::link`).
//!
//! The engine versions come from `assets/native-modules.json` inside Mate's APK. Mate's build
//! writes that list, and reading it needs neither a running Mate nor the phone's screen.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{json, Value};
use tumr_api::methods::{MateCheckParams, MateSendParams, MateStatusParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_mate::check::{Against, Contents};
use tumr_mate::link::{Link, LinkError, Project};

use crate::api_server::{ok, ApiState};

/// The standard Mate's package id; every other Mate's id continues it (`.custom`).
const MATE: &str = "com.tumr.mate";
/// Preview needs Android 11; older phones run projects as their own app.
const MIN_PREVIEW_API: u32 = 30;
/// Engines named in the status, as they are called in `native-modules.json`.
const ENGINES: &[&str] = &["react-native", "expo", "flutter"];

/// `mate.status`. Without a usable device, `device` is null and `device_note` says why.
pub fn status(state: &ApiState, id: Id, p: &MateStatusParams) -> Response {
    let debug_key = debug_key(&state.toolchains);
    let t = match crate::app_api::target(state, p.target.as_deref()) {
        Ok(t) => t,
        Err(e) => {
            return ok(
                id,
                &json!({ "device": null, "device_note": e.message, "mates": [], "debug_key_sha256": debug_key }),
            )
        }
    };
    let port = state.adb_port;
    let sh = |cmd: &str| tumr_device::adb::shell(port, &t.serial, cmd);
    let listed = match sh(&format!("pm list packages {MATE}")) {
        Ok(out) => out,
        // an unanswered question is not "Mate is not installed"
        Err(e) => {
            let note = format!("{} did not answer: {e}", t.shown);
            return ok(
                id,
                &json!({ "device": null, "device_note": note, "mates": [], "debug_key_sha256": debug_key }),
            );
        }
    };
    let api: Option<u32> = sh("getprop ro.build.version.sdk")
        .ok()
        .and_then(|s| s.trim().parse().ok());
    let mates: Vec<Value> = mate_packages(&listed)
        .iter()
        .map(|package| {
            let info = tumr_device::app::package_info(port, &t.serial, package);
            let modules = sh(&module_list(package)).unwrap_or_default();
            json!({
                "package": package, "kind": kind(package), "engines": engines(&modules),
                "version": info.as_ref().and_then(|i| i.version_name.clone()),
                "version_code": info.as_ref().and_then(|i| i.version_code),
                "running": tumr_device::app::pid(port, &t.serial, package).is_some(),
            })
        })
        .collect();
    ok(
        id,
        &json!({
            "device": t.shown, "api": api,
            "preview_supported": api.map(|a| a >= MIN_PREVIEW_API),
            "mates": mates, "debug_key_sha256": debug_key,
        }),
    )
}

/// `mate.check`: what will not work in Preview. A device is not needed.
pub fn check(state: &ApiState, id: Id, p: &MateCheckParams) -> Response {
    match check_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn check_inner(state: &ApiState, p: &MateCheckParams) -> Result<Value, RpcError> {
    let path = crate::run_api::normalise(&p.path);
    let folder = Path::new(&path);
    if !folder.is_dir() {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("{path} is not a folder"),
        ));
    }
    let device = match crate::app_api::target(state, p.target.as_deref()) {
        Ok(t) => Some(t),
        // a device or a Mate asked for by name has to be there
        Err(e) if p.target.is_some() || p.package.is_some() => return Err(e),
        Err(_) => None,
    };
    let sh = |cmd: &str| {
        let serial = &device.as_ref()?.serial;
        tumr_device::adb::shell(state.adb_port, serial, cmd).ok()
    };
    let mates = sh(&format!("pm list packages {MATE}")).map(|l| mate_packages(&l));
    let package = match &p.package {
        Some(w) => Some(
            mates
                .iter()
                .flatten()
                .find(|m| *m == w)
                .cloned()
                .ok_or_else(|| {
                    RpcError::new(codes::UNAVAILABLE, format!("{w} is not on the device"))
                })?,
        ),
        None => mates.into_iter().flatten().find(|m| kind(m) == "standard"),
    };
    let installed = package.as_deref().and_then(|m| {
        let dump = sh(&format!("dumpsys package {m}"))?;
        Contents::installed(
            &sh(&module_list(m))?,
            tumr_device::permissions::parse_package(&dump)
                .requested
                .into_iter()
                .collect(),
        )
    });
    let known = installed.is_some();
    let with = Against {
        mate: installed.unwrap_or_else(Contents::standard),
        api: sh("getprop ro.build.version.sdk").and_then(|s| s.trim().parse().ok()),
        pub_caches: pub_caches(&state.toolchains),
    };
    let r = tumr_mate::check::check(folder, &with);
    Ok(json!({
        "project": path, "kind": r.kind, "answer": r.answer, "opens": r.answer.opens(),
        "reasons": r.reasons, "device": device.map(|d| d.shown),
        "mate": {
            // null: compared with the standard Mate of this TUMR, not with an installed one
            "package": package.filter(|_| known),
            "react-native": with.mate.react_native, "flutter": with.mate.flutter,
            "expo": with.mate.modules.get("expo"),
        },
    }))
}

/// Prints the module list inside an installed Mate's APK.
fn module_list(package: &str) -> String {
    format!(
        "unzip -p \"$(pm path {package} | grep base.apk | cut -d: -f2)\" assets/native-modules.json 2>/dev/null"
    )
}

/// Dart's package folders: TUMR's own, and the one of a Flutter installed by the user.
fn pub_caches(toolchains: &Path) -> Vec<std::path::PathBuf> {
    let own = tumr_env::recipe::IsolationDirs::under(toolchains).pub_cache;
    let var = |v: &str| std::env::var_os(v).map(std::path::PathBuf::from);
    [
        Some(own),
        var("PUB_CACHE"),
        var("LOCALAPPDATA").map(|p| p.join("Pub").join("Cache")),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// `mate.send`: brings Mate to the front, hands it the project and its file.
pub fn send(state: &ApiState, id: Id, p: &MateSendParams) -> Response {
    match send_inner(state, p) {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn send_inner(state: &ApiState, p: &MateSendParams) -> Result<Value, RpcError> {
    let invalid = |e: String| RpcError::new(codes::INVALID_PARAMS, e);
    let unavailable = |e: String| RpcError::new(codes::UNAVAILABLE, e);
    let project: Project =
        serde_json::from_value(p.project.clone()).map_err(|e| invalid(format!("project: {e}")))?;
    let t = crate::app_api::target(state, p.target.as_deref())?;
    let list = format!("pm list packages {MATE}");
    let listed = tumr_device::adb::shell(state.adb_port, &t.serial, &list)
        .map_err(|e| unavailable(e.to_string()))?;
    let mates = mate_packages(&listed);
    let package = match &p.package {
        Some(w) => mates.iter().find(|m| *m == w),
        None => mates.iter().find(|m| kind(m) != "other"),
    }
    .ok_or_else(|| {
        let name = p.package.as_deref().unwrap_or("TUMR Mate");
        unavailable(format!("{name} is not installed on {}", t.shown))
    })?;
    let begun = std::time::Instant::now();
    bring_to_front(state.adb_port, &t.serial, package).map_err(unavailable)?;
    let link = Link {
        adb_port: state.adb_port,
        serial: t.serial.clone(),
        package: package.clone(),
    };
    let sent = link
        .wait_ready(std::time::Duration::from_secs(20))
        .and_then(|hello| link.open(hello, &project, p.file.as_deref().map(Path::new)))
        .map_err(|e| match e {
            LinkError::Local(e) => invalid(e),
            e => unavailable(e.to_string()),
        })?;
    let seconds = (begun.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    tracing::info!(package = %package, project = %project.id, bytes = sent, seconds, "project sent to Mate");
    Ok(
        json!({ "device": t.shown, "package": package, "project": project.id, "bytes": sent, "seconds": seconds }),
    )
}

/// Android lets only the app in front open a screen, so Mate has to be there. Without a process
/// of its own, another app's screen can still sit on Mate's old task (a sign-in page did in
/// POC-13): Mate then starts on a clean one.
fn bring_to_front(port: u16, serial: &str, package: &str) -> Result<(), String> {
    let activity = tumr_device::app::launcher_activity(port, serial, package)?;
    let fresh = if tumr_device::app::pid(port, serial, package).is_some() {
        ""
    } else {
        "-S --activity-clear-task "
    };
    let out = tumr_device::adb::shell(port, serial, &format!("am start {fresh}-n {activity}"))
        .map_err(|e| e.to_string())?;
    match out.lines().find(|l| l.starts_with("Error")) {
        Some(e) => Err(format!("TUMR Mate did not start: {e}")),
        None => Ok(()),
    }
}

/// Mate's packages in `pm list packages` (which matches any part of a name), standard one first.
fn mate_packages(listed: &str) -> Vec<String> {
    let mut v: Vec<String> = listed
        .lines()
        .filter_map(|l| l.trim().strip_prefix("package:"))
        .filter(|p| {
            p.strip_prefix(MATE)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
        })
        .filter(|p| tumr_device::app::valid_package(p))
        .map(str::to_string)
        .collect();
    v.sort();
    v
}

fn kind(package: &str) -> &'static str {
    match package.strip_prefix(MATE) {
        Some("") => "standard",
        Some(".custom") => "custom",
        _ => "other",
    }
}

/// The engine versions in Mate's module list; empty when the list is missing or unreadable.
fn engines(modules: &str) -> BTreeMap<&'static str, String> {
    let all: HashMap<String, Value> = serde_json::from_str(modules).unwrap_or_default();
    ENGINES
        .iter()
        .filter_map(|e| Some((*e, all.get(*e)?.as_str()?.to_string())))
        .collect()
}

/// SHA-256 of the certificate in TUMR's own debug key, which signs custom Mates and Full builds.
/// `None` until the first build made the key, or without a JDK to read it.
fn debug_key(toolchains: &Path) -> Option<String> {
    let store = crate::key_api::own_store(toolchains);
    let cert = tumr_device::signing::keystore_cert(&crate::key_api::keytool(toolchains)?, &store)?;
    Some(cert.sha256().replace(':', "").to_lowercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_mates_own_packages_count() {
        let l = "package:com.tumr.mate.custom\npackage:com.tumr.materials\npackage:com.tumr.mate\npackage:org.com.tumr.mate\n";
        assert_eq!(mate_packages(l), ["com.tumr.mate", "com.tumr.mate.custom"]);
        assert_eq!(kind("com.tumr.mate"), "standard");
        assert_eq!(kind("com.tumr.mate.custom"), "custom");
        assert_eq!(kind("com.tumr.mate.poc"), "other");
    }

    #[test]
    fn engines_come_from_the_module_list() {
        let e = engines(r#"{"react-native":"0.88.1","expo":"58.1.0","expo-asset":"58.0.21"}"#);
        assert_eq!(e.len(), 2);
        assert_eq!(e["react-native"], "0.88.1");
        assert!(engines("").is_empty() && engines("unzip: no such file").is_empty());
    }
}
