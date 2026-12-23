//! USB-201: does this app fit this device? Checked before a build (Android version vs the
//! project's `minSdk`, free storage) and before an install (the APK's native code vs the device's
//! CPU types, the APK's `minSdk`). Phones differ from TUMR's `x86_64` emulator: `arm64` CPUs, older
//! Android versions, full storage. Every refusal says what is wrong and what to do.

use std::path::Path;

use crate::adb;

/// The oldest Android a phone may run for TUMR: Android 10 (API 29) (owner 2026-12-04: reach
/// most phones people still use).
pub const MIN_PHONE_API: u32 = 29;

/// Why a phone on API `api` is too old for TUMR.
#[must_use]
pub fn phone_too_old(api: u32, device: &str) -> Option<String> {
    (api < MIN_PHONE_API).then(|| {
        format!(
            "{device} runs Android {} (API {api}); TUMR supports phones from Android 10 (API {MIN_PHONE_API}). Use a phone with Android 10 or newer, or an emulator",
            android_version(api)
        )
    })
}

/// Free storage TUMR wants on `/data` before it builds for a device (APK, its copy during the
/// install, app data).
pub const MIN_FREE_BYTES: u64 = 300 * 1024 * 1024;

/// The device's CPU types, most preferred first (`ro.product.cpu.abilist`, e.g.
/// `arm64-v8a,armeabi-v7a,armeabi`).
#[must_use]
pub fn device_abis(port: u16, serial: &str) -> Vec<String> {
    let list = adb::shell(port, serial, "getprop ro.product.cpu.abilist")
        .or_else(|_| adb::shell(port, serial, "getprop ro.product.cpu.abi"))
        .unwrap_or_default();
    parse_abi_list(&list)
}

/// `arm64-v8a,armeabi-v7a` → `["arm64-v8a", "armeabi-v7a"]`.
#[must_use]
pub fn parse_abi_list(text: &str) -> Vec<String> {
    text.trim()
        .split(',')
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect()
}

/// The device's API level (`ro.build.version.sdk`).
#[must_use]
pub fn device_api(port: u16, serial: &str) -> Option<u32> {
    adb::shell(port, serial, "getprop ro.build.version.sdk")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The CPU types an APK has native code for (`lib/<abi>/…` entries); empty = no native code
/// (runs on every CPU).
///
/// # Errors
/// The APK cannot be read as a zip file.
pub fn apk_abis(apk: &Path) -> Result<Vec<String>, String> {
    let f = std::fs::File::open(apk).map_err(|e| format!("cannot open {}: {e}", apk.display()))?;
    let z = zip::ZipArchive::new(f).map_err(|e| format!("{} is not an APK: {e}", apk.display()))?;
    let names: Vec<String> = z
        .file_names()
        .filter_map(Result::ok)
        .map(std::borrow::Cow::into_owned)
        .collect();
    Ok(abis_of_entries(names.iter().map(String::as_str)))
}

/// The ABIs named by `lib/<abi>/<file>` entries, sorted and without duplicates.
pub fn abis_of_entries<'a>(names: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut v: Vec<String> = names
        .filter_map(|n| {
            let rest = n.strip_prefix("lib/")?;
            let (abi, file) = rest.split_once('/')?;
            (!abi.is_empty() && !file.is_empty()).then(|| abi.to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// Why an APK with native code for `apk` cannot run on a device with `device` CPU types;
/// `None` when it can (or when either list is unknown).
#[must_use]
pub fn abi_refusal(apk: &[String], device: &[String]) -> Option<String> {
    if apk.is_empty() || device.is_empty() || apk.iter().any(|a| device.contains(a)) {
        return None;
    }
    Some(format!(
        "the app has native code only for {} but this device's CPU is {}; build it for {} (for example remove `abiFilters` that leave it out, or for React Native include it in `reactNativeArchitectures`)",
        apk.join(", "),
        device.join(", "),
        device.first().map_or("it", String::as_str)
    ))
}

/// Whether an APK has code for the device's own CPU type (the first one it names) or no native
/// code. TB-58: an x86 emulator also names `arm64-v8a`, which it translates; Flutter's debug
/// engine hangs there, so an APK built for a phone is not reused on it.
#[must_use]
pub fn made_for(apk: &[String], device: &[String]) -> bool {
    apk.is_empty() || device.first().is_none_or(|own| apk.contains(own))
}

/// Why a project or APK with `min_sdk` cannot be installed on a device with API `api`.
#[must_use]
pub fn api_refusal(min_sdk: u32, api: u32, device: &str) -> Option<String> {
    (min_sdk > api).then(|| {
        format!(
            "the app needs Android API {min_sdk} or newer (minSdk {min_sdk}) but {device} runs API {api} (Android {}); use a newer device, or lower `minSdk` in the app's build.gradle if the app supports it",
            android_version(api)
        )
    })
}

/// Why `free` bytes on the device are not enough.
#[must_use]
pub fn storage_refusal(free: u64, device: &str) -> Option<String> {
    (free < MIN_FREE_BYTES).then(|| {
        format!(
            "{device} has only {} MB free; installing needs about {} MB. Free some space on the device (Settings → Storage) and run again",
            free / (1024 * 1024),
            MIN_FREE_BYTES / (1024 * 1024)
        )
    })
}

/// `minSdk` from `aapt2 dump badging` (`sdkVersion:'24'`).
#[must_use]
pub fn badging_min_sdk(badging: &str) -> Option<u32> {
    badging
        .lines()
        .find_map(|l| l.strip_prefix("sdkVersion:'"))
        .and_then(|v| v.trim_end_matches('\'').parse().ok())
}

/// The APK's `minSdk` (`aapt2 dump badging`).
#[must_use]
pub fn apk_min_sdk(aapt2: &Path, apk: &Path) -> Option<u32> {
    let out = std::process::Command::new(aapt2)
        .args(["dump", "badging"])
        .arg(apk)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    badging_min_sdk(&String::from_utf8_lossy(&out.stdout))
}

/// The Android version name of an API level (for messages).
#[must_use]
pub fn android_version(api: u32) -> String {
    match api {
        21 => "5.0".into(),
        22 => "5.1".into(),
        23 => "6".into(),
        24 => "7.0".into(),
        25 => "7.1".into(),
        26 => "8.0".into(),
        27 => "8.1".into(),
        28 => "9".into(),
        29 => "10".into(),
        30 => "11".into(),
        31 => "12".into(),
        32 => "12L".into(),
        33..=37 => (api - 20).to_string(),
        _ => format!("API {api}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_phones_apk_is_not_made_for_the_emulator() {
        let v = |l: &str| parse_abi_list(l);
        let emulator = v("x86_64,arm64-v8a");
        assert!(!made_for(&v("arm64-v8a"), &emulator));
        // it can be installed all the same (an app that has nothing else)
        assert_eq!(abi_refusal(&v("arm64-v8a"), &emulator), None);
        assert!(made_for(&v("arm64-v8a,x86_64"), &emulator));
        assert!(made_for(&v("arm64-v8a"), &v("arm64-v8a,armeabi-v7a")));
        assert!(made_for(&[], &emulator) && made_for(&v("x86_64"), &[]));
    }

    #[test]
    fn abis() {
        assert_eq!(
            parse_abi_list("arm64-v8a,armeabi-v7a,armeabi\n"),
            ["arm64-v8a", "armeabi-v7a", "armeabi"]
        );
        assert_eq!(parse_abi_list("").len(), 0);
        let entries = [
            "AndroidManifest.xml",
            "lib/x86_64/libreactnative.so",
            "lib/x86_64/libjsi.so",
            "classes.dex",
            "lib/",
        ];
        assert_eq!(abis_of_entries(entries.iter().copied()), ["x86_64"]);
        let phone: Vec<String> = parse_abi_list("arm64-v8a,armeabi-v7a");
        let x86 = vec!["x86_64".to_string()];
        let msg = abi_refusal(&x86, &phone).unwrap();
        assert!(
            msg.contains("only for x86_64") && msg.contains("arm64-v8a"),
            "{msg}"
        );
        assert_eq!(
            abi_refusal(&[], &phone),
            None,
            "no native code runs anywhere"
        );
        let both = vec!["arm64-v8a".to_string(), "x86_64".to_string()];
        assert_eq!(abi_refusal(&both, &phone), None);
        assert_eq!(abi_refusal(&x86, &[]), None, "unknown device: no refusal");
    }

    #[test]
    fn api_and_storage() {
        let m = api_refusal(30, 29, "d-0123456789ab").unwrap();
        assert!(
            m.contains("API 30") && m.contains("API 29 (Android 10)"),
            "{m}"
        );
        assert_eq!(api_refusal(24, 35, "x"), None);
        assert_eq!(api_refusal(35, 35, "x"), None);
        assert!(storage_refusal(100 * 1024 * 1024, "x")
            .unwrap()
            .contains("100 MB free"));
        assert_eq!(storage_refusal(2 * 1024 * 1024 * 1024, "x"), None);
        assert_eq!(android_version(35), "15");
        assert_eq!(android_version(37), "17");
        assert!(phone_too_old(28, "x")
            .unwrap()
            .contains("Android 9 (API 28)"));
        assert_eq!(phone_too_old(29, "x"), None);
    }

    #[test]
    fn badging() {
        let b = "package: name='com.x' versionCode='1'\nsdkVersion:'24'\ntargetSdkVersion:'35'\n";
        assert_eq!(badging_min_sdk(b), Some(24));
        assert_eq!(badging_min_sdk("package: name='x'"), None);
    }
}
