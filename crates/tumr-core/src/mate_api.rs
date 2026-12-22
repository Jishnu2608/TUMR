//! TMW-01: `mate.status`: which TUMR Mate apps are on the device, the engines they carry, and the
//! debug key TUMR signs builds with. Reads only: it starts no device, no app and installs nothing.
//!
//! The engine versions come from `assets/native-modules.json` inside Mate's APK. Mate's build
//! writes that list, and reading it needs neither a running Mate nor the phone's screen.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use serde_json::{json, Value};
use tumr_api::methods::MateStatusParams;
use tumr_api::rpc::{Id, Response};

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
            let modules = sh(&format!(
                "unzip -p \"$(pm path {package} | grep base.apk | cut -d: -f2)\" assets/native-modules.json 2>/dev/null"
            ))
            .unwrap_or_default();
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
    let store = tumr_env::recipe::IsolationDirs::under(toolchains)
        .android_user_home
        .join("debug.keystore");
    if !store.is_file() {
        return None;
    }
    let managed = std::fs::read_dir(toolchains.join("jdks"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path());
    let keytool = managed
        .chain(std::env::var_os("JAVA_HOME").map(Into::into))
        .map(|home| home.join("bin").join("keytool.exe"))
        .find(|k| k.is_file())?;
    // `android` is the fixed, public password of every Android debug key
    let store = store.display().to_string();
    let out = tumr_env::runner::run(
        &keytool,
        &[
            "-J-Duser.language=en",
            "-list",
            "-v",
            "-keystore",
            &store,
            "-storepass",
            "android",
        ],
        &HashMap::new(),
        tumr_env::runner::CHECK_TIMEOUT,
    )
    .ok()?;
    certificate_sha256(&out.stdout)
}

fn certificate_sha256(keytool: &str) -> Option<String> {
    let hex = keytool
        .lines()
        .find_map(|l| l.trim().strip_prefix("SHA256:"))?
        .trim()
        .replace(':', "")
        .to_lowercase();
    (hex.len() == 64 && hex.chars().all(|c| c.is_ascii_hexdigit())).then_some(hex)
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

    #[test]
    fn the_key_fingerprint_is_plain_hex() {
        let line = format!("\t SHA256: {}", vec!["AB"; 32].join(":"));
        assert_eq!(certificate_sha256(&line), Some("ab".repeat(32)));
        assert_eq!(certificate_sha256("keytool error: wrong password"), None);
    }
}
