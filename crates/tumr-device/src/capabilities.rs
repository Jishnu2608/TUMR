//! USB-501: what hardware a device has and whether it is switched on, read from the phone's own
//! reports (`pm list features`, `dumpsys sensorservice`, a few service dumps). Read only: nothing
//! is switched, granted or changed.
//!
//! Rules: a feature the phone reports as absent is "unavailable" only when the report itself was
//! read; anything TUMR could not read is "unknown", never "unavailable". "Available" here means
//! the phone reports the hardware (and, where Android says, that it is on); whether the app under
//! test used it is a separate question (USB-504). Biometric dumps are never read: they hold
//! enrolment and usage counts (USB-506); fingerprint and face come from the feature flags only.

use serde::Serialize;

use crate::adb;

/// Status of one capability (`docs/usb/USB_HARDWARE_CAPABILITY_MATRIX.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Available,
    Unavailable,
    /// Present, but the app's permission is missing (filled per app by USB-503).
    PermissionRequired,
    /// Present, but switched off by the user (Bluetooth, Wi-Fi, NFC, location, privacy toggles).
    UserActionRequired,
    /// Blocked by the Android version, maker or policy.
    Restricted,
    /// TUMR could not read it.
    Unknown,
    /// TUMR does not check it.
    Unsupported,
}

/// One capability of a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Capability {
    pub id: &'static str,
    pub name: &'static str,
    pub status: Status,
    /// Where the status comes from.
    pub evidence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// The raw reports (`None` = the command failed or was not run).
#[derive(Debug, Clone, Default)]
pub struct Sources {
    pub features: Option<String>,
    pub sensors: Option<String>,
    pub bluetooth: Option<String>,
    pub wifi: Option<String>,
    pub nfc: Option<String>,
    pub location: Option<String>,
    pub vibrator: Option<String>,
    pub sensor_privacy: Option<String>,
    pub storage: Option<String>,
}

/// Feature names from `pm list features` (`feature:android.hardware.camera`), `None` when the
/// output does not look like a feature list.
#[must_use]
pub fn parse_features(text: &str) -> Option<Vec<String>> {
    let v: Vec<String> = text
        .lines()
        .filter_map(|l| l.trim().strip_prefix("feature:"))
        .map(|f| f.split('=').next().unwrap_or(f).to_string())
        .collect();
    (!v.is_empty()).then_some(v)
}

/// Sensor types from `dumpsys sensorservice`'s "Sensor List" (`type: android.sensor.light(5)`),
/// `None` when there is no sensor list.
#[must_use]
pub fn parse_sensor_types(text: &str) -> Option<Vec<String>> {
    if !text.contains("Sensor List") {
        return None;
    }
    let mut v: Vec<String> = text
        .lines()
        .filter_map(|l| {
            let rest = l.split("type: ").nth(1)?;
            Some(rest.split('(').next()?.trim().to_string())
        })
        .collect();
    v.sort();
    v.dedup();
    Some(v)
}

/// On/off from a service dump: `Some(true|false)` when one of the known lines is present.
#[must_use]
pub fn parse_on(kind: &str, text: &str) -> Option<bool> {
    let lower = text.to_ascii_lowercase();
    match kind {
        // `dumpsys bluetooth_manager`: `  State:         ON`
        // `BLE_ON`: the user switched Bluetooth off, Android keeps LE scanning for location
        "bluetooth" | "bluetooth_le" => lower.lines().find_map(|l| {
            let v = l.trim().strip_prefix("state:")?.trim();
            match v {
                "on" => Some(true),
                "ble_on" => Some(kind == "bluetooth_le"),
                "off" => Some(false),
                _ => None,
            }
        }),
        // `cmd wifi status`: `Wifi is enabled` / `Wifi is disabled`
        "wifi" => {
            if lower.contains("wifi is enabled") {
                Some(true)
            } else if lower.contains("wifi is disabled") {
                Some(false)
            } else {
                None
            }
        }
        // `dumpsys nfc`: `mState=on`
        "nfc" => lower.lines().find_map(|l| match l.trim() {
            "mstate=on" => Some(true),
            "mstate=off" => Some(false),
            _ => None,
        }),
        // `dumpsys location`: `Location Setting:` then `[u0] true` (main user), or `enabled=true`
        "location" => {
            let i = lower.find("location setting")?;
            let rest = &lower[i..];
            rest.lines().skip(1).take(4).find_map(|l| {
                let t = l.trim();
                let v = t
                    .strip_prefix("[u0]")
                    .or_else(|| t.strip_prefix("enabled="))?
                    .trim();
                match v {
                    "true" => Some(true),
                    "false" => Some(false),
                    _ => None,
                }
            })
        }
        _ => None,
    }
}

/// Vibrator count from `dumpsys vibrator_manager` (`vibratorIds = [0]`).
#[must_use]
pub fn parse_vibrators(text: &str) -> Option<usize> {
    let line = text.lines().find(|l| l.contains("vibratorIds"))?;
    let inside = line.split('[').nth(1)?.split(']').next()?;
    Some(inside.split(',').filter(|s| !s.trim().is_empty()).count())
}

/// Whether the user blocked a sensor with Android's privacy toggle (API 31+), from
/// `dumpsys sensor_privacy`; `None` when the dump does not say.
#[must_use]
pub fn privacy_blocked(text: &str, sensor: &str) -> Option<bool> {
    let lower = text.to_ascii_lowercase();
    // Android 13+: `sensor=2` (1 microphone, 2 camera) then `state_type=1` (1 blocked, 2 not)
    let id = match sensor {
        "microphone" => "sensor=1",
        "camera" => "sensor=2",
        _ => "",
    };
    if !id.is_empty() {
        let lines: Vec<&str> = lower.lines().map(str::trim).collect();
        if let Some(i) = lines.iter().position(|l| *l == id) {
            let state = lines[i + 1..]
                .iter()
                .take_while(|l| !l.starts_with("sensor="))
                .find_map(|l| l.strip_prefix("state_type="));
            match state {
                Some("1") => return Some(true),
                Some("2") => return Some(false),
                _ => {}
            }
        }
    }
    let mut said = None;
    for l in lower.lines().filter(|l| l.contains(sensor)) {
        if l.contains("enabled=true") || l.contains("state=enabled") {
            return Some(true);
        }
        if l.contains("enabled=false") || l.contains("state=disabled") {
            said = Some(false);
        }
    }
    said
}

/// Free space of `/data` in KB from `df /data`.
#[must_use]
pub fn parse_free_kb(text: &str) -> Option<u64> {
    let row = text.lines().nth(1)?;
    row.split_whitespace().nth(3)?.parse().ok()
}

fn cap(
    id: &'static str,
    name: &'static str,
    status: Status,
    evidence: impl Into<String>,
) -> Capability {
    Capability {
        id,
        name,
        status,
        evidence: evidence.into(),
        note: None,
    }
}

/// The registry from the reports.
#[must_use]
#[allow(clippy::too_many_lines)] // one entry per capability, kept in one place
pub fn evaluate(s: &Sources) -> Vec<Capability> {
    use Status::{Available, Unavailable, Unknown, UserActionRequired};
    let features = s.features.as_deref().and_then(parse_features);
    let sensors = s.sensors.as_deref().and_then(parse_sensor_types);
    let flag = |f: &str| -> Option<bool> { features.as_ref().map(|v| v.iter().any(|x| x == f)) };
    // a feature flag: present / absent / feature list not read
    let by_flag = |id, name, f: &'static str| -> Capability {
        match flag(f) {
            Some(true) => cap(id, name, Available, format!("feature {f}")),
            Some(false) => cap(id, name, Unavailable, format!("no feature {f}")),
            None => cap(id, name, Unknown, "the feature list could not be read"),
        }
    };
    // present by flag, then on/off by a service dump
    let switchable = |id, name, f: &'static str, kind: &str, dump: Option<&str>| -> Capability {
        let mut c = by_flag(id, name, f);
        if c.status == Available {
            match dump.and_then(|d| parse_on(kind, d)) {
                Some(true) => c.evidence.push_str("; switched on"),
                Some(false) => {
                    c.status = UserActionRequired;
                    c.evidence.push_str("; switched off");
                    c.note = Some(format!(
                        "Turn {name} on on the phone (TUMR does not change settings)."
                    ));
                }
                None => c.note = Some("on/off state could not be read".into()),
            }
        }
        c
    };
    // a sensor: the sensor list first, the feature flag second
    let sensor = |id, name, ty: &'static str, f: Option<&'static str>| -> Capability {
        if let Some(list) = sensors.as_ref() {
            if list.iter().any(|t| t == ty) {
                return cap(id, name, Available, format!("sensor {ty}"));
            }
            if f.and_then(flag) == Some(true) {
                return cap(
                    id,
                    name,
                    Available,
                    format!("feature {}", f.unwrap_or_default()),
                );
            }
            return cap(id, name, Unavailable, format!("no {ty} in the sensor list"));
        }
        match f {
            Some(f) => by_flag(id, name, f),
            None => cap(id, name, Unknown, "the sensor list could not be read"),
        }
    };
    // a privacy toggle on top of a present sensor (microphone, camera)
    let toggled = |mut c: Capability, sensor_name: &str| -> Capability {
        if c.status == Available
            && s.sensor_privacy
                .as_deref()
                .and_then(|t| privacy_blocked(t, sensor_name))
                == Some(true)
        {
            c.status = UserActionRequired;
            c.evidence.push_str("; blocked by the privacy toggle");
            c.note = Some(format!(
                "Allow {sensor_name} access in the phone's quick settings."
            ));
        }
        c
    };

    let mut v = vec![
        toggled(
            by_flag("camera", "Camera (any)", "android.hardware.camera.any"),
            "camera",
        ),
        by_flag("camera_rear", "Rear camera", "android.hardware.camera"),
        by_flag(
            "camera_front",
            "Front camera",
            "android.hardware.camera.front",
        ),
        by_flag("flash", "Flash / torch", "android.hardware.camera.flash"),
        by_flag(
            "autofocus",
            "Autofocus",
            "android.hardware.camera.autofocus",
        ),
        toggled(
            by_flag("microphone", "Microphone", "android.hardware.microphone"),
            "microphone",
        ),
        by_flag("audio_out", "Audio output", "android.hardware.audio.output"),
        by_flag("fingerprint", "Fingerprint", "android.hardware.fingerprint"),
        by_flag("face", "Face", "android.hardware.biometrics.face"),
        switchable(
            "location",
            "Location",
            "android.hardware.location",
            "location",
            s.location.as_deref(),
        ),
        by_flag("gps", "GPS", "android.hardware.location.gps"),
        sensor(
            "accelerometer",
            "Accelerometer",
            "android.sensor.accelerometer",
            Some("android.hardware.sensor.accelerometer"),
        ),
        sensor(
            "gyroscope",
            "Gyroscope",
            "android.sensor.gyroscope",
            Some("android.hardware.sensor.gyroscope"),
        ),
        sensor(
            "magnetometer",
            "Magnetometer / compass",
            "android.sensor.magnetic_field",
            Some("android.hardware.sensor.compass"),
        ),
        sensor(
            "proximity",
            "Proximity",
            "android.sensor.proximity",
            Some("android.hardware.sensor.proximity"),
        ),
        sensor(
            "light",
            "Ambient light",
            "android.sensor.light",
            Some("android.hardware.sensor.light"),
        ),
        sensor(
            "barometer",
            "Barometer",
            "android.sensor.pressure",
            Some("android.hardware.sensor.barometer"),
        ),
        sensor(
            "rotation_vector",
            "Rotation vector",
            "android.sensor.rotation_vector",
            None,
        ),
        sensor(
            "step_counter",
            "Step counter",
            "android.sensor.step_counter",
            Some("android.hardware.sensor.stepcounter"),
        ),
        switchable(
            "bluetooth",
            "Bluetooth",
            "android.hardware.bluetooth",
            "bluetooth",
            s.bluetooth.as_deref(),
        ),
        switchable(
            "bluetooth_le",
            "Bluetooth LE",
            "android.hardware.bluetooth_le",
            "bluetooth_le",
            s.bluetooth.as_deref(),
        ),
        switchable(
            "wifi",
            "Wi-Fi",
            "android.hardware.wifi",
            "wifi",
            s.wifi.as_deref(),
        ),
        switchable(
            "nfc",
            "NFC",
            "android.hardware.nfc",
            "nfc",
            s.nfc.as_deref(),
        ),
        by_flag("usb_host", "USB host (OTG)", "android.hardware.usb.host"),
    ];
    if let Some(c) = v.iter_mut().find(|c| c.id == "face") {
        if c.status == Available {
            c.note = Some(
                "Many phones' face unlock is not strong enough for BiometricPrompt's strong class."
                    .into(),
            );
        }
    }
    v.push(match s.vibrator.as_deref().and_then(parse_vibrators) {
        Some(0) => cap("vibration", "Vibration", Unavailable, "no vibrator listed"),
        Some(n) => cap(
            "vibration",
            "Vibration",
            Available,
            format!("{n} vibrator(s)"),
        ),
        None => cap(
            "vibration",
            "Vibration",
            Unknown,
            "the vibrator service could not be read",
        ),
    });
    v.push(match s.storage.as_deref().and_then(parse_free_kb) {
        Some(kb) => cap(
            "storage",
            "Storage",
            Available,
            format!(
                "{}.{} GB free",
                kb / 1_048_576,
                kb % 1_048_576 * 10 / 1_048_576
            ),
        ),
        None => cap(
            "storage",
            "Storage",
            Unknown,
            "free space could not be read",
        ),
    });
    v
}

/// The registry of the device `serial` (read only).
#[must_use]
pub fn read(port: u16, serial: &str) -> Vec<Capability> {
    let run = |cmd: &str| adb::shell(port, serial, cmd).ok();
    evaluate(&Sources {
        features: run("pm list features"),
        sensors: run("dumpsys sensorservice"),
        bluetooth: run("dumpsys bluetooth_manager"),
        wifi: run("cmd wifi status"),
        nfc: run("dumpsys nfc"),
        location: run("dumpsys location"),
        vibrator: run("dumpsys vibrator_manager"),
        sensor_privacy: run("dumpsys sensor_privacy"),
        storage: run("df /data"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Shapes captured from a real phone (Android 17), cut down.
    const FEATURES: &str = "feature:reqGlEsVersion=0x30002\nfeature:android.hardware.audio.output\nfeature:android.hardware.biometrics.face\nfeature:android.hardware.bluetooth\nfeature:android.hardware.bluetooth_le\nfeature:android.hardware.camera\nfeature:android.hardware.camera.any\nfeature:android.hardware.camera.autofocus\nfeature:android.hardware.camera.flash\nfeature:android.hardware.camera.front\nfeature:android.hardware.fingerprint\nfeature:android.hardware.location\nfeature:android.hardware.location.gps\nfeature:android.hardware.microphone\nfeature:android.hardware.nfc\nfeature:android.hardware.sensor.accelerometer\nfeature:android.hardware.sensor.compass\nfeature:android.hardware.sensor.gyroscope\nfeature:android.hardware.sensor.light\nfeature:android.hardware.sensor.proximity\nfeature:android.hardware.sensor.stepcounter\nfeature:android.hardware.usb.host\nfeature:android.hardware.wifi\n";
    const SENSORS: &str = "Sensor Device:\nSensor List:\n0x0000000b) lsm6dsv Accelerometer Non-wakeup | STMicro | ver: 1 | type: android.sensor.accelerometer(1) | perm: n/a | flags: 0x00000980\n0x00000015) ak0991x Magnetometer Non-wakeup | akm | ver: 1 | type: android.sensor.magnetic_field(2) | perm: n/a\n0x00000016) Gyroscope | x | ver: 1 | type: android.sensor.gyroscope(4) | perm: n/a\n0x00000017) Light | x | ver: 1 | type: android.sensor.light(5) | perm: n/a\n0x00000018) Proximity | x | ver: 1 | type: android.sensor.proximity(8) | perm: n/a\n0x00000019) RV | x | ver: 1 | type: android.sensor.rotation_vector(11) | perm: n/a\n0x0000001a) Step | x | ver: 1 | type: android.sensor.step_counter(19) | perm: n/a\n";
    const LOCATION: &str = "Location Manager State:\n  Location Settings:\n    Location Setting: \n      [u0] true\n      [u10] true\n";

    fn phone() -> Sources {
        Sources {
            features: Some(FEATURES.into()),
            sensors: Some(SENSORS.into()),
            bluetooth: Some("Bluetooth Status\n  State:         ON\n".into()),
            wifi: Some("Wifi is disabled\nWifi scanning is always available\n".into()),
            nfc: Some("mState=off\nmAlwaysOnState=off\n".into()),
            location: Some(LOCATION.into()),
            vibrator: Some("VibratorManagerService:\n    vibratorIds = [0]\n".into()),
            sensor_privacy: Some("SENSOR PRIVACY MANAGER STATE (dumpsys sensor_privacy)\n{\n}\n".into()),
            storage: Some("Filesystem 1K-blocks Used Available Use% Mounted on\n/dev/block/dm-1 229186620 172933460 56122088 76% /data/user/0\n".into()),
        }
    }

    fn status(v: &[Capability], id: &str) -> Status {
        v.iter().find(|c| c.id == id).map(|c| c.status).unwrap()
    }

    #[test]
    fn a_real_phone() {
        let v = evaluate(&phone());
        assert_eq!(status(&v, "camera"), Status::Available);
        assert_eq!(status(&v, "fingerprint"), Status::Available);
        assert_eq!(status(&v, "gyroscope"), Status::Available);
        assert_eq!(status(&v, "location"), Status::Available);
        assert_eq!(status(&v, "bluetooth"), Status::Available);
        assert_eq!(status(&v, "vibration"), Status::Available);
        assert_eq!(status(&v, "storage"), Status::Available);
        // absent on this phone, and the reports were read
        assert_eq!(status(&v, "barometer"), Status::Unavailable);
        // present but off
        assert_eq!(status(&v, "wifi"), Status::UserActionRequired);
        assert_eq!(status(&v, "nfc"), Status::UserActionRequired);
    }

    #[test]
    fn unreadable_is_unknown_never_unavailable() {
        let v = evaluate(&Sources::default());
        assert!(v.iter().all(|c| c.status == Status::Unknown), "{v:?}");
        // a sensor with no feature flag and no sensor list
        let mut s = phone();
        s.sensors = None;
        let v = evaluate(&s);
        assert_eq!(status(&v, "rotation_vector"), Status::Unknown);
        assert_eq!(status(&v, "gyroscope"), Status::Available);
        // an error message instead of a feature list
        s.features = Some("Error: could not access the Package Manager".into());
        assert_eq!(status(&evaluate(&s), "camera"), Status::Unknown);
    }

    #[test]
    fn switched_off_and_toggles() {
        assert_eq!(
            parse_on("location", "Location Setting:\n  [u0] false\n"),
            Some(false)
        );
        assert_eq!(
            parse_on("location", "Location Setting:\n  enabled=true\n"),
            Some(true)
        );
        assert_eq!(parse_on("bluetooth", "  State:  OFF\n"), Some(false));
        assert_eq!(parse_on("wifi", "something else"), None);
        let mut s = phone();
        s.sensor_privacy = Some("sensor=MICROPHONE, user 0: enabled=true\n".into());
        let v = evaluate(&s);
        assert_eq!(status(&v, "microphone"), Status::UserActionRequired);
        assert_eq!(status(&v, "camera"), Status::Available);
        // Android 13+ shape (seen on a OnePlus 15): camera blocked
        s.sensor_privacy = Some(
            "{
  users={
    user_id=0
    sensors={
      sensor=2
      toggles={
        toggle_type=1
        state_type=1
      }
"
            .into(),
        );
        let v = evaluate(&s);
        assert_eq!(status(&v, "camera"), Status::UserActionRequired);
        assert_eq!(status(&v, "microphone"), Status::Available);
    }

    #[test]
    fn parsers() {
        assert_eq!(parse_vibrators("vibratorIds = []"), Some(0));
        assert_eq!(parse_vibrators("vibratorIds = [0, 1]"), Some(2));
        assert_eq!(parse_free_kb("h\n/dev/x 100 40 60 40% /data"), Some(60));
        assert!(parse_features("feature:reqGlEsVersion=0x30002").unwrap()[0].starts_with("reqGl"));
    }
}
