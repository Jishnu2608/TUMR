//! DEV-001: device tracking. A background thread keeps a `host:track-devices-l` connection to
//! the product's adb server and updates the device list; if the connection drops (server
//! killed, adb crashed) it restarts the server and reconnects.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use crate::adb::{parse_devices, Connection, Device};
use crate::server::AdbServer;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub port: u16,
    pub protocol: Option<u32>,
    /// Tracking connection is up.
    pub connected: bool,
    pub devices: Vec<Device>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
    /// Device-list changes seen so far (for "what changed since" cursors).
    pub changes: u64,
    /// USB-D12a: this adb cannot `detach` (not the libusb backend, or not supported): USB phones
    /// it lists stay held by TUMR's server until replugged.
    #[serde(default)]
    pub detach_unsupported: bool,
    /// USB-D12a: phones TUMR detached so other tools can use them (count since start).
    #[serde(default)]
    pub detached_total: u64,
    /// USB-104: times a USB phone dropped out (gone or `offline`) in the last
    /// [`DROP_WINDOW_SECS`], by full serial. Core-internal: never serialised (USB-D10).
    #[serde(skip)]
    pub usb_drops: Vec<(String, u64)>,
    /// TB-87: times TUMR ended its own adb server because it no longer answered.
    #[serde(default)]
    pub stuck_ended: u64,
    /// TB-105: times TUMR started its server once more because a phone was missing afterwards.
    #[serde(default)]
    pub started_for_phone: u64,
    /// When the server was last ended for one of these two reasons (Unix time).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renewed_unix: Option<u64>,
    /// The phones that were online when the connection to the server broke, and since when.
    /// Core-internal: never serialised (USB-D10).
    #[serde(skip)]
    pub missed: Option<(u64, Vec<String>)>,
    pub updated_unix: u64,
}

/// TB-87: how often the adb server is asked whether it still answers.
const WATCH_EVERY: Duration = Duration::from_secs(10);

/// TB-105: a new server lists a phone within a second or two; after so long it will not.
const PHONE_BACK_SECS: u64 = 10;

/// The phones that a server which is up again should list by now and does not.
fn still_missing(s: &Snapshot, now: u64) -> bool {
    s.connected
        && s.missed.as_ref().is_some_and(|(since, phones)| {
            now.saturating_sub(*since) >= PHONE_BACK_SECS
                && phones
                    .iter()
                    .any(|p| !s.devices.iter().any(|d| d.serial == *p))
        })
}

/// USB-104: how long phone drop-outs are remembered (unstable cable detection).
pub const DROP_WINDOW_SECS: u64 = 600;

/// USB-104: the USB phones that were online in `old` and are gone or `offline` in `new`.
fn dropped<'a>(old: &'a [Device], new: &'a [Device]) -> impl Iterator<Item = &'a str> + 'a {
    old.iter()
        .filter(|d| {
            crate::device_model::kind_of(&d.serial, d.usb.as_deref())
                == crate::device_model::DeviceKind::Usb
                && d.state != "offline"
        })
        .filter(|d| {
            !new.iter()
                .any(|n| n.serial == d.serial && n.state != "offline")
        })
        .map(|d| d.serial.as_str())
}

/// USB-D12a: whether TUMR keeps a USB device (a phone session uses it); others are detached.
pub type KeepUsb = Arc<dyn Fn(&str) -> bool + Send + Sync>;

#[derive(Debug)]
pub struct Tracker {
    state: Arc<Mutex<Snapshot>>,
    stop: Arc<AtomicBool>,
    server: AdbServer,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl Tracker {
    /// Starts the server (if needed) and the tracking thread; detaches every USB device.
    #[must_use]
    pub fn start(server: AdbServer) -> Self {
        Self::start_with(server, Arc::new(|_| false))
    }

    /// Like [`Self::start`], keeping the USB devices `keep` accepts (USB-D12a).
    #[must_use]
    pub fn start_with(server: AdbServer, keep: KeepUsb) -> Self {
        let state = Arc::new(Mutex::new(Snapshot {
            port: server.port,
            ..Snapshot::default()
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp, sv) = (state.clone(), stop.clone(), server.clone());
        std::thread::Builder::new()
            .name("adb-tracker".into())
            .spawn(move || run(&sv, &st, &sp, &keep))
            .ok();
        // TB-87: a stuck server keeps the tracking connection open and just says nothing, so it is
        // asked by itself; ending it ends that connection too, and `run` starts a new one
        let (sp, sv, st) = (stop.clone(), server.clone(), state.clone());
        std::thread::Builder::new()
            .name("adb-watch".into())
            .spawn(move || {
                while !sp.load(Ordering::SeqCst) {
                    std::thread::sleep(WATCH_EVERY);
                    if sp.load(Ordering::SeqCst) {
                        break;
                    }
                    if sv.end_stuck() {
                        update(&st, |s| {
                            s.stuck_ended += 1;
                            s.renewed_unix = Some(now());
                        });
                        continue;
                    }
                    phone_missing(&sv, &st);
                }
            })
            .ok();
        Self {
            state,
            stop,
            server,
        }
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Waits until the first device list arrived (or the timeout passed).
    #[must_use]
    pub fn wait_ready(&self, timeout: Duration) -> Snapshot {
        let start = std::time::Instant::now();
        loop {
            let s = self.snapshot();
            if s.connected || start.elapsed() >= timeout {
                return s;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Stops tracking and the product's adb server.
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.server.stop();
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.server.port
    }
}

/// TB-105: seen 2026-12-27: the new server never listed a phone that Windows still had; one more
/// start did. Once only: the phone may just as well have been unplugged.
fn phone_missing(server: &AdbServer, state: &Mutex<Snapshot>) {
    let mut again = false;
    update(state, |s| {
        let over = s
            .missed
            .as_ref()
            .is_some_and(|(since, _)| now().saturating_sub(*since) >= PHONE_BACK_SECS);
        again = still_missing(s, now());
        if s.connected && over {
            s.missed = None;
        }
        if again {
            s.started_for_phone += 1;
            s.renewed_unix = Some(now());
        }
    });
    if again {
        let _ = server.stop();
    }
}

fn update(state: &Mutex<Snapshot>, f: impl FnOnce(&mut Snapshot)) {
    let mut s = state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(&mut s);
    s.updated_unix = now();
}

/// USB-D12a: `adb -s <serial> detach` for USB devices TUMR does not use. With adb's default backend
/// on Windows this answers "not supported" once; TUMR then stops trying and tells the user to
/// replug (USB-D12 c). The libusb backend, which supports it, was dropped (owner 2026-12-03). Returns whether any device
/// was detached. When this adb cannot detach, it is not tried again (`detach_unsupported`).
fn detach_unused(
    server: &AdbServer,
    state: &Mutex<Snapshot>,
    devices: &[Device],
    keep: &KeepUsb,
) -> bool {
    let mut any = false;
    if state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .detach_unsupported
    {
        return false;
    }
    for d in devices {
        let usb = crate::device_model::kind_of(&d.serial, d.usb.as_deref())
            == crate::device_model::DeviceKind::Usb;
        if !usb || d.state == "detached" || keep(&d.serial) {
            continue;
        }
        let out = std::process::Command::new(&server.adb_exe)
            .args(["-P", &server.port.to_string(), "-s", &d.serial, "detach"])
            .envs(&server.env)
            .stdin(std::process::Stdio::null())
            .output();
        let text = match &out {
            Ok(o) => format!(
                "{}{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&o.stderr)
            ),
            Err(e) => e.to_string(),
        };
        if text.contains("detached") {
            update(state, |s| s.detached_total += 1);
            any = true;
        } else if text.contains("not supported") {
            update(state, |s| s.detach_unsupported = true);
            return any;
        }
    }
    any
}

fn run(server: &AdbServer, state: &Mutex<Snapshot>, stop: &AtomicBool, keep: &KeepUsb) {
    let mut backoff = Duration::from_millis(250);
    while !stop.load(Ordering::SeqCst) {
        let result = (|| -> Result<(), String> {
            let protocol = server.ensure_running()?;
            update(state, |s| s.protocol = Some(protocol));
            let mut c =
                Connection::open(server.port, Duration::from_secs(3)).map_err(|e| e.to_string())?;
            c.request("host:track-devices-l")
                .map_err(|e| e.to_string())?;
            c.wait_forever().map_err(|e| e.to_string())?;
            // `connected` is set with the first device list below, so `wait_ready` never returns
            // an empty list from before adb answered (seen live 2026-12-03, USB-102)
            loop {
                let text = c.read_payload().map_err(|e| e.to_string())?;
                if stop.load(Ordering::SeqCst) {
                    return Ok(());
                }
                let mut devices = parse_devices(&text);
                // adb's tracking stream does not announce `detached` (seen on Windows,
                // USB-109): read the list again after a detach
                if detach_unused(server, state, &devices, keep) {
                    if let Ok(fresh) = crate::adb::devices(server.port) {
                        devices = fresh;
                    }
                }
                update(state, |s| {
                    s.connected = true;
                    s.last_error = None;
                    if s.devices != devices {
                        let t = now();
                        let gone: Vec<String> =
                            dropped(&s.devices, &devices).map(str::to_string).collect();
                        s.usb_drops.extend(gone.into_iter().map(|g| (g, t)));
                        s.usb_drops
                            .retain(|(_, at)| t.saturating_sub(*at) < DROP_WINDOW_SECS);
                        s.devices = devices;
                        s.changes += 1;
                    }
                });
            }
        })();
        if stop.load(Ordering::SeqCst) {
            break;
        }
        update(state, |s| {
            if s.connected && s.missed.is_none() {
                let phones: Vec<String> = s
                    .devices
                    .iter()
                    .filter(|d| {
                        crate::device_model::kind_of(&d.serial, d.usb.as_deref())
                            == crate::device_model::DeviceKind::Usb
                            && d.state != "offline"
                    })
                    .map(|d| d.serial.clone())
                    .collect();
                if !phones.is_empty() {
                    s.missed = Some((now(), phones));
                }
            }
            s.connected = false;
            s.last_error = result.err();
        });
        std::thread::sleep(backoff);
        backoff = (backoff * 2).min(Duration::from_secs(5));
    }
    update(state, |s| s.connected = false);
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::*;
    use crate::adb::fake::FakeAdb;

    #[test]
    fn a_phone_the_new_server_does_not_list_is_missed_after_a_while() {
        let phone = "XYZ\tdevice usb:1-2 product:p model:m device:d transport_id:1\n";
        let mut s = Snapshot {
            connected: true,
            missed: Some((100, vec!["XYZ".into()])),
            ..Snapshot::default()
        };
        assert!(!still_missing(&s, 105), "it gets its time");
        assert!(still_missing(&s, 100 + PHONE_BACK_SECS));
        s.connected = false;
        assert!(!still_missing(&s, 200), "the server itself is not up yet");
        s.connected = true;
        s.devices = parse_devices(phone);
        assert!(!still_missing(&s, 200), "it is back");
    }

    #[test]
    fn tracks_changes_and_notices_a_dead_server() {
        let fake = FakeAdb::start(41, "");
        let t = Tracker::start(AdbServer::new(
            Path::new("no-adb.exe"),
            fake.port,
            HashMap::new(),
        ));
        let s = t.wait_ready(Duration::from_secs(5));
        assert!(s.connected && s.devices.is_empty(), "{s:?}");
        *fake.devices.lock().unwrap() =
            "emulator-5554\tdevice product:p model:m device:d transport_id:1\n".into();
        let start = std::time::Instant::now();
        while t.snapshot().devices.is_empty() && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let s = t.snapshot();
        assert_eq!(s.devices.len(), 1);
        assert!(s.changes >= 1);
        // the server dies; adb.exe cannot be started in the test → disconnected with an error
        fake.killed.store(true, Ordering::SeqCst);
        let start = std::time::Instant::now();
        while t.snapshot().connected && start.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!t.snapshot().connected);
        t.shutdown();
    }
}
