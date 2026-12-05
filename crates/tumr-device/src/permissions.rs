//! USB-503 / USB-504: what an app may do with the phone's hardware and what it really used.
//!
//! Read only (USB-D5): TUMR never grants or revokes a permission. It reads
//! `dumpsys package <pkg>` (declared and granted permissions, their flags), `dumpsys appops
//! --package <pkg>` (which protected operations the app really performed or was refused) and
//! the app's log lines, and names one of six cases:
//! 1. denied, 2. permanently denied (where Android exposes it), 3. not declared in the manifest,
//! 4. restricted by the Android version, 5. hardware unavailable or switched off (USB-501),
//! 6. granted but the feature still failing.

use serde::Serialize;

use crate::capabilities::{Capability, Status};

/// One runtime permission of the app (main user).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RuntimePerm {
    pub name: String,
    pub granted: bool,
    /// Android's flags (`USER_SET`, `USER_FIXED`, …); `None` when the dump shows none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flags: Option<Vec<String>>,
}

/// What `dumpsys package` says about the app.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct PackagePerms {
    pub target_sdk: Option<u32>,
    pub requested: Vec<String>,
    pub runtime: Vec<RuntimePerm>,
}

/// One app operation from `dumpsys appops` (`CAMERA`, `RECORD_AUDIO`, …).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OpUse {
    pub op: String,
    /// The app performed it (an `Access:` entry).
    pub accessed: bool,
    /// Android refused it (a `Reject:` entry).
    pub rejected: bool,
}

/// One finding of the six cases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Finding {
    /// 1 denied · 2 permanently denied · 3 not declared · 4 restricted · 5 hardware · 6 failing.
    pub case: u8,
    pub kind: &'static str,
    pub permission: String,
    pub message: String,
    pub fix: String,
    pub evidence: String,
}

fn short(p: &str) -> &str {
    p.rsplit('.').next().unwrap_or(p)
}

/// Parses `dumpsys package <pkg>`: target SDK, requested permissions and the main user's
/// runtime permissions.
#[must_use]
pub fn parse_package(text: &str) -> PackagePerms {
    let mut p = PackagePerms::default();
    for l in text.lines() {
        if let Some(i) = l.find("targetSdk=") {
            p.target_sdk = l[i + 10..]
                .split(|c: char| !c.is_ascii_digit())
                .next()
                .and_then(|n| n.parse().ok());
            break;
        }
    }
    let lines: Vec<&str> = text.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    if let Some(i) = lines
        .iter()
        .position(|l| l.trim() == "requested permissions:")
    {
        let base = indent(lines[i]);
        for l in &lines[i + 1..] {
            if l.trim().is_empty() || indent(l) <= base {
                break;
            }
            p.requested
                .push(l.trim().split(':').next().unwrap_or("").to_string());
        }
    }
    // the main user's block, then its runtime permissions
    let user0 = lines
        .iter()
        .position(|l| l.trim_start().starts_with("User 0:"))
        .unwrap_or(0);
    if let Some(off) = lines[user0..]
        .iter()
        .position(|l| l.trim() == "runtime permissions:")
    {
        let i = user0 + off;
        let base = indent(lines[i]);
        for l in &lines[i + 1..] {
            if l.trim().is_empty() || indent(l) <= base {
                break;
            }
            let t = l.trim();
            let Some((name, rest)) = t.split_once(':') else {
                continue;
            };
            let granted = rest.contains("granted=true");
            let flags = rest.split_once("flags=[").map(|(_, f)| {
                f.trim_end_matches(']')
                    .split('|')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            });
            p.runtime.push(RuntimePerm {
                name: name.trim().to_string(),
                granted,
                flags,
            });
        }
    }
    p
}

/// Parses the package part of `dumpsys appops --package <pkg>`.
#[must_use]
pub fn parse_appops(text: &str, package: &str) -> Vec<OpUse> {
    let mut out: Vec<OpUse> = Vec::new();
    let mut inside = false;
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with("Package ") {
            inside = t.trim_end_matches(':').ends_with(package);
            continue;
        }
        if t.starts_with("Uid ") || (l.len() - l.trim_start().len() <= 2 && !t.is_empty()) {
            inside = false;
        }
        if !inside {
            continue;
        }
        // `CAMERA (allow):` / `RECORD_AUDIO (allow / switch …):`
        if let Some((op, _)) = t.split_once(" (") {
            if op.chars().all(|c| c.is_ascii_uppercase() || c == '_') && t.ends_with(':') {
                out.push(OpUse {
                    op: op.to_string(),
                    ..OpUse::default()
                });
                continue;
            }
        }
        if let Some(last) = out.last_mut() {
            if t.starts_with("Access:") {
                last.accessed = true;
            } else if t.starts_with("Reject:") {
                last.rejected = true;
            }
        }
    }
    out
}

/// The capability (USB-501) and app operation a permission is for.
#[must_use]
pub fn hardware_of(permission: &str) -> Option<(&'static str, &'static str)> {
    Some(match short(permission) {
        "CAMERA" => ("camera", "CAMERA"),
        "RECORD_AUDIO" => ("microphone", "RECORD_AUDIO"),
        "ACCESS_FINE_LOCATION" => ("location", "FINE_LOCATION"),
        "ACCESS_COARSE_LOCATION" => ("location", "COARSE_LOCATION"),
        "BLUETOOTH_SCAN" | "BLUETOOTH_CONNECT" | "BLUETOOTH" | "BLUETOOTH_ADMIN" => {
            ("bluetooth", "BLUETOOTH_SCAN")
        }
        "NFC" => ("nfc", ""),
        "USE_BIOMETRIC" | "USE_FINGERPRINT" => ("fingerprint", ""),
        "VIBRATE" => ("vibration", "VIBRATE"),
        _ => return None,
    })
}

/// Words in a log line that mean the feature failed, per capability (case 6).
fn failure_words(cap: &str) -> &'static [&'static str] {
    match cap {
        "camera" => &[
            "cameraaccessexception",
            "camera disabled",
            "camera device error",
            "failed to connect to camera",
        ],
        "microphone" => &[
            "audiorecord: start",
            "audiorecord: could not",
            "startrecording() called on an uninitialized",
            "audio input blocked",
        ],
        "location" => &["location unavailable", "no location provider"],
        "bluetooth" => &["scan failed", "bluetoothlescanner: could not"],
        _ => &[],
    }
}

/// The permission named in a "requires …" / "Permission Denial" log line.
#[must_use]
pub fn required_permission(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if !(lower.contains("permission denial")
        || lower.contains("securityexception")
        || lower.contains("requires android.permission"))
    {
        return None;
    }
    let i = line.find("android.permission.")?;
    let p: String = line[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
        .collect();
    (p.len() > "android.permission.".len()).then_some(p)
}

/// The six cases for one app. `api` is the device's API level, `caps` the USB-501 registry and
/// `log` the app's recent warning/error log lines (`tag: text`).
#[must_use]
#[allow(clippy::too_many_lines)] // one rule per case, kept together
pub fn diagnose(
    pkg: &PackagePerms,
    ops: &[OpUse],
    api: Option<u32>,
    caps: &[Capability],
    log: &[String],
) -> Vec<Finding> {
    let mut out = Vec::new();
    let op = |name: &str| ops.iter().find(|o| o.op == name);
    let cap = |id: &str| caps.iter().find(|c| c.id == id);
    let api = api.unwrap_or(0);
    let target = pkg.target_sdk.unwrap_or(0);

    for r in &pkg.runtime {
        let name = short(&r.name);
        if r.granted {
            // 6: granted, yet Android refused the operation (privacy toggle) or the log says it failed
            let Some((cap_id, op_name)) = hardware_of(&r.name) else {
                continue;
            };
            let refused = !op_name.is_empty() && op(op_name).is_some_and(|o| o.rejected);
            // the privacy switch: Android does not refuse, the app gets black frames / silence
            if let Some(c) = cap(cap_id).filter(|c| c.evidence.contains("privacy toggle")) {
                out.push(Finding {
                    case: 6,
                    kind: "granted_but_failing",
                    permission: r.name.clone(),
                    message: format!(
                        "{name} is granted, but {} access is blocked on the phone: the app gets {} without an error",
                        c.name.trim_end_matches(" (any)").to_lowercase(),
                        if cap_id == "camera" { "black frames" } else { "silence" }
                    ),
                    fix: format!(
                        "Unblock {} access in the phone's quick settings or privacy settings; in the app, use Android's sensor-privacy check to tell the user.",
                        c.name.trim_end_matches(" (any)").to_lowercase()
                    ),
                    evidence: format!("USB-501: {} — {}", c.name, c.evidence),
                });
                continue;
            }
            let words = failure_words(cap_id);
            let failed_line = log.iter().find(|l| {
                let l = l.to_ascii_lowercase();
                words.iter().any(|w| l.contains(w))
            });
            if refused || failed_line.is_some() {
                out.push(Finding {
                    case: 6,
                    kind: "granted_but_failing",
                    permission: r.name.clone(),
                    message: format!("{name} is granted, but the {cap_id} still failed for the app"),
                    fix: format!(
                        "Check that the {cap_id} is not blocked in the phone's quick settings (privacy toggle) or used by another app, then try again."
                    ),
                    evidence: if refused {
                        format!("app ops: {op_name} refused while granted")
                    } else {
                        format!("log: {}", failed_line.map_or("", String::as_str))
                    },
                });
            }
            continue;
        }
        let flags = r.flags.as_deref();
        let has = |f: &str| flags.is_some_and(|v| v.iter().any(|x| x == f));
        if name == "ACCESS_BACKGROUND_LOCATION" && api >= 30 {
            out.push(Finding {
                case: 4,
                kind: "restricted",
                permission: r.name.clone(),
                message: "Background location cannot be granted from the app's dialog on Android 11 or newer".into(),
                fix: "Ask for foreground location first, then send the user to the app's settings to choose \"Allow all the time\".".into(),
                evidence: format!("API {api}; not granted"),
            });
            continue;
        }
        // 4: restricted by Android, whatever the user chooses
        if has("RESTRICTION_INSTALLER_EXEMPT")
            || has("APPLY_RESTRICTION")
            || has("RESTRICTION_SYSTEM_EXEMPT")
        {
            out.push(Finding {
                case: 4,
                kind: "restricted",
                permission: r.name.clone(),
                message: format!("{name} is a restricted permission on this Android version"),
                fix: "Android only grants it to apps that qualify (for example the default SMS app); find another way or check the policy.".into(),
                evidence: "permission flags show a restriction".into(),
            });
            continue;
        }
        if has("USER_FIXED") {
            out.push(Finding {
                case: 2,
                kind: "permanently_denied",
                permission: r.name.clone(),
                message: format!("{name} is permanently denied: Android will not show the prompt again"),
                fix: "The user must allow it in the app's settings on the phone (TUMR never grants permissions).".into(),
                evidence: "flag USER_FIXED".into(),
            });
            continue;
        }
        let asked = has("USER_SET")
            || hardware_of(&r.name)
                .and_then(|(_, o)| (!o.is_empty()).then(|| op(o)).flatten())
                .is_some_and(|o| o.rejected);
        if asked {
            out.push(Finding {
                case: 1,
                kind: "denied",
                permission: r.name.clone(),
                message: format!(
                    "{name} was denied{}",
                    if flags.is_none() {
                        " (whether it is permanent is not detectable on this phone)"
                    } else {
                        ""
                    }
                ),
                fix: "Handle the refusal in the app (explain why it is needed, keep working without it); the user can ask again or allow it in settings.".into(),
                evidence: if has("USER_SET") {
                    "flag USER_SET, not granted".into()
                } else {
                    "app ops: refused".into()
                },
            });
        }
    }

    // 3: the app needed a permission it never declared
    for l in log {
        if let Some(p) = required_permission(l) {
            if !pkg.requested.iter().any(|r| r == &p) && !out.iter().any(|f| f.permission == p) {
                out.push(Finding {
                    case: 3,
                    kind: "not_declared",
                    permission: p.clone(),
                    message: format!("The app used {} without declaring it in AndroidManifest.xml", short(&p)),
                    fix: format!("Add <uses-permission android:name=\"{p}\" /> to AndroidManifest.xml (and request it at runtime if it is dangerous)."),
                    evidence: format!("log: {l}"),
                });
            }
        }
    }

    // 4: legacy permissions that no longer apply on this Android version
    let declares = |p: &str| pkg.requested.iter().any(|r| short(r) == p);
    if api >= 31
        && target >= 31
        && (declares("BLUETOOTH") || declares("BLUETOOTH_ADMIN"))
        && !declares("BLUETOOTH_SCAN")
        && !declares("BLUETOOTH_CONNECT")
    {
        out.push(Finding {
            case: 4,
            kind: "restricted",
            permission: "android.permission.BLUETOOTH".into(),
            message: "BLUETOOTH / BLUETOOTH_ADMIN do not allow scanning or connecting on Android 12 or newer".into(),
            fix: "Declare and request BLUETOOTH_SCAN and BLUETOOTH_CONNECT (keep the old ones with android:maxSdkVersion=\"30\").".into(),
            evidence: format!("API {api}, targetSdk {target}"),
        });
    }
    if api >= 33
        && target >= 33
        && declares("READ_EXTERNAL_STORAGE")
        && !declares("READ_MEDIA_IMAGES")
    {
        out.push(Finding {
            case: 4,
            kind: "restricted",
            permission: "android.permission.READ_EXTERNAL_STORAGE".into(),
            message: "READ_EXTERNAL_STORAGE grants nothing on Android 13 or newer".into(),
            fix:
                "Use READ_MEDIA_IMAGES / READ_MEDIA_VIDEO / READ_MEDIA_AUDIO, or the photo picker."
                    .into(),
            evidence: format!("API {api}, targetSdk {target}"),
        });
    }

    // 5: the hardware behind a declared permission is missing or switched off
    let mut seen = Vec::new();
    for p in &pkg.requested {
        let Some((cap_id, _)) = hardware_of(p) else {
            continue;
        };
        // already named as case 6 (granted, but blocked)
        if seen.contains(&cap_id) || out.iter().any(|f| f.case == 6 && &f.permission == p) {
            continue;
        }
        seen.push(cap_id);
        let Some(c) = cap(cap_id) else { continue };
        let (msg, fix) = match c.status {
            Status::Unavailable => (
                format!("The app declares {}, but this phone has no {}", short(p), c.name),
                "Make the feature optional (<uses-feature android:required=\"false\">) and handle its absence; test on a phone that has it.".to_string(),
            ),
            Status::UserActionRequired => (
                format!("{} is switched off on the phone, so {} cannot work", c.name, short(p)),
                format!("Turn {} on on the phone (TUMR does not change settings).", c.name),
            ),
            _ => continue,
        };
        out.push(Finding {
            case: 5,
            kind: "hardware_unavailable",
            permission: p.clone(),
            message: msg,
            fix,
            evidence: format!("USB-501: {} — {}", c.name, c.evidence),
        });
    }
    out
}

/// One row of the hardware view (USB-504): the phone, the permission and the app's use, kept
/// apart so a feature the app never used never looks tested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HardwareRow {
    pub capability: &'static str,
    pub name: &'static str,
    /// The phone's status (USB-501).
    pub phone: Status,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    /// `granted`, `denied`, `not_asked`, `install` (granted at install), `not_declared`, `none`.
    pub permission_state: &'static str,
    /// `used`, `refused`, `not_used`, `not_tracked` (Android keeps no record for it).
    pub app_use: &'static str,
}

/// The hardware view for one app.
#[must_use]
pub fn hardware_rows(pkg: &PackagePerms, ops: &[OpUse], caps: &[Capability]) -> Vec<HardwareRow> {
    let perm_for = |cap: &str| -> Option<&'static str> {
        Some(match cap {
            "camera" | "camera_rear" | "camera_front" => "android.permission.CAMERA",
            "microphone" => "android.permission.RECORD_AUDIO",
            "location" | "gps" => "android.permission.ACCESS_FINE_LOCATION",
            "bluetooth" | "bluetooth_le" => "android.permission.BLUETOOTH_SCAN",
            "nfc" => "android.permission.NFC",
            "fingerprint" | "face" => "android.permission.USE_BIOMETRIC",
            "vibration" => "android.permission.VIBRATE",
            _ => return None,
        })
    };
    caps.iter()
        .map(|c| {
            let perm = perm_for(c.id);
            let state =
                match perm {
                    None => "none",
                    Some(p) => {
                        let alt = (p.ends_with("FINE_LOCATION"))
                            .then_some("android.permission.ACCESS_COARSE_LOCATION");
                        let declared = pkg
                            .requested
                            .iter()
                            .any(|r| r == p || Some(r.as_str()) == alt);
                        if !declared {
                            "not_declared"
                        } else if let Some(r) = pkg
                            .runtime
                            .iter()
                            .find(|r| r.name == p || Some(r.name.as_str()) == alt && r.granted)
                        {
                            if r.granted {
                                "granted"
                            } else if r.flags.as_deref().is_some_and(|f| {
                                f.iter().any(|x| x == "USER_SET" || x == "USER_FIXED")
                            }) {
                                "denied"
                            } else {
                                "not_asked"
                            }
                        } else {
                            "install"
                        }
                    }
                };
            let op_name = perm
                .and_then(hardware_of)
                .map(|(_, o)| o)
                .filter(|o| !o.is_empty());
            let app_use = match op_name {
                None => "not_tracked",
                Some(o) => {
                    let found: Vec<&OpUse> = ops
                        .iter()
                        .filter(|x| {
                            x.op == o || (o == "FINE_LOCATION" && x.op == "COARSE_LOCATION")
                        })
                        .collect();
                    if found.iter().any(|x| x.accessed) {
                        "used"
                    } else if found.iter().any(|x| x.rejected) {
                        "refused"
                    } else {
                        "not_used"
                    }
                }
            };
            HardwareRow {
                capability: c.id,
                name: c.name,
                phone: c.status,
                permission: perm.map(str::to_string),
                permission_state: state,
                app_use,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // shapes from a real phone (Android 17), cut down
    const PKG: &str = "Packages:\n  Package [com.x.hw] (1):\n    versionCode=1 minSdk=29 targetSdk=36\n    requested permissions:\n      android.permission.POST_NOTIFICATIONS\n      android.permission.ACCESS_FINE_LOCATION\n      android.permission.NFC\n      android.permission.CAMERA\n      android.permission.RECORD_AUDIO\n      android.permission.BLUETOOTH_SCAN\n      android.permission.ACCESS_BACKGROUND_LOCATION\n    install permissions:\n      android.permission.NFC: granted=true\n    User 0: installed=true\n      runtime permissions:\n        android.permission.POST_NOTIFICATIONS: granted=false, flags=[ USER_SENSITIVE_WHEN_GRANTED|USER_SENSITIVE_WHEN_DENIED]\n        android.permission.ACCESS_FINE_LOCATION: granted=true, flags=[ USER_SET|USER_SENSITIVE_WHEN_GRANTED]\n        android.permission.CAMERA: granted=false, flags=[ USER_SET|USER_SENSITIVE_WHEN_GRANTED]\n        android.permission.RECORD_AUDIO: granted=false, flags=[ USER_SET|USER_FIXED|USER_SENSITIVE_WHEN_GRANTED]\n        android.permission.BLUETOOTH_SCAN: granted=true, flags=[ USER_SET]\n        android.permission.ACCESS_BACKGROUND_LOCATION: granted=false, flags=[ USER_SENSITIVE_WHEN_GRANTED]\n    User 10: installed=false\n      runtime permissions:\n";
    const OPS: &str = "AppOps Service state:\n  Uid u0a497:\n    state=top\n      CAMERA: mode=ignore\n  Package com.x.hw:\n    FINE_LOCATION (allow):\n      null=[\n        Access: [top-s] 2026-12-05 21:30:01.123 (-1m2s3ms)\n      ]\n    BLUETOOTH_SCAN (allow):\n      null=[\n        Reject: [top-s] 2026-12-05 21:31:01.123 (-2s)\n      ]\n";

    fn caps(nfc: Status) -> Vec<Capability> {
        let c = |id, name, status| Capability {
            id,
            name,
            status,
            evidence: "test".into(),
            note: None,
        };
        vec![
            c("camera", "Camera (any)", Status::Available),
            c("microphone", "Microphone", Status::Available),
            c("location", "Location", Status::Available),
            c("bluetooth", "Bluetooth", Status::Available),
            c("nfc", "NFC", nfc),
            c("vibration", "Vibration", Status::Available),
            c("barometer", "Barometer", Status::Unavailable),
        ]
    }

    fn kinds(f: &[Finding]) -> Vec<(u8, String)> {
        f.iter()
            .map(|f| (f.case, short(&f.permission).to_string()))
            .collect()
    }

    #[test]
    fn parses_a_real_dump() {
        let p = parse_package(PKG);
        assert_eq!(p.target_sdk, Some(36));
        assert_eq!(p.requested.len(), 7);
        assert_eq!(p.runtime.len(), 6, "only user 0");
        assert!(p.runtime[1].granted);
        let o = parse_appops(OPS, "com.x.hw");
        assert_eq!(o.len(), 2);
        assert!(o[0].accessed && !o[0].rejected);
        assert!(o[1].rejected);
    }

    #[test]
    fn the_six_cases() {
        let p = parse_package(PKG);
        let o = parse_appops(OPS, "com.x.hw");
        let log = vec![
            "ActivityManager: Permission Denial: opening provider com.android.providers.contacts.ContactsProvider2 from ProcessRecord{1 4242:com.x.hw/u0a497} requires android.permission.READ_CONTACTS".to_string(),
        ];
        let f = diagnose(&p, &o, Some(37), &caps(Status::Unavailable), &log);
        let k = kinds(&f);
        assert!(k.contains(&(1, "CAMERA".into())), "{k:?}");
        assert!(k.contains(&(2, "RECORD_AUDIO".into())), "{k:?}");
        assert!(k.contains(&(3, "READ_CONTACTS".into())), "{k:?}");
        assert!(
            k.contains(&(4, "ACCESS_BACKGROUND_LOCATION".into())),
            "{k:?}"
        );
        assert!(k.contains(&(5, "NFC".into())), "{k:?}");
        // granted, but the operation was refused (privacy toggle)
        assert!(k.contains(&(6, "BLUETOOTH_SCAN".into())), "{k:?}");
        // never asked: no finding
        assert!(!k.iter().any(|(_, n)| n == "POST_NOTIFICATIONS"), "{k:?}");
        // every finding has a fix
        assert!(f.iter().all(|x| !x.fix.is_empty()));
    }

    #[test]
    fn switched_off_and_failing_logs() {
        let p = parse_package(PKG);
        let f = diagnose(&p, &[], Some(37), &caps(Status::UserActionRequired), &[]);
        assert!(f
            .iter()
            .any(|x| x.case == 5 && x.message.contains("switched off")));
        let log = vec!["MyApp: CameraAccessException: CAMERA_DISABLED (1)".to_string()];
        let mut p2 = p.clone();
        p2.runtime.iter_mut().for_each(|r| r.granted = true);
        let f = diagnose(&p2, &[], Some(37), &caps(Status::Available), &log);
        assert!(
            f.iter()
                .any(|x| x.case == 6 && x.permission.ends_with("CAMERA")),
            "{f:?}"
        );
    }

    #[test]
    fn privacy_switch_is_case_6() {
        let mut p = parse_package(PKG);
        p.runtime.iter_mut().for_each(|r| r.granted = true);
        let mut c = caps(Status::Available);
        c[0].status = Status::UserActionRequired;
        c[0].evidence = "feature android.hardware.camera.any; blocked by the privacy toggle".into();
        let f = diagnose(&p, &[], Some(37), &c, &[]);
        assert!(
            f.iter()
                .any(|x| x.case == 6 && x.message.contains("black frames")),
            "{f:?}"
        );
        assert!(
            !f.iter()
                .any(|x| x.case == 5 && x.permission.ends_with("CAMERA")),
            "{f:?}"
        );
        assert!(!f.iter().any(|x| x.message.contains("(any)")), "{f:?}");
    }

    #[test]
    fn no_flags_means_not_detectable() {
        let p = PackagePerms {
            target_sdk: Some(36),
            requested: vec!["android.permission.CAMERA".into()],
            runtime: vec![RuntimePerm {
                name: "android.permission.CAMERA".into(),
                granted: false,
                flags: None,
            }],
        };
        let o = vec![OpUse {
            op: "CAMERA".into(),
            accessed: false,
            rejected: true,
        }];
        let f = diagnose(&p, &o, Some(29), &[], &[]);
        assert_eq!(f[0].case, 1);
        assert!(f[0].message.contains("not detectable"));
    }

    #[test]
    fn legacy_bluetooth_on_new_android() {
        let p = PackagePerms {
            target_sdk: Some(34),
            requested: vec!["android.permission.BLUETOOTH".into()],
            runtime: vec![],
        };
        let f = diagnose(&p, &[], Some(34), &[], &[]);
        assert_eq!(f[0].case, 4);
        assert_eq!(diagnose(&p, &[], Some(30), &[], &[]), Vec::new());
    }

    #[test]
    fn hardware_view_never_ticks_unused_hardware() {
        let p = parse_package(PKG);
        let o = parse_appops(OPS, "com.x.hw");
        let rows = hardware_rows(&p, &o, &caps(Status::Available));
        let row = |id: &str| rows.iter().find(|r| r.capability == id).unwrap();
        assert_eq!(row("location").app_use, "used");
        assert_eq!(row("location").permission_state, "granted");
        assert_eq!(row("camera").app_use, "not_used");
        assert_eq!(row("camera").permission_state, "denied");
        assert_eq!(row("bluetooth").app_use, "refused");
        assert_eq!(row("nfc").permission_state, "install");
        assert_eq!(row("barometer").app_use, "not_tracked");
        assert_eq!(row("vibration").permission_state, "not_declared");
    }
}
