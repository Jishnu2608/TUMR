//! USB-101: the typed device model and the device registry.
//!
//! `adb::Device` stays the raw adb answer. This module turns it into what the rest of TUMR uses:
//! a [`DeviceKind`] (emulator, USB phone, network phone), a [`DeviceStatus`], an opaque device ID
//! and a masked serial (USB-D10: the full serial of a phone never leaves the Runtime Core).
//!
//! Evidence (USB-002, Xiaomi 12 Pro on Windows): `adb devices -l` did **not** report the `usb:`
//! key, so the kind is decided from the serial's form, with `usb:` only as extra evidence.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::adb::Device;

/// How a device is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceKind {
    /// An Android Emulator (`emulator-<port>`).
    Emulator,
    /// A phone or tablet on a USB cable.
    Usb,
    /// A phone reached over the network (`host:port`, or an mDNS `adb-…._adb-tls-connect._tcp`
    /// name). Wireless debugging is [FUTURE]; such devices are listed, not used.
    Network,
}

/// What TUMR can do with a device now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status", content = "detail")]
pub enum DeviceStatus {
    /// adb `device`: authorised and online.
    Authorised,
    /// adb `authorizing`: the phone is checking the key.
    Authorizing,
    /// adb `unauthorized`: the "Allow USB debugging?" prompt has not been accepted.
    Unauthorized,
    /// adb `offline`: connected but not answering.
    Offline,
    /// adb `detached` (libusb backend): TUMR's server let go of the USB device (USB-D12a).
    Detached,
    /// Seen before, not listed any more (unplugged, rebooting, taken by another server).
    Disconnected,
    /// Bootloader, recovery, sideload, rescue, `no permissions` or an unknown state.
    Unsupported(String),
}

impl DeviceStatus {
    /// From adb's state word.
    #[must_use]
    pub fn from_adb(state: &str) -> Self {
        match state {
            "device" => Self::Authorised,
            "authorizing" => Self::Authorizing,
            "unauthorized" => Self::Unauthorized,
            "offline" => Self::Offline,
            "detached" => Self::Detached,
            other => Self::Unsupported(other.to_string()),
        }
    }

    /// Ready for app work.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        *self == Self::Authorised
    }
}

/// The kind of a device from its serial (and the `usb:` key when adb gives it).
#[must_use]
pub fn kind_of(serial: &str, usb_path: Option<&str>) -> DeviceKind {
    if serial.starts_with("emulator-") {
        return DeviceKind::Emulator;
    }
    if usb_path.is_some() {
        return DeviceKind::Usb;
    }
    let mdns = serial.starts_with("adb-") && serial.contains("._adb-tls-");
    let host_port = serial
        .rsplit_once(':')
        .is_some_and(|(host, port)| !host.is_empty() && port.parse::<u16>().is_ok());
    if mdns || host_port {
        DeviceKind::Network
    } else {
        DeviceKind::Usb
    }
}

/// USB-D10: a phone's serial for display — at most a tenth of it, at least one character, from the end (`••••c`; owner 2026-12-03: 90 % masked). Emulator
/// serials are TUMR's own names (`emulator-5554`) and are shown as they are.
#[must_use]
pub fn mask(serial: &str, kind: DeviceKind) -> String {
    if kind == DeviceKind::Emulator {
        return serial.to_string();
    }
    let chars: Vec<char> = serial.chars().collect();
    let shown = (chars.len() / 10).max(1).min(chars.len());
    let tail: String = chars[chars.len() - shown..].iter().collect();
    format!("••••{tail}")
}

/// USB-D10: the opaque device ID used outside the Core: `d-` + 12 hex characters of
/// SHA-256(salt ‖ serial). Stable for one TUMR home (the salt is per installation), and does not
/// reveal the serial.
#[must_use]
pub fn device_id(salt: &[u8], serial: &str) -> String {
    let mut h = Sha256::new();
    h.update(salt);
    h.update(b"\0");
    h.update(serial.as_bytes());
    let d = h.finalize();
    let mut out = String::from("d-");
    for b in d.iter().take(6) {
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// One device as TUMR shows it (no full serial for phones).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceView {
    pub id: String,
    pub kind: DeviceKind,
    #[serde(flatten)]
    pub status: DeviceStatus,
    /// Masked for phones, plain for emulators.
    pub serial: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub product: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transport_id: Option<u64>,
    pub first_seen_unix: u64,
    pub last_seen_unix: u64,
}

#[derive(Debug, Clone)]
struct Entry {
    serial: String,
    view: DeviceView,
}

/// Disconnected devices are forgotten after this long without being seen again.
pub const FORGET_AFTER_SECS: u64 = 600;

/// Every device seen since the Core started, with its current status. A change of status, a new
/// device, a disconnect or a changed model/product/transport increments [`Registry::changes`]
/// (the counter `device.wait` uses, USB-D8).
#[derive(Debug, Clone, Default)]
pub struct Registry {
    salt: Vec<u8>,
    entries: BTreeMap<String, Entry>,
    changes: u64,
}

impl Registry {
    #[must_use]
    pub fn new(salt: Vec<u8>) -> Self {
        Self {
            salt,
            ..Self::default()
        }
    }

    /// Applies adb's current list; returns whether anything changed.
    pub fn update(&mut self, devices: &[Device], now_unix: u64) -> bool {
        let mut changed = false;
        let mut present = std::collections::BTreeSet::new();
        for d in devices {
            let kind = kind_of(&d.serial, d.usb.as_deref());
            let id = device_id(&self.salt, &d.serial);
            present.insert(id.clone());
            let status = DeviceStatus::from_adb(&d.state);
            if let Some(e) = self.entries.get_mut(&id) {
                let v = &mut e.view;
                if v.status != status
                    || v.model != d.model
                    || v.product != d.product
                    || v.transport_id != d.transport_id
                {
                    v.status = status;
                    v.model.clone_from(&d.model);
                    v.product.clone_from(&d.product);
                    v.transport_id = d.transport_id;
                    changed = true;
                }
                v.last_seen_unix = now_unix;
            } else {
                self.entries.insert(
                    id.clone(),
                    Entry {
                        serial: d.serial.clone(),
                        view: DeviceView {
                            id,
                            kind,
                            status,
                            serial: mask(&d.serial, kind),
                            model: d.model.clone(),
                            product: d.product.clone(),
                            transport_id: d.transport_id,
                            first_seen_unix: now_unix,
                            last_seen_unix: now_unix,
                        },
                    },
                );
                changed = true;
            }
        }
        for (id, e) in &mut self.entries {
            if !present.contains(id) && e.view.status != DeviceStatus::Disconnected {
                e.view.status = DeviceStatus::Disconnected;
                e.view.transport_id = None;
                changed = true;
            }
        }
        let before = self.entries.len();
        self.entries.retain(|_, e| {
            e.view.status != DeviceStatus::Disconnected
                || now_unix.saturating_sub(e.view.last_seen_unix) < FORGET_AFTER_SECS
        });
        changed |= self.entries.len() != before;
        if changed {
            self.changes += 1;
        }
        changed
    }

    #[must_use]
    pub fn changes(&self) -> u64 {
        self.changes
    }

    /// All devices, emulators first, then by ID.
    #[must_use]
    pub fn views(&self) -> Vec<DeviceView> {
        let mut v: Vec<DeviceView> = self.entries.values().map(|e| e.view.clone()).collect();
        v.sort_by(|a, b| {
            (a.kind != DeviceKind::Emulator, &a.id).cmp(&(b.kind != DeviceKind::Emulator, &b.id))
        });
        v
    }

    /// The full serial for an ID (Core-internal use only: adb needs it).
    #[must_use]
    pub fn serial_of(&self, id: &str) -> Option<&str> {
        self.entries.get(id).map(|e| e.serial.as_str())
    }

    /// USB-701 / USB-D10: `(serial, id)` of every USB phone, to mask serials in text that came from
    /// adb (error messages quote the serial). Emulator names are not secret and stay.
    #[must_use]
    pub fn phone_serials(&self) -> Vec<(String, String)> {
        self.entries
            .iter()
            .filter(|(_, e)| e.view.kind != DeviceKind::Emulator && e.serial.len() >= 4)
            .map(|(id, e)| (e.serial.clone(), id.clone()))
            .collect()
    }

    /// The ID of a serial (also for devices not seen yet).
    #[must_use]
    pub fn id_of(&self, serial: &str) -> String {
        device_id(&self.salt, serial)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dev(serial: &str, state: &str) -> Device {
        Device {
            serial: serial.into(),
            state: state.into(),
            product: Some("zeus_in".into()),
            model: Some("2201122G".into()),
            device: Some("zeus".into()),
            transport_id: Some(1),
            usb: None,
        }
    }

    #[test]
    fn kinds() {
        assert_eq!(kind_of("emulator-5554", None), DeviceKind::Emulator);
        // USB-002: a Xiaomi on Windows had no `usb:` key
        assert_eq!(kind_of("a1b2c3d4", None), DeviceKind::Usb);
        assert_eq!(kind_of("a1b2c3d4", Some("1-1")), DeviceKind::Usb);
        assert_eq!(kind_of("192.168.1.20:5555", None), DeviceKind::Network);
        assert_eq!(kind_of("[fe80::1]:37099", None), DeviceKind::Network);
        assert_eq!(
            kind_of("adb-a1b2c3d4-XyZ._adb-tls-connect._tcp", None),
            DeviceKind::Network
        );
    }

    #[test]
    fn statuses() {
        assert_eq!(DeviceStatus::from_adb("device"), DeviceStatus::Authorised);
        assert_eq!(
            DeviceStatus::from_adb("unauthorized"),
            DeviceStatus::Unauthorized
        );
        assert_eq!(
            DeviceStatus::from_adb("authorizing"),
            DeviceStatus::Authorizing
        );
        assert_eq!(DeviceStatus::from_adb("offline"), DeviceStatus::Offline);
        assert_eq!(DeviceStatus::from_adb("detached"), DeviceStatus::Detached);
        assert_eq!(
            DeviceStatus::from_adb("recovery"),
            DeviceStatus::Unsupported("recovery".into())
        );
        assert!(DeviceStatus::Authorised.is_ready() && !DeviceStatus::Unauthorized.is_ready());
    }

    #[test]
    fn masking_and_ids() {
        assert_eq!(mask("1234ABCD4f2c", DeviceKind::Usb), "••••c");
        assert_eq!(
            mask("ABCDEFGHIJKLMNOPQRST", DeviceKind::Usb),
            "••••ST",
            "10 % of 20"
        );
        assert_eq!(mask("ab", DeviceKind::Usb), "••••b");
        assert_eq!(mask("", DeviceKind::Usb), "••••");
        assert_eq!(mask("emulator-5554", DeviceKind::Emulator), "emulator-5554");
        let a = device_id(b"salt-1", "1234ABCD4f2c");
        assert!(a.starts_with("d-") && a.len() == 14, "{a}");
        assert_eq!(a, device_id(b"salt-1", "1234ABCD4f2c"), "stable");
        assert_ne!(a, device_id(b"salt-2", "1234ABCD4f2c"), "per installation");
        assert!(!a.contains("4f2c"), "does not reveal the serial");
    }

    #[test]
    fn registry_tracks_authorisation_disconnect_and_forgetting() {
        let mut r = Registry::new(b"s".to_vec());
        assert!(r.update(&[dev("SER14f2c", "unauthorized")], 100));
        let id = r.id_of("SER14f2c");
        assert_eq!(r.views()[0].status, DeviceStatus::Unauthorized);
        assert_eq!(r.views()[0].serial, "••••c");
        assert!(
            !r.update(&[dev("SER14f2c", "unauthorized")], 101),
            "no change, no count"
        );
        assert!(r.update(&[dev("SER14f2c", "device")], 102));
        assert_eq!(r.views()[0].status, DeviceStatus::Authorised);
        assert_eq!(r.serial_of(&id), Some("SER14f2c"));
        assert!(r.update(&[], 103), "unplugged");
        assert_eq!(r.views()[0].status, DeviceStatus::Disconnected);
        assert!(!r.update(&[], 104));
        assert!(r.update(&[dev("SER14f2c", "device")], 105), "back");
        assert_eq!(r.views()[0].first_seen_unix, 100, "same device, same entry");
        r.update(&[], 106);
        assert!(r.update(&[], 106 + FORGET_AFTER_SECS), "forgotten");
        assert_eq!(r.views().len(), 0);
        assert_eq!(
            r.changes(),
            6,
            "new, authorised, unplugged, back, unplugged, forgotten"
        );
    }

    #[test]
    fn json_never_carries_the_full_serial() {
        let mut r = Registry::new(b"s".to_vec());
        r.update(&[dev("SERIAL-SECRET-4f2c", "device")], 1);
        let j = serde_json::to_string(&r.views()).unwrap();
        assert!(!j.contains("SERIAL-SECRET"), "{j}");
        assert!(
            j.contains("\"status\":\"authorised\"") && j.contains("\"kind\":\"usb\""),
            "{j}"
        );
    }

    #[test]
    fn emulators_are_listed_first() {
        let mut r = Registry::new(b"s".to_vec());
        r.update(&[dev("zzzz", "device"), dev("emulator-5554", "device")], 1);
        assert_eq!(r.views()[0].kind, DeviceKind::Emulator);
    }
}
