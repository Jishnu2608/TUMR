//! USB-102: details of a phone or emulator (model, Android version, ABI, screen, battery,
//! storage), read with one `adb shell` call and parsed here.
//!
//! The phone's serial never appears in [`DeviceInfo`]; callers show the opaque ID and the masked
//! serial from [`crate::device_model`] (USB-D10).

use serde::{Deserialize, Serialize};

use crate::adb::{self, AdbError};

/// The shell script `read` runs: `getprop` values, then sections marked `@@<name>`.
pub const SCRIPT: &str = "for p in ro.product.manufacturer ro.product.model ro.product.marketname \
ro.build.version.release ro.build.version.sdk ro.product.cpu.abi; do echo \"$p=$(getprop $p)\"; done; \
echo @@wm; wm size; wm density; echo @@battery; dumpsys battery; echo @@df; df /data";

/// What TUMR knows about a device. Every field is optional: a phone that refuses or changes one
/// command still gives the rest.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manufacturer: Option<String>,
    /// Model code (`ro.product.model`, e.g. `CPH2745`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Marketing name when the phone has one (`ro.product.marketname`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market_name: Option<String>,
    /// Android version as shown in Settings (`15`, `17`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub android: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub api: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub abi: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen: Option<Screen>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery: Option<Battery>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
}

/// Screen size in pixels and density in dpi: what apps get (`width`, `height`, `density`, the
/// user's display setting applied) and the panel's own values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub density: u32,
    pub physical_width: u32,
    pub physical_height: u32,
    pub physical_density: u32,
}

/// Battery level and power state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Battery {
    /// 0–100.
    pub level: u8,
    /// `charging`, `discharging`, `not_charging`, `full` or `unknown`.
    pub status: String,
    /// `ac`, `usb`, `wireless`, `dock`, or `None` when on battery.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub powered_by: Option<String>,
}

/// The app data partition (`/data`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Storage {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

/// Reads the details of `serial` from the adb server on `port`.
///
/// # Errors
/// Fails only when adb itself fails; missing values are `None`.
pub fn read(port: u16, serial: &str) -> Result<DeviceInfo, AdbError> {
    adb::shell(port, serial, SCRIPT).map(|t| parse(&t))
}

/// Parses the output of [`SCRIPT`].
#[must_use]
pub fn parse(text: &str) -> DeviceInfo {
    let text = text.replace('\r', "");
    let mut sections = text.split("@@");
    let props = sections.next().unwrap_or_default();
    let mut info = DeviceInfo::default();
    for line in props.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        let v = (!v.is_empty()).then(|| v.to_string());
        match k.trim() {
            "ro.product.manufacturer" => info.manufacturer = v,
            "ro.product.model" => info.model = v,
            "ro.product.marketname" => info.market_name = v,
            "ro.build.version.release" => info.android = v,
            "ro.build.version.sdk" => info.api = v.and_then(|s| s.parse().ok()),
            "ro.product.cpu.abi" => info.abi = v,
            _ => {}
        }
    }
    for s in sections {
        let (name, body) = s.split_once('\n').unwrap_or((s, ""));
        match name.trim() {
            "wm" => info.screen = parse_wm(body),
            "battery" => info.battery = parse_battery(body),
            "df" => info.storage = parse_df(body),
            _ => {}
        }
    }
    info
}

fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    line.trim().strip_prefix(key).map(str::trim)
}

fn size(v: &str) -> Option<(u32, u32)> {
    let (w, h) = v.split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// `wm size` + `wm density`: `Physical size: WxH`, optional `Override size: WxH`, the same for
/// density.
fn parse_wm(body: &str) -> Option<Screen> {
    let (mut phys, mut over, mut pd, mut od) = (None, None, None, None);
    for l in body.lines() {
        if let Some(v) = after(l, "Physical size:") {
            phys = size(v);
        } else if let Some(v) = after(l, "Override size:") {
            over = size(v);
        } else if let Some(v) = after(l, "Physical density:") {
            pd = v.parse().ok();
        } else if let Some(v) = after(l, "Override density:") {
            od = v.parse().ok();
        }
    }
    let (pw, ph) = phys?;
    let physical_density = pd?;
    let (width, height) = over.unwrap_or((pw, ph));
    Some(Screen {
        width,
        height,
        density: od.unwrap_or(physical_density),
        physical_width: pw,
        physical_height: ph,
        physical_density,
    })
}

/// `dumpsys battery`: uses the standard `Current Battery Service state:` block (makers such as
/// `OnePlus` print their own block first with other keys).
fn parse_battery(body: &str) -> Option<Battery> {
    let block = body
        .split("Current Battery Service state:")
        .nth(1)
        .unwrap_or(body);
    let (mut level, mut scale, mut status, mut powered) = (None, 100u32, None, None);
    for l in block.lines() {
        let Some((k, v)) = l.trim().split_once(':') else {
            continue;
        };
        let v = v.trim();
        match k {
            "level" => level = v.parse::<u32>().ok(),
            "scale" => scale = v.parse().ok().filter(|s| *s > 0).unwrap_or(100),
            "status" => status = v.parse::<u32>().ok(),
            "AC powered" if v == "true" => powered = powered.or(Some("ac")),
            "USB powered" if v == "true" => powered = powered.or(Some("usb")),
            "Wireless powered" if v == "true" => powered = powered.or(Some("wireless")),
            "Dock powered" if v == "true" => powered = powered.or(Some("dock")),
            _ => {}
        }
    }
    let level = u8::try_from((level? * 100 / scale).min(100)).unwrap_or(100);
    // BatteryManager.BATTERY_STATUS_*
    let status = match status {
        Some(2) => "charging",
        Some(3) => "discharging",
        Some(4) => "not_charging",
        Some(5) => "full",
        _ => "unknown",
    };
    Some(Battery {
        level,
        status: status.into(),
        powered_by: powered.map(Into::into),
    })
}

/// `df /data`: the first data row; sizes in 1K blocks (toybox default).
fn parse_df(body: &str) -> Option<Storage> {
    let mut lines = body.lines().filter(|l| !l.trim().is_empty());
    let header = lines.next()?;
    let kb = header.contains("1K-blocks");
    let row: Vec<&str> = lines.next()?.split_whitespace().collect();
    let total: u64 = row.get(1)?.parse().ok()?;
    let free: u64 = row.get(3)?.parse().ok()?;
    let unit = if kb { 1024 } else { 512 };
    Some(Storage {
        total_bytes: total * unit,
        free_bytes: free * unit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONEPLUS: &str = include_str!("../tests/fixtures/device_info_oneplus15.txt");
    // Reconstructed in the standard AOSP output format from the values recorded in USB-002
    // (docs/usb/USB_DEVICE_BASELINE_USB002.md); replace with a real capture when the phone is
    // connected again.
    const XIAOMI: &str = include_str!("../tests/fixtures/device_info_xiaomi12pro.txt");

    #[test]
    fn oneplus_15() {
        let i = parse(ONEPLUS);
        assert_eq!(i.manufacturer.as_deref(), Some("OnePlus"));
        assert_eq!(i.model.as_deref(), Some("CPH2745"));
        assert_eq!(i.market_name, None, "empty getprop → None");
        assert_eq!(i.android.as_deref(), Some("17"));
        assert_eq!(i.api, Some(37));
        assert_eq!(i.abi.as_deref(), Some("arm64-v8a"));
        assert_eq!(
            i.screen,
            Some(Screen {
                width: 1272,
                height: 2772,
                density: 476,
                physical_width: 1272,
                physical_height: 2772,
                physical_density: 560,
            })
        );
        let b = i.battery.unwrap();
        assert_eq!(
            (b.level, b.status.as_str(), b.powered_by.as_deref()),
            (95, "charging", Some("usb")),
            "the OPLUS block before the standard one is skipped"
        );
        let s = i.storage.unwrap();
        assert_eq!(s.total_bytes, 229_186_620 * 1024);
        assert_eq!(s.free_bytes, 56_879_176 * 1024);
    }

    #[test]
    fn xiaomi_12_pro_with_display_override() {
        let i = parse(XIAOMI);
        assert_eq!(i.market_name.as_deref(), Some("Xiaomi 12 Pro"));
        assert_eq!(i.api, Some(35));
        let sc = i.screen.unwrap();
        assert_eq!((sc.width, sc.height, sc.density), (1080, 2400, 420));
        assert_eq!(
            (sc.physical_width, sc.physical_height, sc.physical_density),
            (1440, 3200, 560)
        );
        let b = i.battery.unwrap();
        assert_eq!((b.level, b.powered_by.as_deref()), (47, Some("ac")));
        assert!(i.storage.unwrap().free_bytes > 100 * 1024 * 1024 * 1024);
    }

    #[test]
    fn missing_or_refused_parts_stay_none() {
        let i = parse("ro.product.model=Pixel\n@@wm\nError: permission denied\n@@battery\n@@df\ndf: /data: Permission denied\n");
        assert_eq!(i.model.as_deref(), Some("Pixel"));
        assert_eq!((i.screen, i.battery, i.storage), (None, None, None));
        assert_eq!(parse(""), DeviceInfo::default());
    }

    #[test]
    fn battery_on_battery_power_and_scale() {
        let b = parse_battery(
            "  AC powered: false\n  USB powered: false\n  status: 3\n  level: 30\n  scale: 50\n",
        )
        .unwrap();
        assert_eq!(
            (b.level, b.status.as_str(), b.powered_by),
            (60, "discharging", None)
        );
    }

    #[test]
    fn script_reads_all_sections() {
        for s in [
            "@@wm",
            "@@battery",
            "@@df",
            "getprop",
            "wm density",
            "df /data",
        ] {
            assert!(SCRIPT.contains(s), "{s}");
        }
        // read-only commands only (USB-D5: no `pm grant`, no settings changes)
        // tumr-guard: allow — a test that the command is absent
        for bad in ["pm ", "settings put", "setprop", "input "] {
            assert!(!SCRIPT.contains(bad), "{bad}");
        }
    }
}
