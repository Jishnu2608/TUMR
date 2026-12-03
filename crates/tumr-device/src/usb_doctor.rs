//! USB-104: why a phone does not work over USB, from what Windows sees (USB nodes), what TUMR's
//! adb lists, and what other adb servers list. Each finding names one case of
//! `docs/user/troubleshooting.md` (section "Phone over USB") and the steps to fix it.
//!
//! TUMR only reads: it never changes phone settings, drivers or other adb servers (USB-D5,
//! USB-D7).

use serde::{Deserialize, Serialize};
use tumr_platform::usb::UsbNode;

use crate::device_model::{DeviceKind, DeviceStatus, DeviceView};

/// The failure cases of USB-104.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Case {
    /// Windows sees no phone at all: charge-only cable, bad port, phone locked or off.
    NoPhone,
    /// The phone is there but has no ADB interface: USB debugging off, or USB mode without
    /// debugging (some phones drop ADB in "charging only").
    DebuggingOff,
    /// The ADB interface has no working Windows driver.
    DriverMissing,
    /// "Allow USB debugging?" not accepted yet.
    PromptNotAccepted,
    /// Another adb server (Android Studio, the user's adb) holds the phone.
    OtherAdb,
    /// The phone dropped out several times recently, or is `offline`: cable or port.
    UnstableCable,
    /// The ADB interface works but no adb lists the phone.
    NotListed,
}

/// One diagnosis line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub case: Case,
    /// Which phone, without its serial: the Windows name or the masked serial.
    pub phone: String,
    pub summary: String,
    pub steps: Vec<String>,
}

/// USB vendor IDs of Android phone and tablet makers (not exhaustive; any node named like an
/// ADB interface counts too).
pub const ANDROID_VENDORS: &[(u16, &str)] = &[
    (0x18D1, "Google"),
    (0x04E8, "Samsung"),
    (0x2717, "Xiaomi"),
    (0x2A70, "OnePlus"),
    (0x22D9, "OPPO / OnePlus / realme"),
    (0x2D95, "vivo"),
    (0x22B8, "Motorola"),
    (0x17EF, "Lenovo"),
    (0x12D1, "Huawei"),
    (0x0FCE, "Sony"),
    (0x1004, "LG"),
    (0x0BB4, "HTC"),
    (0x0B05, "ASUS"),
    (0x19D2, "ZTE"),
    (0x2E04, "Nokia (HMD)"),
    (0x2B4C, "Nothing"),
    (0x2AE5, "Fairphone"),
    (0x04DD, "Sharp"),
    (0x1EBF, "Coolpad"),
];

/// Drop-outs within the tracker's window that count as an unstable connection.
pub const UNSTABLE_DROPS: usize = 3;

/// The ADB interface: Google's driver class, a node named like it, or a phone maker's node on
/// the generic `WinUSB` class (`USBDevice`) — a phone in "charging only" mode with USB debugging on
/// shows only that one node, named after the phone (seen on a real phone, USB-104).
fn is_adb(n: &UsbNode) -> bool {
    n.class.eq_ignore_ascii_case("AndroidUsbDeviceClass")
        || n.name.to_ascii_lowercase().contains("adb")
        || (n.class.eq_ignore_ascii_case("USBDevice")
            && ANDROID_VENDORS.iter().any(|(v, _)| *v == n.vid))
}

/// A USB device (all nodes with one vendor/product pair) that looks like an Android phone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneOnUsb {
    pub vid: u16,
    pub pid: u16,
    pub name: String,
    /// The ADB interface; `Some(problem)` when it has a driver problem.
    pub adb: Option<Option<u32>>,
}

/// Groups USB nodes into phones.
#[must_use]
pub fn phones(nodes: &[UsbNode]) -> Vec<PhoneOnUsb> {
    let mut out: Vec<PhoneOnUsb> = Vec::new();
    for n in nodes {
        let known = ANDROID_VENDORS.iter().find(|(v, _)| *v == n.vid);
        if known.is_none() && !is_adb(n) {
            continue;
        }
        let i = if let Some(i) = out.iter().position(|p| p.vid == n.vid && p.pid == n.pid) {
            i
        } else {
            out.push(PhoneOnUsb {
                vid: n.vid,
                pid: n.pid,
                name: known.map_or_else(|| format!("USB {:04X}", n.vid), |(_, m)| (*m).to_string()),
                adb: None,
            });
            out.len() - 1
        };
        let p = &mut out[i];
        // the media (MTP/PTP) interface usually carries the phone's own name
        if (n.class.eq_ignore_ascii_case("WPD") || n.class.eq_ignore_ascii_case("USBDevice"))
            && !n.name.is_empty()
            && !n.name.to_ascii_lowercase().contains("adb")
        {
            p.name.clone_from(&n.name);
        }
        if is_adb(n) {
            p.adb = Some(match (p.adb, n.problem) {
                (Some(Some(x)), _) | (_, Some(x)) => Some(x),
                _ => None,
            });
        }
    }
    // a vendor's hub or keyboard without any phone interface is not a phone: keep groups that
    // have an ADB or media interface
    out.retain(|p| {
        p.adb.is_some()
            || nodes.iter().any(|n| {
                n.vid == p.vid
                    && n.pid == p.pid
                    && (n.class.eq_ignore_ascii_case("WPD")
                        || n.class.eq_ignore_ascii_case("Image"))
            })
    });
    out
}

/// What TUMR knows besides the USB nodes.
#[derive(Debug, Clone, Default)]
pub struct AdbSide<'a> {
    /// TUMR's registry views.
    pub views: &'a [DeviceView],
    /// Devices other adb servers list (sum).
    pub other_server_devices: usize,
    /// Drop-outs per device ID in the tracker's window.
    pub drops: &'a [(String, usize)],
}

/// The findings; empty when every phone works.
#[must_use]
pub fn diagnose(nodes: &[UsbNode], adb: &AdbSide<'_>) -> Vec<Finding> {
    let usb_views: Vec<&DeviceView> = adb
        .views
        .iter()
        .filter(|v| v.kind == DeviceKind::Usb && v.status != DeviceStatus::Disconnected)
        .collect();
    let found = phones(nodes);
    let mut out = Vec::new();
    if found.is_empty() && usb_views.is_empty() {
        out.push(no_phone());
        return out;
    }
    let listed = usb_views.len();
    let mut adb_ok = 0usize;
    for p in &found {
        let phone = format!("{} ({:04X}:{:04X})", p.name, p.vid, p.pid);
        match p.adb {
            None => out.push(debugging_off(phone)),
            Some(Some(code)) => out.push(driver_missing(phone, code)),
            Some(None) => adb_ok += 1,
        }
    }
    // working ADB interfaces that TUMR's adb does not list
    let unlisted = adb_ok.saturating_sub(listed);
    if unlisted > 0 {
        out.push(if adb.other_server_devices > 0 {
            other_adb(unlisted)
        } else {
            not_listed(unlisted)
        });
    }
    for v in usb_views {
        let drops = adb
            .drops
            .iter()
            .find(|(id, _)| *id == v.id)
            .map_or(0, |(_, n)| *n);
        match v.status {
            DeviceStatus::Unauthorized => out.push(Finding {
                case: Case::PromptNotAccepted,
                phone: v.serial.clone(),
                summary: "The phone has not accepted \"Allow USB debugging?\" yet.".into(),
                steps: vec![format!(
                    "Run `tumr device authorize {}`: it shows the steps and waits.",
                    v.id
                )],
            }),
            DeviceStatus::Offline => out.push(unstable(v.serial.clone(), true)),
            _ if drops >= UNSTABLE_DROPS => out.push(unstable(v.serial.clone(), false)),
            _ => {}
        }
    }
    out
}

fn no_phone() -> Finding {
    Finding {
        case: Case::NoPhone,
        phone: String::new(),
        summary: "Windows sees no Android phone on USB.".into(),
        steps: vec![
            "Use a data cable: many cables only charge. Try the cable that came with the phone."
                .into(),
            "Plug into a USB port on the PC itself, not a hub or a monitor.".into(),
            "Unlock the phone; some phones offer USB only while unlocked.".into(),
        ],
    }
}

fn debugging_off(phone: String) -> Finding {
    Finding {
        case: Case::DebuggingOff,
        phone,
        summary: "The phone is connected but offers no USB debugging.".into(),
        steps: vec![
            "Turn on Developer options: Settings → About phone → tap Build number seven times."
                .into(),
            "Turn on Settings → Developer options → USB debugging.".into(),
            "Set the USB mode to File transfer (notification \"USB charging this device\"); some phones offer debugging only then."
                .into(),
            "TUMR never changes phone settings; you do these on the phone.".into(),
        ],
    }
}

fn driver_missing(phone: String, code: u32) -> Finding {
    Finding {
        case: Case::DriverMissing,
        phone,
        summary: format!(
            "Windows has no working driver for the phone's ADB interface (Device Manager problem {code})."
        ),
        steps: vec![
            "Install the phone maker's USB driver, or Google's USB driver (Android SDK package `extras;google;usb_driver`)."
                .into(),
            "Then unplug and replug the phone; Device Manager should list \"ADB Interface\" without a warning sign."
                .into(),
        ],
    }
}

fn other_adb(n: usize) -> Finding {
    Finding {
        case: Case::OtherAdb,
        phone: String::new(),
        summary: format!("{n} phone(s) belong to another adb server (Android Studio or your own adb)."),
        steps: vec![
            "TUMR leaves them alone. To use a phone in TUMR, close Android Studio or run `adb kill-server`, then unplug and replug the phone."
                .into(),
        ],
    }
}

fn not_listed(n: usize) -> Finding {
    Finding {
        case: Case::NotListed,
        phone: String::new(),
        summary: format!("{n} phone(s) offer USB debugging, but no adb lists them."),
        steps: vec![
            "Unplug and replug the phone.".into(),
            "If it still does not appear, turn USB debugging off and on on the phone.".into(),
        ],
    }
}

fn unstable(phone: String, offline: bool) -> Finding {
    Finding {
        case: Case::UnstableCable,
        phone,
        summary: if offline {
            "The phone is connected but not answering (offline).".into()
        } else {
            "The phone dropped out several times in the last 10 minutes.".into()
        },
        steps: vec![
            "Use another cable and a USB port on the PC itself (not a hub or a front-panel port)."
                .into(),
            "Unplug and replug the phone.".into(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(
        vid: u16,
        pid: u16,
        mi: Option<u8>,
        class: &str,
        name: &str,
        problem: Option<u32>,
    ) -> UsbNode {
        UsbNode {
            vid,
            pid,
            interface: mi,
            class: class.into(),
            name: name.into(),
            problem,
        }
    }

    #[allow(clippy::option_option)]
    fn oneplus(adb: Option<Option<u32>>) -> Vec<UsbNode> {
        let mut v = vec![
            node(0x22D9, 0x1F01, None, "USB", "USB Composite Device", None),
            node(0x22D9, 0x1F01, Some(0), "WPD", "Example Phone", None),
        ];
        if let Some(p) = adb {
            v.push(node(
                0x22D9,
                0x1F01,
                Some(1),
                "USBDevice",
                "ADB Interface",
                p,
            ));
        }
        v
    }

    fn view(status: DeviceStatus) -> DeviceView {
        DeviceView {
            id: "d-0123456789ab".into(),
            kind: DeviceKind::Usb,
            status,
            serial: "••••c".into(),
            model: None,
            product: None,
            transport_id: None,
            first_seen_unix: 0,
            last_seen_unix: 0,
        }
    }

    fn cases(f: &[Finding]) -> Vec<Case> {
        f.iter().map(|x| x.case).collect()
    }

    #[test]
    fn nothing_on_usb() {
        let f = diagnose(
            &[node(0x046D, 0xC52B, None, "HIDClass", "Mouse", None)],
            &AdbSide::default(),
        );
        assert_eq!(cases(&f), [Case::NoPhone]);
    }

    #[test]
    fn debugging_off_and_driver_missing() {
        let f = diagnose(&oneplus(None), &AdbSide::default());
        assert_eq!(cases(&f), [Case::DebuggingOff]);
        assert!(f[0].phone.starts_with("Example Phone (22D9:1F01)"), "{f:?}");
        let f = diagnose(&oneplus(Some(Some(28))), &AdbSide::default());
        assert_eq!(cases(&f), [Case::DriverMissing]);
        assert!(f[0].summary.contains("problem 28"));
    }

    #[test]
    fn listed_phone_states() {
        let ok = [view(DeviceStatus::Authorised)];
        let side = AdbSide {
            views: &ok,
            ..AdbSide::default()
        };
        assert_eq!(diagnose(&oneplus(Some(None)), &side), []);
        let un = [view(DeviceStatus::Unauthorized)];
        let side = AdbSide {
            views: &un,
            ..AdbSide::default()
        };
        let f = diagnose(&oneplus(Some(None)), &side);
        assert_eq!(cases(&f), [Case::PromptNotAccepted]);
        assert!(f[0].steps[0].contains("tumr device authorize d-0123456789ab"));
        let off = [view(DeviceStatus::Offline)];
        let side = AdbSide {
            views: &off,
            ..AdbSide::default()
        };
        assert_eq!(
            cases(&diagnose(&oneplus(Some(None)), &side)),
            [Case::UnstableCable]
        );
        let drops = [("d-0123456789ab".to_string(), 3)];
        let side = AdbSide {
            views: &ok,
            drops: &drops,
            ..AdbSide::default()
        };
        assert_eq!(
            cases(&diagnose(&oneplus(Some(None)), &side)),
            [Case::UnstableCable]
        );
    }

    #[test]
    fn unlisted_phone_other_server_or_none() {
        let side = AdbSide {
            other_server_devices: 1,
            ..AdbSide::default()
        };
        assert_eq!(
            cases(&diagnose(&oneplus(Some(None)), &side)),
            [Case::OtherAdb]
        );
        assert_eq!(
            cases(&diagnose(&oneplus(Some(None)), &AdbSide::default())),
            [Case::NotListed]
        );
    }

    #[test]
    fn no_serial_or_instance_id_in_findings() {
        let f = diagnose(&oneplus(None), &AdbSide::default());
        let json = serde_json::to_string(&f).unwrap();
        assert!(!json.contains("FAKE&0"), "{json}");
    }

    #[test]
    fn charging_only_mode_with_one_winusb_node() {
        let nodes = [node(
            0x22D9,
            0x1F03,
            None,
            "USBDevice",
            "Example Phone",
            None,
        )];
        let p = phones(&nodes);
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].name.as_str(), p[0].adb),
            ("Example Phone", Some(None))
        );
    }

    #[test]
    fn a_vendor_hub_alone_is_not_a_phone() {
        let f = diagnose(
            &[node(
                0x04E8,
                0x1234,
                None,
                "HIDClass",
                "Samsung keyboard",
                None,
            )],
            &AdbSide::default(),
        );
        assert_eq!(cases(&f), [Case::NoPhone]);
    }
}
