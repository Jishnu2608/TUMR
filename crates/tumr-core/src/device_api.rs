//! Device API.
//!
//! * `device.list` (DEV-001/007): starts the product's private adb server and device tracking on
//!   first use, then returns the tracked devices, the emulators the product started and the other
//!   adb servers that were left alone.
//! * `device.profiles` / `device.create` (DEV-002/008): size-class catalogue, lazy AVD creation.
//! * `device.boot` / `device.stop` (DEV-003/009): headless boot with health check and warm
//!   snapshot; stop.

use std::path::Path;
use std::time::Duration;

use tumr_api::methods::{BootDeviceParams, CreateDeviceParams, ProfilesParams, StopDeviceParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_device::server::AdbServer;
use tumr_device::tracker::Tracker;

use crate::api_server::{ok, ApiState};

/// The user's own `ANDROID_ADB_SERVER_PORT`, if they set one (reported, never used by us).
fn user_adb_port() -> Option<u16> {
    std::env::var("ANDROID_ADB_SERVER_PORT")
        .ok()?
        .trim()
        .parse()
        .ok()
}

/// The product's adb server with the isolated environment (not started yet).
pub(crate) fn adb_server(state: &ApiState) -> Result<AdbServer, String> {
    let sdk = state.toolchains.join("android-sdk");
    let adb = sdk.join("platform-tools").join("adb.exe");
    if !adb.is_file() {
        return Err("Android platform-tools (adb) are not installed yet; run `tumr install` for a project first".into());
    }
    let dirs = tumr_env::recipe::IsolationDirs::under(&state.toolchains);
    dirs.create().map_err(|e| e.to_string())?;
    let ctx = tumr_env::ScanContext::from_system(state.toolchains.clone());
    let sel = tumr_env::recipe::Selection {
        android_sdk: Some(sdk),
        adb_port: Some(state.adb_port),
        ..Default::default()
    };
    let env = tumr_env::recipe::child_env(&ctx, &sel);
    Ok(AdbServer::new(&adb, state.adb_port, env))
}

fn start_tracker(state: &ApiState) -> Result<Tracker, String> {
    Ok(Tracker::start(adb_server(state)?))
}

/// USB-D12 (a): TUMR's adb server stops after this long with no emulator, no session device, no
/// run and no device request, so it does not sit on USB phones for nothing.
pub const ADB_IDLE: Duration = Duration::from_secs(300);

/// Starts the private adb server and tracking if they are not running yet.
pub(crate) fn ensure_tracker(state: &ApiState) -> Result<(), RpcError> {
    *state
        .adb_last_use
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = std::time::Instant::now();
    let mut slot = state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_none() {
        // USB-103-Q1 (owner 2026-12-03): check the user's adb key before adb starts, because adb
        // creates a new one by itself when it is missing; TUMR does not stop adb, it warns
        let key_dir = tumr_device::auth::user_key_dir();
        let before = key_dir.as_deref().map(tumr_device::auth::key_state);
        if matches!(before, Some(tumr_device::auth::KeyState::Missing)) {
            tracing::warn!("no adb key in the user's .android folder; adb will create a new one");
        }
        let t = start_tracker(state).map_err(|e| RpcError::new(codes::UNAVAILABLE, e))?;
        let after = key_dir.as_deref().map(tumr_device::auth::key_state);
        *state
            .adb_key_note
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            key_note(before.as_ref(), after.as_ref());
        tracing::info!(port = state.adb_port, "adb tracking started");
        *slot = Some(t);
        start_idle_watch(state);
        crate::wifi_api::attach_all(state);
    }
    Ok(())
}

/// USB-103-Q1: the note about the user's adb key, from its state before and after adb started.
fn key_note(
    before: Option<&tumr_device::auth::KeyState>,
    after: Option<&tumr_device::auth::KeyState>,
) -> Option<String> {
    use tumr_device::auth::KeyState;
    match (before, after) {
        (Some(KeyState::Missing), Some(KeyState::Present { fingerprint })) => Some(format!(
            "Your user folder had no adb key (.android\\adbkey); adb created a new one ({}…) when TUMR started it. Phones you allowed before will ask \"Allow USB debugging?\" again.",
            fingerprint.get(..5).unwrap_or(fingerprint)
        )),
        (_, Some(KeyState::Missing)) => Some(
            "Your user folder has no adb key (.android\\adbkey), so phones cannot be authorised. Start Android Studio or run `adb devices` once so adb creates it."
                .into(),
        ),
        (_, Some(KeyState::Unreadable)) => Some(
            "Your adb key (.android\\adbkey.pub in your user folder) cannot be read; phones may not be authorised.".into(),
        ),
        _ => None,
    }
}

/// Whether TUMR needs its adb server now (an emulator, a session device, a run, or a phone over
/// Wi-Fi whose taps are heard through it).
fn adb_in_use(state: &ApiState) -> bool {
    // TB-28: an emulator that is being stopped left `running` but still saves its state
    let emulator = tumr_device::emulator::process_name("");
    state
        .supervisor
        .list()
        .iter()
        .any(|p| p.name.starts_with(&emulator) && state.supervisor.is_running(&p.name))
        || !running(state).is_empty()
        || crate::wifi_api::any_here(state)
        || state
            .session
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|s| s.state.has_device())
        || state
            .run_info
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .is_some()
}

/// USB-D12 (a, c): stops TUMR's adb server once it is idle for [`ADB_IDLE`]. If the server held a
/// USB phone it could not detach, the log says how to give it back to other tools.
fn start_idle_watch(state: &ApiState) {
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    let _ = std::thread::Builder::new()
        .name("tumr-adb-idle".into())
        .spawn(move || {
            let (mut ended, mut renewed) = (0, None);
            loop {
            std::thread::sleep(Duration::from_secs(30));
            let Some(state) = weak.upgrade() else { return };
            let now = state
                .adb
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map_or((ended, renewed), |t| {
                    let s = t.snapshot();
                    (s.stuck_ended, s.renewed_unix)
                });
            let (now, last) = now;
            if last > renewed && now == ended {
                tracing::warn!(port = state.adb_port, "a phone was missing after TUMR's adb server came back; started it once more");
            }
            renewed = last;
            if now > ended {
                ended = now;
                tracing::warn!(port = state.adb_port, "TUMR's adb server no longer answered; ended and started again");
            }
            let idle = state
                .adb_last_use
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .elapsed()
                >= ADB_IDLE;
            if !idle || adb_in_use(&state) {
                continue;
            }
            let tracker = state
                .adb
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
            let Some(t) = tracker else { return };
            let held = held_usb_phones(&t.snapshot());
            t.shutdown();
            tracing::info!(port = state.adb_port, "adb server stopped (idle)");
            if held > 0 {
                tracing::warn!(
                    phones = held,
                    "TUMR's adb server held USB phones it could not let go of; unplug and replug them so other tools see them"
                );
            }
            return;
            }
        });
}

/// USB phones TUMR's server lists in a state other than `detached` (it holds them).
fn held_usb_phones(s: &tumr_device::tracker::Snapshot) -> usize {
    s.devices
        .iter()
        .filter(|d| {
            tumr_device::device_model::kind_of(&d.serial, d.usb.as_deref())
                == tumr_device::device_model::DeviceKind::Usb
                && d.state != "detached"
        })
        .count()
}

/// USB-D12 (b, c): what `device.list` tells the user about phones and other adb servers.
fn usb_notes(
    snapshot: &tumr_device::tracker::Snapshot,
    coexistence: &tumr_device::foreign::Coexistence,
) -> Vec<String> {
    let mut notes = Vec::new();
    // TB-105: devices come and go at such a moment, which looks like a broken cable
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if let Some(ago) = snapshot
        .renewed_unix
        .map(|t| now.saturating_sub(t))
        .filter(|ago| *ago < 600)
    {
        notes.push(format!(
            "TUMR's adb server stopped answering and was started again {ago} s ago; phones and emulators connect again by themselves."
        ));
    }
    let held = held_usb_phones(snapshot);
    let detached = snapshot
        .devices
        .iter()
        .filter(|d| d.state == "detached")
        .count();
    if detached > 0 {
        notes.push(format!(
            "TUMR does not use USB phones yet; it left {detached} phone(s) free for other tools (Android Studio, your adb)."
        ));
    }
    if held > 0 {
        notes.push(if snapshot.detach_unsupported {
            format!(
                "TUMR's adb server holds {held} USB phone(s) and this adb cannot let go of them: other tools (Android Studio, your adb) will not see them until TUMR's adb server stops (5 minutes after TUMR last needs it, or when TUMR closes) and you unplug and replug the phone."
            )
        } else {
            format!("TUMR's adb server is about to let go of {held} USB phone(s).")
        });
    }
    for s in &coexistence.servers {
        if s.devices > 0 {
            notes.push(format!(
                "Another ADB server (port {}) lists {} device(s); TUMR leaves them alone.",
                s.port, s.devices
            ));
        }
    }
    notes
}

/// MATE-147: emulators that ended by themselves; one that TUMR stops is taken off the list first.
static CRASHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn crashed() -> std::sync::MutexGuard<'static, Vec<String>> {
    CRASHED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether the emulator with this serial ended by itself; told once.
fn has_crashed(serial: &str) -> bool {
    let mut all = crashed();
    let before = all.len();
    all.retain(|s| s != serial);
    all.len() != before
}

/// Reports of the running emulators the product started (exited ones are dropped).
pub(crate) fn running(state: &ApiState) -> Vec<tumr_device::emulator::BootReport> {
    let mut map = state
        .emulators
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.retain(|name, inst| {
        let alive = inst.is_running();
        if !alive {
            tracing::warn!(avd = %name, "emulator exited");
            crashed().push(inst.report.serial.clone());
        }
        alive
    });
    map.values().map(|i| i.report.clone()).collect()
}

/// USB-D10: file in the home folder with the per-installation salt of device IDs.
pub const DEVICE_SALT_FILE: &str = "device-id.salt";

/// The salt for opaque device IDs: created once (32 random bytes, owner-only file).
fn device_salt(state: &ApiState) -> Vec<u8> {
    let path = state.data_root.join(DEVICE_SALT_FILE);
    if let Ok(b) = std::fs::read(&path) {
        if b.len() >= 16 {
            return b;
        }
    }
    let mut salt = vec![0u8; 32];
    if getrandom::fill(&mut salt).is_err() {
        // never fall back to a fixed salt silently: derive one from the home path and the time
        salt = format!(
            "{}:{:?}",
            state.data_root.display(),
            std::time::SystemTime::now()
        )
        .into_bytes();
    }
    if let Err(e) = tumr_platform::secure_file::write_private(&path, &salt) {
        tracing::warn!(error = %e, "cannot store the device-id salt; IDs change after a restart");
    }
    salt
}

/// USB-101: updates the device registry from adb's list; returns the typed views.
pub(crate) fn registry_views(
    state: &ApiState,
    devices: &[tumr_device::adb::Device],
) -> (Vec<tumr_device::device_model::DeviceView>, u64) {
    let mut slot = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let reg =
        slot.get_or_insert_with(|| tumr_device::device_model::Registry::new(device_salt(state)));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    reg.update(devices, now);
    (reg.views(), reg.changes())
}

/// The ID of the device with this serial. MATE-165: also when nobody has asked for the device list
/// since TUMR started, so the devices of now are looked at first.
pub(crate) fn id_of(state: &ApiState, serial: &str) -> String {
    let devices = state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|t| t.snapshot().devices)
        .unwrap_or_default();
    registry_views(state, &devices);
    let ids = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    ids.as_ref().map(|r| r.id_of(serial)).unwrap_or_default()
}

/// USB-D10: adb's raw list with phone serials masked (emulator names stay).
fn masked_raw(devices: &[tumr_device::adb::Device]) -> Vec<tumr_device::adb::Device> {
    devices
        .iter()
        .map(|d| {
            let kind = tumr_device::device_model::kind_of(&d.serial, d.usb.as_deref());
            tumr_device::adb::Device {
                serial: tumr_device::device_model::mask(&d.serial, kind),
                ..d.clone()
            }
        })
        .collect()
}

/// MATE-168: the devices with the names their owners know ("Pixel 9", not a factory code): the one
/// given on the shelf for a paired one, else what the phone calls itself.
fn with_names(
    state: &ApiState,
    devices: &[tumr_device::adb::Device],
    views: &[tumr_device::device_model::DeviceView],
) -> serde_json::Value {
    static SAID: std::sync::Mutex<std::collections::BTreeMap<String, String>> =
        std::sync::Mutex::new(std::collections::BTreeMap::new());
    let paired = state.wifi.get().map(|w| w.phones()).unwrap_or_default();
    let mut names = std::collections::HashMap::new();
    let mut pairs = std::collections::HashMap::new();
    for d in devices.iter().filter(|d| d.is_ready() && !d.is_emulator()) {
        let pair = crate::wifi_api::pairing_of(state, &d.serial);
        let given = paired.iter().find(|p| Some(&p.id) == pair.as_ref());
        if let Some(pair) = pair {
            pairs.insert(id_of(state, &d.serial), pair);
        }
        let name = given.map(|p| p.name.clone()).or_else(|| {
            let mut said = SAID
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(n) = said.get(&d.serial) {
                return Some(n.clone());
            }
            let ask = "settings get global device_name";
            let n = tumr_device::adb::shell(state.adb_port, &d.serial, ask).ok()?;
            let n = Some(n.trim()).filter(|n| !n.is_empty() && *n != "null" && n.len() < 60)?;
            said.insert(d.serial.clone(), n.to_string());
            Some(n.to_string())
        });
        if let Some(name) = name {
            names.insert(id_of(state, &d.serial), name);
        }
    }
    let mut all = serde_json::json!(views);
    for v in all.as_array_mut().into_iter().flatten() {
        if let Some(n) = v["id"].as_str().and_then(|id| names.get(id)) {
            v["name"] = n.clone().into();
        }
        if let Some(p) = v["id"].as_str().and_then(|id| pairs.get(id)) {
            v["pair"] = p.clone().into();
        }
    }
    all
}

pub fn list(state: &ApiState, id: Id) -> Response {
    let emulators = running(state);
    if let Err(e) = ensure_tracker(state) {
        return Response::err(Some(id), e);
    }
    let snapshot = {
        let slot = state
            .adb
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.as_ref()
            .map(|t| t.wait_ready(Duration::from_secs(10)))
            .unwrap_or_default()
    };
    let coexistence = tumr_device::foreign::scan(state.adb_port, user_adb_port());
    let (registry, registry_changes) = registry_views(state, &snapshot.devices);
    let registry = with_names(state, &snapshot.devices, &registry);
    ok(
        id,
        &serde_json::json!({
            "server": {
                "port": snapshot.port,
                "protocol": snapshot.protocol,
                "connected": snapshot.connected,
                "last_error": snapshot.last_error,
                "changes": snapshot.changes,
            },
            "devices": masked_raw(&snapshot.devices),
            // USB-101: typed kind, status, opaque ID and masked serial per device
            "registry": registry,
            "registry_changes": registry_changes,
            // USB-105: the selected device's ID
            "active": state
                .active_device
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone(),
            // USB-D12 (b, c)
            "notes": emulators
                .iter()
                .filter_map(|e| frozen_note(&e.serial))
                .chain(usb_notes(&snapshot, &coexistence))
                .chain(
                    state
                        .adb_key_note
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone(),
                )
                .collect::<Vec<_>>(),
            "detach_unsupported": snapshot.detach_unsupported,
            "emulators": emulators,
            // TB-162: stopped ones that still save or sleep, and so keep their memory
            "resting": endings(state).keys().cloned().collect::<Vec<_>>(),
            "coexistence": coexistence,
        }),
    )
}

/// The status word (`authorised`, `unauthorized`, …) of a device status.
fn status_name(s: &tumr_device::device_model::DeviceStatus) -> serde_json::Value {
    serde_json::to_value(s).map_or(serde_json::Value::Null, |v| v["status"].clone())
}

/// The device's current view, after refreshing the registry from the tracker.
fn current_view(state: &ApiState, device: &str) -> Option<tumr_device::device_model::DeviceView> {
    let snapshot = {
        let slot = state
            .adb
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.as_ref()
            .map(|t| t.wait_ready(Duration::from_secs(10)))
            .unwrap_or_default()
    };
    registry_views(state, &snapshot.devices)
        .0
        .into_iter()
        .find(|v| v.id == device)
}

/// USB-103: waits (up to `timeout_s`, at most 300 s) until the phone is authorised; reports the
/// steps for the user and the fingerprint of their adb key. Never touches phone settings.
pub fn authorize(state: &ApiState, id: Id, device: &str, timeout_s: u64) -> Response {
    use tumr_device::device_model::DeviceStatus;
    let key = tumr_device::auth::user_key_dir()
        .map_or(tumr_device::auth::KeyState::Unreadable, |d| {
            tumr_device::auth::key_state(&d)
        });
    let start = std::time::Instant::now();
    let limit = Duration::from_secs(timeout_s.min(300));
    let mut view = None;
    loop {
        // keeps the adb server from the idle stop while the user is at the phone (USB-D12 a)
        if let Err(e) = ensure_tracker(state) {
            return Response::err(Some(id), e);
        }
        let v = current_view(state, device);
        if v.is_none() && view.is_none() {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("no device {device}; `tumr device list` shows the IDs"),
                ),
            );
        }
        if v.is_some() {
            view = v;
        }
        let status = view.as_ref().map(|v| v.status.clone());
        let done = matches!(
            status,
            Some(DeviceStatus::Authorised | DeviceStatus::Unsupported(_))
        );
        if done || start.elapsed() >= limit {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let Some(view) = view else {
        return Response::err(
            Some(id),
            RpcError::new(codes::UNAVAILABLE, format!("device {device} disappeared")),
        );
    };
    let authorised = view.status == DeviceStatus::Authorised;
    tracing::info!(device = %view.id, authorised, "device.authorize");
    ok(
        id,
        &serde_json::json!({
            "id": view.id,
            "serial": view.serial,
            "status": status_name(&view.status),
            "authorised": authorised,
            "waited_s": start.elapsed().as_secs(),
            "key": key,
            "steps": tumr_device::auth::steps(&view.status, &key),
        }),
    )
}

/// USB-105: a device operation in progress; the device cannot be switched away from until it is
/// dropped.
pub(crate) struct Pin {
    state: std::sync::Weak<ApiState>,
    serial: String,
}

impl Drop for Pin {
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            let mut pins = state
                .device_pins
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(p) = pins.get_mut(&self.serial) {
                p.1 = p.1.saturating_sub(1);
                if p.1 == 0 {
                    pins.remove(&self.serial);
                }
            }
        }
    }
}

/// USB-105: pins `serial` for `op` (a description such as "installing an app").
pub(crate) fn pin(state: &ApiState, serial: &str, op: &str) -> Option<Pin> {
    let weak = state.self_ref.get()?.clone();
    let mut pins = state
        .device_pins
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let e = pins
        .entry(serial.to_string())
        .or_insert_with(|| (op.to_string(), 0));
    e.1 += 1;
    Some(Pin {
        state: weak,
        serial: serial.to_string(),
    })
}

/// USB-105: why switching the active device is not allowed now, if it is not.
fn switch_blocker(state: &ApiState) -> Option<String> {
    let busy_session = state
        .session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map(|s| s.state)
        .filter(|s| {
            matches!(
                s,
                tumr_session::State::Preparing
                    | tumr_session::State::Booting
                    | tumr_session::State::Building
                    | tumr_session::State::Launching
                    | tumr_session::State::Reloading
            )
        });
    if let Some(s) = busy_session {
        return Some(format!(
            "the session is {}; switch the device after it finishes",
            format!("{s:?}").to_lowercase()
        ));
    }
    let pins = state
        .device_pins
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    pins.values()
        .next()
        .map(|(op, _)| format!("TUMR is {op} on a device; switch after it finishes"))
}

/// USB-105: selects the active device (or clears it with `None`).
pub fn select(state: &ApiState, id: Id, device: Option<&str>) -> Response {
    // an emulator may be named by its adb name (`emulator-5554`); phones only by ID (USB-D10)
    let named = device.filter(|d| {
        !d.starts_with("d-")
            && tumr_device::device_model::kind_of(d, None)
                == tumr_device::device_model::DeviceKind::Emulator
    });
    let mapped = named.and_then(|d| {
        state
            .device_registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|r| r.id_of(d))
    });
    let device = mapped.as_deref().or(device);
    let previous = state
        .active_device
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    if previous.as_deref() == device {
        return ok(
            id,
            &serde_json::json!({ "active": previous, "previous": previous }),
        );
    }
    if let Some(why) = switch_blocker(state) {
        return Response::err(Some(id), RpcError::new(codes::BUSY, why));
    }
    if let Some(d) = device {
        if let Err(e) = ensure_tracker(state) {
            return Response::err(Some(id), e);
        }
        let Some(view) = current_view(state, d) else {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("no device {d}; `tumr device list` shows the IDs"),
                ),
            );
        };
        if view.status != tumr_device::device_model::DeviceStatus::Authorised {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::UNAVAILABLE,
                    format!(
                        "device {d} is {}; it can be selected once it is authorised",
                        status_name(&view.status).as_str().unwrap_or("not ready")
                    ),
                ),
            );
        }
    }
    *state
        .active_device
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = device.map(str::to_string);
    tracing::info!(active = ?device, "device.select");
    crate::preview_api::refresh_target(state);
    ok(
        id,
        &serde_json::json!({ "active": device, "previous": previous }),
    )
}

/// USB-105: the full serial of the selected device, when it is still known.
pub(crate) fn active_serial(state: &ApiState) -> Option<String> {
    let id = state
        .active_device
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()?;
    state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|r| r.serial_of(&id).map(str::to_string))
}

/// USB-105: a device for messages: its opaque ID, or the emulator name.
pub(crate) fn display_name(state: &ApiState, serial: &str) -> String {
    let reg = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    match reg.as_ref() {
        Some(r)
            if tumr_device::device_model::kind_of(serial, None)
                != tumr_device::device_model::DeviceKind::Emulator =>
        {
            r.id_of(serial)
        }
        _ => serial.to_string(),
    }
}

/// USB-108 (USB-D8): the device version: tracker list changes (plug, unplug, authorisation,
/// online / offline, model) plus a phone selection change.
fn device_version(state: &ApiState) -> u64 {
    state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .map_or(0, |t| t.snapshot().changes)
}

/// USB-108 (USB-D8): long-poll for device changes.
pub fn wait(state: &ApiState, id: Id, since: u64, timeout_ms: u64) -> Response {
    if let Err(e) = ensure_tracker(state) {
        return Response::err(Some(id), e);
    }
    let deadline = std::time::Instant::now() + Duration::from_millis(timeout_ms.min(60_000));
    // the first list after a Core start
    if let Some(t) = state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
    {
        let _ = t.wait_ready(Duration::from_secs(10));
    }
    loop {
        let v = device_version(state);
        let done = since == 0 || v != since || std::time::Instant::now() >= deadline;
        if done {
            let snapshot = state
                .adb
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map(tumr_device::tracker::Tracker::snapshot)
                .unwrap_or_default();
            let (registry, _) = registry_views(state, &snapshot.devices);
            let coexistence = tumr_device::foreign::scan(state.adb_port, user_adb_port());
            return ok(
                id,
                &serde_json::json!({
                    "version": v,
                    "changed": since != 0 && v != since,
                    "registry": registry,
                    "active": state
                        .active_device
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .clone(),
                    "notes": usb_notes(&snapshot, &coexistence),
                }),
            );
        }
        // keeps TUMR's adb from the idle stop while a client watches (USB-D12 a)
        *state
            .adb_last_use
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = std::time::Instant::now();
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// TB-22: `--device emulator-5554` or `--device standard` names an emulator; TUMR chooses those
/// by size, so the answer names `--profile` (it said "plug it in (USB debugging on)").
fn emulator_named_as_phone(device: &str) -> Option<String> {
    let size = tumr_device::catalog::find(device).map(|p| p.id);
    if size.is_none() && !device.starts_with("emulator-") {
        return None;
    }
    Some(format!(
        "{device} is an emulator, and `--device` is for phones; choose an emulator by its size: `--profile {}` (all sizes: `tumr device profiles`)",
        size.unwrap_or("standard")
    ))
}

/// MATE-150: a phone paired over Wi-Fi needs Mate open, not a cable.
fn not_connected(state: &ApiState, device: &str) -> String {
    let paired = state
        .wifi
        .get()
        .is_some_and(|w| w.phones().iter().any(|p| p.id == device));
    if paired {
        format!("phone {device} is paired over Wi-Fi but not here now; open TUMR Mate on it, in the same Wi-Fi as this PC, and try again")
    } else {
        format!("phone {device} is not connected; plug it in (USB debugging on) and try again")
    }
}

/// USB-106: the adb serial of an authorised phone, or why it cannot be used now
/// (`Err((code, message))`; `UNAVAILABLE` = temporarily, e.g. unplugged or unauthorized).
pub(crate) fn phone_serial(state: &ApiState, device: &str) -> Result<String, RpcError> {
    use tumr_device::device_model::{DeviceKind, DeviceStatus};
    if let Some(m) = emulator_named_as_phone(device) {
        return Err(RpcError::new(codes::INVALID_PARAMS, m));
    }
    ensure_tracker(state)?;
    // USB-701: a freshly started adb server reports its first device list before it has found
    // the USB phone (1–2 s); look again for a few seconds before calling the phone missing
    let mut view = current_view(state, device);
    let until = std::time::Instant::now() + Duration::from_secs(5);
    while view
        .as_ref()
        .is_none_or(|v| v.status == DeviceStatus::Disconnected)
        && std::time::Instant::now() < until
    {
        std::thread::sleep(Duration::from_millis(250));
        view = current_view(state, device);
    }
    let Some(view) = view else {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            not_connected(state, device),
        ));
    };
    if view.kind == DeviceKind::Emulator {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("{device} is an emulator; use a size class (`--profile`) for emulators"),
        ));
    }
    match view.status {
        DeviceStatus::Authorised => {}
        DeviceStatus::Unauthorized => {
            return Err(RpcError::new(
                codes::UNAVAILABLE,
                format!("phone {device} is waiting for \"Allow USB debugging?\"; run `tumr device authorize {device}`"),
            ))
        }
        DeviceStatus::Disconnected => {
            return Err(RpcError::new(
                codes::UNAVAILABLE,
                not_connected(state, device),
            ))
        }
        ref other => {
            return Err(RpcError::new(
                codes::UNAVAILABLE,
                format!(
                    "phone {device} is {}; `tumr device doctor` says why",
                    status_name(other).as_str().unwrap_or("not ready")
                ),
            ))
        }
    }
    let serial = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|r| r.serial_of(device).map(str::to_string))
        .ok_or_else(|| RpcError::new(codes::UNAVAILABLE, format!("phone {device} disappeared")))?;
    // owner 2026-12-04: phones from Android 10
    if let Some(api) = tumr_device::target_check::device_api(state.adb_port, &serial) {
        if let Some(why) = tumr_device::target_check::phone_too_old(api, device) {
            return Err(RpcError::new(codes::UNAVAILABLE, why));
        }
    }
    Ok(serial)
}

/// USB-106: whether the phone is still online (authorised) in TUMR's adb, without waiting.
pub(crate) fn phone_online(state: &ApiState, serial: &str) -> bool {
    state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .is_some_and(|t| {
            // a list from a tracker that lost adb is stale (USB-107)
            let snap = t.snapshot();
            snap.connected
                && snap
                    .devices
                    .iter()
                    .any(|d| d.serial == serial && d.state == "device")
        })
}

/// USB-401: the storage cap of retained device logs (config).
fn device_logs_cap(state: &ApiState) -> u64 {
    tumr_storage::config::Config::load_in(&state.data_root)
        .unwrap_or_default()
        .storage
        .device_logs_cap()
}

/// USB-401: streams the device log of the session's device (a new run), and only that one.
pub(crate) fn follow_session_device_log(state: &ApiState) {
    let current = crate::session_api::current(state)
        .filter(|s| s.state.has_device())
        .and_then(|s| Some((s.device_serial()?.to_string(), s.id.clone())));
    let Some((serial, session)) = current else {
        let ids: Vec<String> = state
            .device_logs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .streams
            .keys()
            .cloned()
            .collect();
        for id in ids {
            crate::device_logs::stop(&state.device_logs, &id);
        }
        return;
    };
    let id = {
        let _ = registry_views(state, &[]);
        state
            .device_registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map(|r| r.id_of(&serial))
    };
    let Some(id) = id else { return };
    let others: Vec<String> = state
        .device_logs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .streams
        .keys()
        .filter(|k| **k != id)
        .cloned()
        .collect();
    for o in others {
        crate::device_logs::stop(&state.device_logs, &o);
    }
    let adb = state
        .toolchains
        .join("android-sdk")
        .join("platform-tools")
        .join("adb.exe");
    if let Err(e) = crate::device_logs::start(
        &state.device_logs,
        &state.data_root,
        (&adb, state.adb_port),
        &serial,
        &id,
        &session,
        device_logs_cap(state),
    ) {
        tracing::warn!(error = %e, "device log stream did not start");
    }
}

/// USB-401: `device.logs`, `device.logs_clear`, `device.logs_export`, `device.logs_delete`.
#[allow(clippy::too_many_lines)] // four small methods sharing the device and its buffer
pub fn logs(
    state: &ApiState,
    id: Id,
    method: &str,
    p: &tumr_api::methods::DeviceLogsParams,
) -> Response {
    use tumr_api::methods as m;
    let device = p.id.clone().or_else(|| {
        let s = crate::session_api::current(state)?;
        s.device_id.clone().or_else(|| {
            let serial = s.device_serial()?.to_string();
            state
                .device_registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map(|r| r.id_of(&serial))
        })
    });
    if method == m::DEVICE_LOGS_DELETE {
        if !p.confirm {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    "deleting retained device logs cannot be undone; confirm it (`confirm: true`, or `--yes` on the command line)",
                ),
            );
        }
        let which = if p.all { None } else { device.as_deref() };
        if which.is_none() && !p.all {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::INVALID_PARAMS,
                    "which device? pass `id`, or `all: true`",
                ),
            );
        }
        let n = crate::device_logs::delete_retained(&state.device_logs, &state.data_root, which);
        tracing::info!(files = n, device = ?which, "retained device logs deleted (confirmed)");
        return ok(id, &serde_json::json!({ "deleted": n, "device": which }));
    }
    let Some(device) = device else {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::UNAVAILABLE,
                "no device: start a session (`tumr device use …`) or pass the device ID",
            ),
        );
    };
    if method == m::DEVICE_LOGS_EXPORT {
        let files =
            crate::device_logs::runs(&crate::device_logs::root(&state.data_root).join(&device));
        if files.is_empty() {
            return Response::err(
                Some(id),
                RpcError::new(codes::UNAVAILABLE, format!("no retained logs for {device}")),
            );
        }
        let text = crate::device_logs::export_text(&device, &files);
        let dir = state.data_root.join("exports");
        let path = dir.join(format!(
            "device-log-{device}-{}.txt",
            crate::diag_api::now_ms()
        ));
        if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, text)) {
            return Response::err(
                Some(id),
                RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
            );
        }
        return ok(
            id,
            &serde_json::json!({ "path": path, "warning": crate::device_logs::EXPORT_WARNING, "runs": files.len() }),
        );
    }
    let stream = state
        .device_logs
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .streams
        .get(&device)
        .map(|s| (s.buffer.clone(), s.note.clone(), s.catch_up.clone()));
    let Some((buffer, note, catch_up)) = stream else {
        return ok(
            id,
            &serde_json::json!({ "device": device, "lines": [], "cursor": 0, "streaming": false }),
        );
    };
    if method == m::DEVICE_LOGS_CLEAR {
        buffer
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clear();
        return ok(id, &serde_json::json!({ "device": device }));
    }
    // TB-23: complete up to this moment
    catch_up.run(true);
    // a package filter becomes that app's process IDs now
    let pids = match (&p.package, p.pid) {
        (Some(pkg), _) => {
            let serial = state
                .device_registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .and_then(|r| r.serial_of(&device).map(str::to_string));
            // TB-23: every process of the app (`com.example:worker` too), as in `tumr logs`
            let ps = serial
                .filter(|_| tumr_device::app::valid_package(pkg))
                .map(|s| tumr_device::app::pids(state.adb_port, &s, pkg))
                .unwrap_or_default();
            Some(ps.into_iter().map(|(pid, _)| pid).collect())
        }
        (None, Some(pid)) => Some(vec![pid]),
        (None, None) => None,
    };
    let f = crate::device_logs::Filter {
        since: p.since.unwrap_or(0),
        pids,
        min_level: p.level.as_deref().and_then(|l| l.chars().next()),
        tag: p.tag.clone(),
        grep: p.grep.clone(),
        from_ms: p.from_ms,
        to_ms: p.to_ms,
    };
    let (lines, cursor) = catch_up.read(&f, p.limit.unwrap_or(500).clamp(1, 5000));
    let lines: Vec<serde_json::Value> = lines
        .into_iter()
        .map(|mut l| {
            l.text = tumr_diagnostics::sanitize(&l.text);
            serde_json::to_value(l).unwrap_or_default()
        })
        .collect();
    ok(
        id,
        &serde_json::json!({
            "device": device,
            "lines": lines,
            "cursor": cursor,
            "streaming": true,
            // USB-502-Q1: phones that keep only seconds of log
            "note": note.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone(),
        }),
    )
}

/// USB-104: why phones do not work over USB (read-only).
pub fn doctor(state: &ApiState, id: Id) -> Response {
    if let Err(e) = ensure_tracker(state) {
        return Response::err(Some(id), e);
    }
    let snapshot = {
        let slot = state
            .adb
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.as_ref()
            .map(|t| t.wait_ready(Duration::from_secs(10)))
            .unwrap_or_default()
    };
    let (views, _) = registry_views(state, &snapshot.devices);
    let drops: Vec<(String, usize)> = {
        let reg = state
            .device_registry
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        if let Some(reg) = reg.as_ref() {
            for (serial, _) in &snapshot.usb_drops {
                *counts.entry(reg.id_of(serial)).or_default() += 1;
            }
        }
        counts.into_iter().collect()
    };
    let coexistence = tumr_device::foreign::scan(state.adb_port, user_adb_port());
    let other: usize = coexistence.servers.iter().map(|s| s.devices).sum();
    let nodes = tumr_platform::usb::usb_nodes();
    let phones = tumr_device::usb_doctor::phones(&nodes);
    let findings = tumr_device::usb_doctor::diagnose(
        &nodes,
        &tumr_device::usb_doctor::AdbSide {
            views: &views,
            other_server_devices: other,
            drops: &drops,
        },
    );
    ok(
        id,
        &serde_json::json!({
            "findings": findings,
            "usb_phones": phones.iter().map(|p| serde_json::json!({
                "name": p.name,
                "usb_id": format!("{:04X}:{:04X}", p.vid, p.pid),
                "adb_interface": p.adb.is_some(),
                "driver_problem": p.adb.flatten(),
            })).collect::<Vec<_>>(),
            "registry": views,
        }),
    )
}

/// An authorised device by opaque ID: its view and (Core-only) serial.
fn authorised(
    state: &ApiState,
    device: &str,
) -> Result<(tumr_device::device_model::DeviceView, String), RpcError> {
    ensure_tracker(state)?;

    let snapshot = {
        let slot = state
            .adb
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        slot.as_ref()
            .map(|t| t.wait_ready(Duration::from_secs(10)))
            .unwrap_or_default()
    };
    let (views, _) = registry_views(state, &snapshot.devices);
    let Some(view) = views.into_iter().find(|v| v.id == device) else {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("no device {device}; `tumr device list` shows the IDs"),
        ));
    };
    if view.status != tumr_device::device_model::DeviceStatus::Authorised {
        let hint = match view.status {
            tumr_device::device_model::DeviceStatus::Unauthorized => {
                " Accept \"Allow USB debugging?\" on the phone."
            }
            _ => "",
        };
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            format!("device {device} is not ready ({:?}).{hint}", view.status),
        ));
    }
    let serial = state
        .device_registry
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .and_then(|r| r.serial_of(device).map(str::to_string));
    let Some(serial) = serial else {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            format!("device {device} disappeared"),
        ));
    };
    Ok((view, serial))
}

/// USB-501: the hardware an authorised device reports (read only).
pub fn capabilities(state: &ApiState, id: Id, device: &str) -> Response {
    match authorised(state, device) {
        Ok((view, serial)) => ok(
            id,
            &serde_json::json!({
                "id": view.id,
                "capabilities": tumr_device::capabilities::read(state.adb_port, &serial),
            }),
        ),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-102: details of one authorised device, by opaque ID (the full serial stays in the Core).
pub fn info(state: &ApiState, id: Id, device: &str) -> Response {
    let (view, serial) = match authorised(state, device) {
        Ok(v) => v,
        Err(e) => return Response::err(Some(id), e),
    };
    match tumr_device::device_info::read(state.adb_port, &serial) {
        Ok(info) => ok(
            id,
            &serde_json::json!({
                "id": view.id,
                "kind": view.kind,
                "serial": view.serial,
                "status": status_name(&view.status),
                "info": info,
            }),
        ),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(
                codes::UNAVAILABLE,
                format!("cannot read device {device}: {e}"),
            ),
        ),
    }
}

const TAG: &str = "google_apis";
/// HW-06: the system image ABI for this PC, from the capability profile (`x86_64` on Intel /
/// AMD PCs); refused on PCs where the Android Emulator cannot run.
pub(crate) fn abi() -> Result<&'static str, RpcError> {
    tumr_env::capabilities::emulator_abi(tumr_platform::system::native_arch()).ok_or_else(|| {
        RpcError::new(
            codes::UNAVAILABLE,
            format!(
                "this PC cannot run the Android Emulator: it {}",
                tumr_env::readiness::UNSUPPORTED_ARCH.replacen("an ", "needs an ", 1)
            ),
        )
    })
}

/// API level to use: the requested one, else the newest installed `google_apis` image.
pub(crate) fn api_level(
    state: &ApiState,
    wanted: Option<&str>,
) -> Result<(std::path::PathBuf, String), RpcError> {
    let sdk = state.toolchains.join("android-sdk");
    let abi = abi()?;
    let installed = tumr_device::avd::installed_apis(&sdk, TAG, abi);
    match wanted {
        Some(a) if installed.iter().any(|i| i == a) => Ok((sdk, a.to_string())),
        Some(a) => Err(RpcError::new(
            codes::UNAVAILABLE,
            format!(
                "no {TAG} {abi} system image for API {a} is installed (installed: {installed:?})"
            ),
        )),
        None => installed.first().cloned().map(|a| (sdk, a)).ok_or_else(|| {
            RpcError::new(
                codes::UNAVAILABLE,
                "no emulator system image is installed yet; run `tumr install` for a project first",
            )
        }),
    }
}

pub(crate) fn avd_home(state: &ApiState) -> std::path::PathBuf {
    tumr_env::recipe::IsolationDirs::under(&state.toolchains).avd_home
}

pub fn profiles(state: &ApiState, id: Id, p: &ProfilesParams) -> Response {
    let api = match api_level(state, p.api.as_deref()) {
        Ok((_, a)) => Some(a),
        Err(_) if p.api.is_none() => None, // catalogue is still useful without an image
        Err(e) => return Response::err(Some(id), e),
    };
    let home = avd_home(state);
    let list: Vec<serde_json::Value> = tumr_device::catalog::PROFILES
        .iter()
        .map(|prof| {
            let avd = api
                .as_deref()
                .map(|a| tumr_device::avd::info(&home, prof.id, a));
            // AUD-P1-45: switching to it starts from a saved snapshot (seconds), not a cold boot
            let warm = api.as_deref().and_then(|a| {
                let host = tumr_device::catalog::host(prof.id)?;
                let info = tumr_device::avd::info(&home, host.id, a);
                Some(snapshot_ready(Path::new(&info.dir)))
            });
            let preparing = api.as_deref().is_some_and(|a| {
                tumr_device::catalog::host(prof.id).is_some_and(|h| {
                    state
                        .booting
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .contains(&tumr_device::avd::info(&home, h.id, a).name)
                })
            });
            serde_json::json!({ "profile": prof, "size": prof.size_label(), "avd": avd, "warm": warm, "preparing": preparing })
        })
        .collect();
    // DEVP-02: the user's own sizes, after the six fixed ones; shown on the standard emulator
    let standard = list
        .iter()
        .find(|v| v["profile"]["id"] == "standard")
        .cloned();
    let mut list = list;
    for c in crate::custom_sizes::load(&state.data_root) {
        // exact sizes: the shared emulator, started cold every time (no snapshot to warm)
        let (class, avd, warm, preparing) = if c.exact {
            let info = api.as_deref().map(|a| {
                tumr_device::avd::info(&avd_home(state), crate::custom_sizes::EXACT_AVD, a)
            });
            (
                "Your size (exact: own emulator, restarts on a switch)",
                info.and_then(|i| serde_json::to_value(i).ok()),
                Some(serde_json::Value::Bool(false)),
                Some(serde_json::Value::Bool(false)),
            )
        } else {
            (
                "Your size (fast: on the standard emulator)",
                standard.as_ref().map(|s| s["avd"].clone()),
                standard.as_ref().map(|s| s["warm"].clone()),
                standard.as_ref().map(|s| s["preparing"].clone()),
            )
        };
        list.push(serde_json::json!({
            "profile": {
                "id": c.id(), "class": class,
                "diagonal_in": c.diagonal_in, "width": c.width, "height": c.height,
                "density": c.density, "default": false, "custom": true, "exact": c.exact,
            },
            "size": c.size_label(),
            "avd": avd,
            "warm": warm,
            "preparing": preparing,
        }));
    }
    ok(id, &serde_json::json!({ "api": api, "profiles": list }))
}

/// DEVP-02: `device.size_add`: a size of the user's own, checked against the limits.
pub fn size_add(state: &ApiState, id: Id, p: tumr_api::methods::SizeAddParams) -> Response {
    let s = crate::custom_sizes::CustomSize {
        name: p.name,
        width: p.width,
        height: p.height,
        density: p.density,
        diagonal_in: p.diagonal_in,
        exact: p.exact,
    };
    match crate::custom_sizes::add(&state.data_root, s) {
        Ok(s) => ok(
            id,
            &serde_json::json!({
                "id": s.id(), "size": s.size_label(),
                "mode": if s.exact { "exact" } else { "fast" },
            }),
        ),
        Err(e) => Response::err(Some(id), RpcError::new(codes::INVALID_PARAMS, e)),
    }
}

/// DEVP-02: `device.size_remove`.
pub fn size_remove(state: &ApiState, id: Id, name: &str) -> Response {
    match crate::custom_sizes::remove(&state.data_root, name) {
        Ok(removed) => ok(id, &serde_json::json!({ "removed": removed })),
        Err(e) => Response::err(Some(id), RpcError::new(codes::INTERNAL_ERROR, e)),
    }
}

/// Whether the AVD in `dir` has the product's warm snapshot (and its record).
fn snapshot_ready(dir: &Path) -> bool {
    tumr_device::emulator::read_record(dir).is_some_and(|r| {
        r.name == tumr_device::emulator::STATE
            && r.calm
            && !r.in_use
            && dir.join("snapshots").join(r.name).is_dir()
    })
}

/// `device.prepare` (AUD-P1-45): boots a profile's emulator once in the background so its warm
/// snapshot exists before the user first switches to it, then stops it again.
pub fn prepare(state: &ApiState, id: Id, p: &CreateDeviceParams) -> Response {
    let Some(prof) =
        tumr_device::catalog::find(&p.profile).and_then(|x| tumr_device::catalog::host(x.id))
    else {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!("unknown profile '{}'", p.profile),
            ),
        );
    };
    let (sdk, api) = match api_level(state, p.api.as_deref()) {
        Ok(v) => v,
        Err(e) => return Response::err(Some(id), e),
    };
    let abi = match abi() {
        Ok(a) => a,
        Err(e) => return Response::err(Some(id), e),
    };
    let info = match tumr_device::avd::ensure(&avd_home(state), &sdk, prof, &api, TAG, abi) {
        Ok(i) => i,
        Err(e) => return Response::err(Some(id), RpcError::new(codes::INTERNAL_ERROR, e)),
    };
    let answer = |status: &str| {
        ok(
            id.clone(),
            &serde_json::json!({ "profile": p.profile, "status": status }),
        )
    };
    if running(state).iter().any(|r| r.avd == info.name) {
        return answer("running");
    }
    if snapshot_ready(Path::new(&info.dir)) {
        return answer("ready");
    }
    let Some(weak) = state.self_ref.get().cloned() else {
        return Response::err(
            Some(id),
            RpcError::new(codes::INTERNAL_ERROR, "no Core handle"),
        );
    };
    let name = info.name.clone();
    let spawned = std::thread::Builder::new()
        .name("tumr-prepare".into())
        .spawn(move || {
            let Some(state) = weak.upgrade() else { return };
            match boot_avd(&state, &info, false, false, None) {
                Ok(b) => {
                    tracing::info!(avd = %name, seconds = b.seconds, saved = b.snapshot_saved, "prepared");
                    // stop it unless the user switched to it meanwhile
                    let in_use = crate::session_api::current(&state)
                        .is_some_and(|s| s.avd == name);
                    if !in_use {
                        stop_avd_background(&state, &name);
                    }
                }
                Err(e) => tracing::warn!(avd = %name, error = %e.message, "preparing failed"),
            }
        });
    match spawned {
        Ok(_) => answer("preparing"),
        Err(e) => Response::err(
            Some(id),
            RpcError::new(codes::INTERNAL_ERROR, e.to_string()),
        ),
    }
}

pub fn create(state: &ApiState, id: Id, p: &CreateDeviceParams) -> Response {
    let Some(prof) = tumr_device::catalog::find(&p.profile) else {
        let ids: Vec<&str> = tumr_device::catalog::PROFILES
            .iter()
            .map(|x| x.id)
            .collect();
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                    "unknown profile '{}'; choose one of {}",
                    p.profile,
                    ids.join(", ")
                ),
            ),
        );
    };
    let (sdk, api) = match api_level(state, p.api.as_deref()) {
        Ok(v) => v,
        Err(e) => return Response::err(Some(id), e),
    };
    let abi = match abi() {
        Ok(a) => a,
        Err(e) => return Response::err(Some(id), e),
    };
    match tumr_device::avd::ensure(&avd_home(state), &sdk, prof, &api, TAG, abi) {
        Ok(info) => {
            tracing::info!(avd = %info.name, profile = prof.id, api = %api, "AVD ready");
            ok(id, &info)
        }
        Err(e) => Response::err(Some(id), RpcError::new(codes::INTERNAL_ERROR, e)),
    }
}

/// Resolves profile + API to the AVD (created lazily).
pub(crate) fn resolve_avd(
    state: &ApiState,
    profile: &str,
    api: Option<&str>,
) -> Result<tumr_device::avd::AvdInfo, RpcError> {
    // SNAP-003: compact and large are shown on the standard phone's emulator; DEVP-02: so are
    // the user's own fast sizes. Exact sizes: the shared `custom` emulator with this screen
    let custom = crate::custom_sizes::find(&state.data_root, profile);
    if let Some(c) = custom.as_ref().filter(|c| c.exact) {
        return exact_avd(state, c, api);
    }
    let profile = if custom.is_some() {
        "standard"
    } else {
        profile
    };
    let Some(prof) = tumr_device::catalog::host(profile) else {
        let ids: Vec<&str> = tumr_device::catalog::PROFILES
            .iter()
            .map(|x| x.id)
            .collect();
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!(
                "unknown profile '{profile}'; choose one of {}",
                ids.join(", ")
            ),
        ));
    };
    let (sdk, api) = api_level(state, api)?;
    tumr_device::avd::ensure(&avd_home(state), &sdk, prof, &api, TAG, abi()?)
        .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e))
}

/// DEVP-02: the shared exact emulator, its hardware definition set to `c`'s screen. When it
/// runs with another screen it is stopped first, so the next boot starts with the new one.
fn exact_avd(
    state: &ApiState,
    c: &crate::custom_sizes::CustomSize,
    api: Option<&str>,
) -> Result<tumr_device::avd::AvdInfo, RpcError> {
    let (sdk, api) = api_level(state, api)?;
    let home = avd_home(state);
    let screen = |dir: &str| {
        std::fs::read_to_string(Path::new(dir).join("config.ini"))
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("hw.lcd."))
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    let old = screen(&tumr_device::avd::info(&home, crate::custom_sizes::EXACT_AVD, &api).dir);
    let info = tumr_device::avd::ensure(&home, &sdk, &c.exact_profile(), &api, TAG, abi()?)
        .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e))?;
    if old != screen(&info.dir) && running(state).iter().any(|r| r.avd == info.name) {
        tracing::info!(avd = %info.name, size = %c.size_label(), "restarting the exact emulator with the new screen");
        stop_avd(state, &info.name);
    }
    Ok(info)
}

/// SNAP-003: sets the screen size and density for `profile` on its (shared) emulator: another
/// size for compact and large, the emulator's own for standard. Profiles with their own emulator
/// are left alone. `adb shell wm` takes about a second; the running app gets a configuration
/// change and stays. Returns the command applied, or the error.
pub(crate) fn apply_display(
    state: &ApiState,
    serial: &str,
    profile: &str,
) -> Option<Result<String, String>> {
    let cmd = match crate::custom_sizes::find(&state.data_root, profile) {
        Some(s) => s.display_command(),
        None => tumr_device::catalog::display_command(profile)?,
    };
    // USB-702: a display override is an emulator profile; on a phone it would change a setting
    if !serial.starts_with("emulator-") {
        return Some(Err("display sizes apply to emulators only".into()));
    }
    let done = tumr_device::adb::shell(state.adb_port, serial, &cmd);
    if done.is_ok() {
        let size = match crate::custom_sizes::find(&state.data_root, profile) {
            Some(c) => (!c.exact).then_some((c.width, c.height)),
            None => tumr_device::catalog::display_on_host(profile)
                .flatten()
                .map(|p| (p.width, p.height)),
        };
        let mut all = sizes();
        all.retain(|(s, _)| s != serial);
        all.extend(size.map(|s| (serial.to_string(), s)));
    }
    Some(done.map(|_| cmd).map_err(|e| e.to_string()))
}

/// TB-148: emulators that show another size than their own screen has, and which.
static SIZES: std::sync::Mutex<Vec<(String, (u32, u32))>> = std::sync::Mutex::new(Vec::new());

fn sizes() -> std::sync::MutexGuard<'static, Vec<(String, (u32, u32))>> {
    SIZES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// The size this emulator shows, when it is not its own.
pub(crate) fn other_size(serial: &str) -> Option<(u32, u32)> {
    sizes().iter().find(|(s, _)| s == serial).map(|(_, z)| *z)
}

/// What a started emulator shows, whatever its saved state held (TB-146: after every start).
pub(crate) fn set_screen(state: &ApiState, r: &tumr_device::emulator::BootReport, profile: &str) {
    // SNAP-003: the shared emulator keeps the last size it was set to: set it for this profile
    if let Some(Err(e)) = apply_display(state, &r.serial, profile) {
        tracing::warn!(profile, error = %e, "setting the screen size failed");
    }
    // AUD-P1-41: a foldable starts open flat on its inner screen
    let g = r
        .grpc_port
        .map(|port| tumr_device::grpc::Emulator::new(port, r.grpc_token.clone()));
    crate::fold_api::on_boot(state, &r.serial, &r.avd, g.as_ref());
}

/// Removes the AVD from the "booting" set when the boot ends (also on panic).
struct BootGuard<'a> {
    state: &'a ApiState,
    name: String,
}

impl Drop for BootGuard<'_> {
    fn drop(&mut self) {
        self.state
            .booting
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.name);
    }
}

pub fn boot(state: &ApiState, id: Id, p: &BootDeviceParams) -> Response {
    let avd = match resolve_avd(state, &p.profile, p.api.as_deref()) {
        Ok(a) => a,
        Err(e) => return Response::err(Some(id), e),
    };
    match boot_avd(state, &avd, p.cold, p.window, p.gpu.as_deref()) {
        Ok(r) => {
            set_screen(state, &r, &p.profile);
            ok(id, &r)
        }
        Err(e) => Response::err(Some(id), e),
    }
}

/// The emulator's environment: TUMR's recipe, with the proxy (TB-42). Behind a company proxy
/// the emulator sends its guest traffic through it, so the app reaches the internet. Its
/// connections to this PC do not depend on it: Expo and web apps use `127.0.0.1` / `localhost`
/// through `adb reverse`, and a bare React Native app is pointed at `localhost` too (it would
/// ask `10.0.2.2`, which goes through the proxy: TB-38). Never set a proxy variable empty: an
/// empty `HTTP_PROXY` cuts the emulator off from this PC.
fn emulator_env(
    ctx: &tumr_env::ScanContext,
    sel: &tumr_env::recipe::Selection,
) -> std::collections::HashMap<String, String> {
    tumr_env::recipe::child_env(ctx, sel)
}

/// TB-28: the app of a run is on this emulator.
pub(crate) fn note_app(state: &ApiState, avd: &str, package: &str) {
    let dir = avd_home(state).join(format!("{avd}.avd"));
    tumr_device::emulator::note_app(&dir, package);
}

/// TB-160: a stop answers at once, and the emulator saves its state afterwards (the median of 350 stops
/// was 42 to 50 s). What others want of it meanwhile.
#[derive(Debug, Default)]
pub(crate) struct Ending(
    std::sync::atomic::AtomicU8,
    /// TB-161: it ends when its state is saved, and does not sleep first.
    std::sync::atomic::AtomicBool,
);

impl Ending {
    const WANTED: u8 = 1;
    const HURRY: u8 = 2;

    /// Somebody starts it again: it need not end.
    fn want_back(&self) {
        // one that has to end now stays so
        let _ = self.0.compare_exchange(
            0,
            Self::WANTED,
            std::sync::atomic::Ordering::SeqCst,
            std::sync::atomic::Ordering::SeqCst,
        );
    }

    /// It has to be gone soon: TUMR ends, or another emulator needs the room.
    fn hurry(&self) {
        self.0
            .store(Self::HURRY, std::sync::atomic::Ordering::SeqCst);
    }

    fn no_sleep(&self) {
        self.1.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    /// Whether it may go on sleeping.
    fn sleeps(&self) -> bool {
        self.undisturbed() && !self.1.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn undisturbed(&self) -> bool {
        self.0.load(std::sync::atomic::Ordering::SeqCst) == 0
    }

    /// Whether it goes back to work after its saving ended with `saved`.
    fn goes_back(&self, saved: &Result<(), String>) -> bool {
        let usable = saved.as_ref().map_or_else(
            |e| e == tumr_device::emulator::NOT_ASKED_ANY_MORE,
            |()| true,
        );
        usable && self.0.load(std::sync::atomic::Ordering::SeqCst) == Self::WANTED
    }
}

fn endings(
    state: &ApiState,
) -> std::sync::MutexGuard<'_, std::collections::HashMap<String, std::sync::Arc<Ending>>> {
    state
        .endings
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Whether this emulator was stopped and still sleeps, or writes or tries out its state.
pub(crate) fn is_ending(state: &ApiState, name: &str) -> bool {
    endings(state).contains_key(name)
}

/// Waits until none of the `names` is ending any more, at most `limit`.
fn wait_for_endings(state: &ApiState, names: &[String], limit: Duration) {
    let start = std::time::Instant::now();
    while names.iter().any(|n| endings(state).contains_key(n)) && start.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// TB-161: so much memory has to be free when a stopped emulator goes to sleep with its own 5 GB, and so
/// much while it sleeps: builds come first.
const FREE_TO_SLEEP: u64 = 6 << 30;
const FREE_ASLEEP: u64 = 3 << 30;

/// Whether a stopped emulator may sleep with `free` bytes of memory (0: not known).
fn may_sleep(minutes: u32, free: u64) -> bool {
    minutes > 0 && free >= FREE_TO_SLEEP
}

/// TB-161: a stopped emulator sleeps instead of ending, so that it is back within seconds. Returns whether
/// it is wanted again, or `None` when it is of no use then. Else it has to end, which it does asleep: its
/// state is written from the moment when Android was calm. When the PC is switched off meanwhile, the next
/// start is a full one; apps and data are on the disk.
fn sleep_until_wanted(
    data_root: &Path,
    inst: &tumr_device::emulator::Instance,
    ending: &Ending,
) -> Option<bool> {
    let minutes = tumr_storage::config::Config::load_in(data_root)
        .unwrap_or_default()
        .device
        .sleep_minutes;
    if !ending.sleeps() || !may_sleep(minutes, tumr_device::pc::free_memory()) {
        return Some(false);
    }
    if let Err(e) = inst.sleep() {
        tracing::warn!(error = %e, "the emulator does not go to sleep");
        return Some(false);
    }
    let avd = inst.report.avd.as_str();
    tracing::info!(avd, minutes, "the stopped emulator sleeps");
    let begun = std::time::Instant::now();
    let limit = Duration::from_secs(u64::from(minutes) * 60);
    let mut looked = begun;
    while ending.sleeps() && begun.elapsed() < limit {
        std::thread::sleep(Duration::from_millis(50));
        if looked.elapsed() > Duration::from_secs(5) {
            looked = std::time::Instant::now();
            if !inst.is_running() || tumr_device::pc::free_memory() < FREE_ASLEEP {
                break;
            }
        }
    }
    let wanted = ending.goes_back(&Ok(()));
    let woken = wanted && inst.is_running() && inst.wake();
    tracing::info!(
        avd,
        wanted,
        woken,
        seconds = begun.elapsed().as_secs_f32(),
        "the sleep is over"
    );
    (woken || !wanted).then_some(woken)
}

/// The longest end of one that is asked to hurry, or wanted back: it writes its state, and a trial of it
/// that has begun goes on to its end.
const ENDS: Duration = Duration::from_secs(100);

/// TB-28, TB-160: an emulator of this name that was stopped may still save its state. Its next start
/// takes it back where it can (`cold`: it does not want it, only the end). Others have to be gone
/// first when the PC has no room for two.
fn wait_for_stop(state: &ApiState, name: &str, cold: bool) {
    let (same, others): (Vec<_>, Vec<_>) = endings(state)
        .iter()
        .map(|(n, e)| (n.clone(), e.clone()))
        .partition(|(n, _)| n == name);
    for (_, e) in &same {
        if cold {
            e.hurry();
        } else {
            e.want_back();
        }
    }
    let mut wait: Vec<String> = same.into_iter().map(|(n, _)| n).collect();
    let here = tumr_device::pc::Pc::here().small();
    let (free, slack) = (tumr_device::pc::free_memory(), tumr_device::pc::slack(None));
    if !others.is_empty() && !room_for_two(here, free, slack) {
        for (n, e) in others {
            e.hurry();
            wait.push(n);
        }
    }
    wait_for_endings(state, &wait, ENDS);
    if running(state).iter().any(|r| r.avd == name) {
        return; // it is back
    }
    let process = tumr_device::emulator::process_name(name);
    let start = std::time::Instant::now();
    while state.supervisor.is_running(&process) && start.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// TB-28: what a start tells the developer about apps that are gone.
fn apps_gone_note(apps: &[String]) -> Option<String> {
    (!apps.is_empty()).then(|| {
        format!(
            "the emulator started without {} and its data, because its last state was not saved (PC or emulator switched off, or a cold start); run the project again to install it",
            apps.join(", ")
        )
    })
}

/// Boots an AVD (or returns the running report); shared by `device.boot` and `session.start`.
#[allow(clippy::too_many_lines)] // the start in order: mode, tools, options, result
pub(crate) fn boot_avd(
    state: &ApiState,
    avd: &tumr_device::avd::AvdInfo,
    cold: bool,
    window: bool,
    gpu: Option<&str>,
) -> Result<tumr_device::emulator::BootReport, RpcError> {
    // HW-02: asked for > settings > last successful mode > host
    let mut choice = crate::gpu_mode::choose(state, gpu)?;
    if let Some(r) = running(state).into_iter().find(|r| r.avd == avd.name) {
        if gpu.is_none() || r.gpu == choice.mode {
            return Ok(r);
        }
        // another mode was asked for: the emulator restarts in it
        tracing::info!(avd = %avd.name, from = %r.gpu, to = %choice.mode, "restarting the emulator in another GPU mode");
        stop_avd(state, &avd.name);
    }
    let gpu = choice.mode.clone();
    if !state
        .booting
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(avd.name.clone())
    {
        return Err(RpcError::new(
            codes::BUSY,
            format!("{} is already booting", avd.name),
        ));
    }
    let _guard = BootGuard {
        state,
        name: avd.name.clone(),
    };
    ensure_tracker(state)?;
    wait_for_stop(state, &avd.name, cold);
    if let Some(r) = running(state).into_iter().find(|r| r.avd == avd.name) {
        if !cold && r.gpu == gpu {
            return Ok(r); // TB-160: it had been stopped, and is back
        }
        stop_broken_avd(state, &avd.name);
    }
    let sdk = state.toolchains.join("android-sdk");
    let emulator = sdk.join("emulator").join("emulator.exe");
    if !emulator.is_file() {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            "the Android emulator is not installed yet; run `tumr install` for a project first",
        ));
    }
    tumr_env::recipe::IsolationDirs::under(&state.toolchains)
        .create()
        .map_err(|e| RpcError::new(codes::INTERNAL_ERROR, e.to_string()))?;
    let ctx = tumr_env::ScanContext::from_system(state.toolchains.clone());
    let sel = tumr_env::recipe::Selection {
        android_sdk: Some(sdk),
        adb_port: Some(state.adb_port),
        ..Default::default()
    };
    let mut opts = tumr_device::emulator::BootOptions::new(
        &emulator,
        &avd.name,
        std::path::Path::new(&avd.dir),
        state.adb_port,
    );
    opts.supervisor = state.supervisor.clone();
    opts.ports = state.ports.clone();
    opts.env = emulator_env(&ctx, &sel);
    opts.log_dir = state.data_root.join("logs");
    opts.discovery_dirs = tumr_env::recipe::emulator_discovery_dirs(&ctx);
    // DEVP-02: the exact emulator's screen changes between starts: never from a snapshot
    let exact = avd.profile == crate::custom_sizes::EXACT_AVD;
    if exact {
        let free = tumr_platform::system::disk_space(&state.toolchains).map(|d| d.free_bytes);
        if let Ok(free) = free {
            if free < crate::custom_sizes::EXACT_NEEDS {
                return Err(RpcError::new(
                    codes::UNAVAILABLE,
                    format!(
                        "an exact size needs 6 GB of free disk space while it runs (about 1 GB of it stays); {} GB are free. The fast way needs none",
                        free >> 30
                    ),
                ));
            }
        }
    }
    opts.force_cold = cold || exact;
    if exact {
        opts.save_snapshot = false;
    }
    opts.window = window;
    opts.gpu = gpu;
    // HW-07: a graphics driver update invalidates a `host` snapshot
    opts.gpu_driver =
        tumr_env::capabilities::driver_fingerprint(&tumr_env::capabilities::system_gpus());
    crate::run_api::warn_low_memory(state, crate::run_api::EMULATOR_NEEDS, "the emulator");
    tracing::info!(avd = %avd.name, cold, "booting emulator");
    // DEV-003b: the console token lands in the user profile whatever the environment says
    let token = tumr_device::console::auth_token_file();
    let token_before = token.as_ref().is_some_and(|t| t.is_file());
    let booted = boot_with_fallback(state, &avd.name, &mut opts, &mut choice);
    match booted {
        Ok(inst) => {
            if let Some(t) = &token {
                if tumr_device::console::note_token_created(&state.data_root, t, token_before) {
                    tracing::info!(token = %t.display(), "emulator created its console token file");
                }
            }
            let r = inst.report.clone();
            record_boot(state, &r);
            // TB-141: what TUMR fell back to is counted there, and not simply remembered
            if choice.source != crate::gpu_mode::Source::Fallback {
                crate::gpu_mode::remember(state, &r.gpu);
            }
            *state
                .gpu_choice
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some((r.avd.clone(), choice));
            tracing::info!(
                avd = %r.avd, serial = %r.serial, mode = ?r.mode, gpu = %r.gpu, seconds = r.seconds,
                boot_completed = r.boot_completed_seconds, attempts = r.attempts,
                snapshot_saved = r.snapshot_saved, cold_reason = ?r.cold_reason,
                lit = r.health.lit, "emulator ready"
            );
            tumr_device::emulator::make_audible(state.adb_port, &r.serial, &opts.avd_dir);
            state
                .emulators
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(r.avd.clone(), inst);
            Ok(r)
        }
        Err(e) => {
            crate::render_log::record(state, "boot", Some(&opts.gpu), false, &e);
            tracing::error!(avd = %avd.name, error = %e, "emulator boot failed");
            Err(RpcError::new(codes::INTERNAL_ERROR, e))
        }
    }
}

/// TB-46: how long the focus stays away before the screen counts as frozen: `LOST` checks, one
/// every `CHECK`. An app that opens has no focus for a moment only.
const CHECK: Duration = Duration::from_secs(4);
/// OPT-113: after a look that found everything in order (each one makes Android's window manager
/// stop for a moment).
const CHECK_FINE: Duration = Duration::from_secs(8);
const LOST: u32 = 3;
/// OPT-129: with full processors a slow screen looks like a frozen one: 40 s then.
const LOST_BUSY: u32 = 10;
/// TB-98: questions without an answer in a row, one about every 17 s: under a minute when the
/// emulator's process stands still as well, four minutes when it works.
const SILENT_IDLE: u32 = 3;
const SILENT: u32 = 14;
/// TB-158: questions to Android's window manager without an answer in a row, one about every 12 s,
/// while the shell still answers.
const MUTE: u32 = 4;
const MUTE_BUSY: u32 = 10;
/// After this many repairs in a row without effect the watcher only keeps looking.
const REPAIRS: u32 = 3;

/// TB-98: emulators that do not answer any more, though adb still lists them.
static FROZEN: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn frozen() -> std::sync::MutexGuard<'static, Vec<String>> {
    FROZEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// TB-98: what to say about a running emulator that does not answer.
pub(crate) fn frozen_note(serial: &str) -> Option<String> {
    frozen().iter().any(|s| s == serial).then(|| {
        format!("The emulator {serial} does not answer any more. Start it fresh: `tumr device use standard --cold`")
    })
}

/// TB-158: emulators that answer, but whose screen TUMR found broken, and what is wrong.
static BROKEN: std::sync::Mutex<Vec<(String, &'static str)>> = std::sync::Mutex::new(Vec::new());

/// An app, mostly one opened by hand, is there, but its screen stays black or shows the one before.
const APP_BLACK: &str = "The emulator does not draw the app that is open. A restart helps: your apps and their data stay.";
/// Nothing on the screen moves, and turning it off and on did not help.
const STANDS_STILL: &str =
    "The emulator's screen is frozen. A restart helps: your apps and their data stay.";
const NO_ANSWER: &str =
    "The emulator does not answer any more. A restart helps: your apps and their data stay.";

fn broken() -> std::sync::MutexGuard<'static, Vec<(String, &'static str)>> {
    BROKEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// TB-158: why the person should restart this emulator now; `None` while all is well. TUMR restarts
/// it by itself only for a project it runs: an app opened by hand may be black on purpose.
pub(crate) fn restart_note(serial: &str) -> Option<&'static str> {
    if frozen().iter().any(|s| s == serial) {
        return Some(NO_ANSWER);
    }
    broken().iter().find(|(s, _)| s == serial).map(|(_, w)| *w)
}

/// Notes that the emulator has just started (`Some`: whether from a saved state), or takes that note.
fn new_start(serial: &str, warm: Option<bool>) -> Option<bool> {
    static NEW: std::sync::Mutex<Vec<(String, bool)>> = std::sync::Mutex::new(Vec::new());
    let mut all = NEW
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let old = all.iter().position(|(s, _)| s == serial);
    let old = old.map(|i| all.swap_remove(i).1);
    all.extend(warm.map(|w| (serial.to_string(), w)));
    old
}

/// A full start of this emulator, and `package` again on it.
fn start_over(state: &ApiState, avd: &str, package: &str) {
    let session =
        crate::session_api::current(state).filter(|s| s.avd == avd && s.state.is_active());
    let done = if let Some(s) = session {
        let p = tumr_api::methods::StartSessionParams {
            profile: s.profile,
            device: None,
            api: None,
            cold: true,
            apk: None,
            package: Some(package.to_string()),
            gpu: None,
        };
        crate::session_api::ensure_device(state, &p).map_err(|e| e.message)
    } else {
        stop_broken_avd(state, avd);
        let size = avd
            .strip_prefix("tumr_")
            .and_then(|a| a.split("_api").next())
            .unwrap_or("standard");
        resolve_avd(state, size, None)
            .and_then(|a| boot_avd(state, &a, true, false, None))
            .map_err(|e| e.message)
            .and_then(|r| {
                tumr_device::app::launch(state.adb_port, &r.serial, package, None).map(|_| ())
            })
    };
    if let Err(e) = done {
        tracing::warn!(avd, package, error = %e, "starting over after a bad saved state");
    }
}

/// Sets (`Some`) or ends what [`restart_note`] says; the first time it also goes to the log.
fn advise(state: &ApiState, serial: &str, why: Option<&'static str>) {
    let before = {
        let mut b = broken();
        let old = b.iter().find(|(s, _)| s == serial).map(|(_, w)| *w);
        b.retain(|(s, _)| s != serial);
        b.extend(why.map(|w| (serial.to_string(), w)));
        old
    };
    if let Some(w) = why.filter(|w| before != Some(*w)) {
        tracing::warn!(serial = %serial, "a restart of the emulator is advised: {w}");
        let size = crate::session_api::current(state)
            .filter(|s| s.serial.as_deref() == Some(serial))
            .map_or_else(|| "standard".into(), |s| s.profile);
        say_warning(
            state,
            &format!("{w} \"Restart the emulator\" in the phone window, or `tumr device use {size} --cold`"),
        );
    } else if why.is_none() && before.is_some() {
        tracing::info!(serial = %serial, "the emulator draws again");
    }
}

/// TB-158: looks at each app once it has come to the front, also at one opened by hand.
#[derive(Default)]
struct AppLooks {
    /// TB-161: the first app after a start from a saved state completes that start's short look.
    unproven: Option<std::time::Instant>,
    window: String,
    looks: u32,
    /// The home screen as it was last seen; before that the picture of the start, which shows it
    /// only after a start from a saved state.
    home: Option<tumr_device::health::Health>,
}

impl AppLooks {
    /// The first looks at an app; later ones only while something is wrong with it.
    const LOOKS: u32 = 2;

    /// Whether `window`, in front now, is to be looked at. Not the package: an app that was closed and
    /// opened again between two checks is a new case.
    fn due(&mut self, window: &str, wrong: bool) -> bool {
        if self.window != window {
            (self.window, self.looks) = (window.to_string(), 0);
        }
        self.looks = self.looks.saturating_add(1);
        wrong || self.looks <= Self::LOOKS
    }

    fn look(&mut self, state: &ApiState, serial: &str, window: &str, package: &str) {
        let wrong = broken().iter().any(|(s, _)| s == serial);
        // a run looks at its own app and restarts by itself
        if state.run_turn.try_lock().is_err() || !self.due(window, wrong) {
            return;
        }
        let Some(report) = running(state).into_iter().find(|r| r.serial == serial) else {
            return;
        };
        let black = tumr_device::health::check_app_drawn(state.adb_port, serial)
            .filter(|_| display_black(&report));
        let problem = if package.contains("launcher") {
            // the home screen may of course show itself
            if black.is_none() {
                let time = Duration::from_secs(20);
                let raw = tumr_device::adb::shell_bytes(state.adb_port, serial, "screencap", time);
                self.home = raw
                    .ok()
                    .map(|r| tumr_device::health::assess(&r))
                    .filter(|h| h.ok);
            }
            black
        } else {
            let home = self.home.as_ref().unwrap_or(&report.health);
            black.or_else(|| crate::run_api::home_stays(state.adb_port, serial, home, package))
        };
        if package.contains("launcher") {
            advise(state, serial, problem.map(|_| APP_BLACK));
            return;
        }
        let first = self.unproven.is_some();
        if problem.is_some() || self.looks >= Self::LOOKS {
            self.unproven = None;
        }
        let by_run = state
            .run_info
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .is_some_and(|r| r.serial == serial);
        if problem.is_some() && first && !by_run {
            // the state was bad after all. Not asked: this belongs to the start
            tracing::warn!(
                serial,
                package,
                "the first app is not drawn: the saved state is bad"
            );
            say_warning(
                state,
                "the emulator came back without a picture; TUMR starts it fresh and opens the app again",
            );
            start_over(state, &report.avd, package);
            return;
        }
        advise(state, serial, problem.map(|_| APP_BLACK));
    }

    /// How soon the next look is due.
    fn pause(&self, normal: Duration) -> Duration {
        const SOON: Duration = Duration::from_secs(2);
        let fresh = self
            .unproven
            .is_some_and(|t| t.elapsed() < Duration::from_secs(120));
        if fresh {
            SOON
        } else {
            normal
        }
    }
}

/// TB-98: whether the emulator is frozen: it did not answer `silent` times in a row and its
/// process does nothing, or it has been silent for minutes. A busy one works and answers late.
fn is_frozen(silent: u32, idle: bool) -> bool {
    (silent >= SILENT_IDLE && idle) || silent >= SILENT
}

/// TB-46: turns the screen of TUMR's emulator off and on when it froze, for as long as the
/// emulator runs. One watcher per emulator: after a quick restart the old one goes on.
#[allow(clippy::too_many_lines)] // one step after the other
fn watch_screen(state: &ApiState, serial: String) {
    static WATCHED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
    let watched = || {
        WATCHED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    };
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    if watched().contains(&serial) {
        return;
    }
    watched().push(serial.clone());
    let port = state.adb_port;
    std::thread::spawn(move || {
        let (mut lost, mut failed) = (0, 0);
        let (mut bluetooth, mut healed) = (tumr_device::bluetooth::Watch::default(), false);
        let mut pause = CHECK;
        let mut dialogs = tumr_device::anr::Dialogs::default();
        let news = weak
            .upgrade()
            .map(|s| crate::run_api::AnrNews::new(&s, &serial));
        let (mut silent, mut still) = (0, tumr_device::emulator::Idle::default());
        let (mut apps, mut mute) = (AppLooks::default(), 0);
        loop {
            wait_for_news(apps.pause(pause), news.as_ref());
            let Some(state) = weak.upgrade() else { break };
            if !running(&state).iter().any(|r| r.serial == serial) {
                // taken off first: the new emulator may get the same serial
                watched().retain(|s| *s != serial);
                frozen().retain(|s| *s != serial);
                broken().retain(|(s, _)| *s != serial);
                if has_crashed(&serial) {
                    crate::run_api::recover_frozen(&state, &serial);
                }
                return;
            }
            if let Some(warm) = new_start(&serial, None) {
                apps.unproven = warm.then(std::time::Instant::now);
            }
            let tumr_device::focus::Look {
                focus,
                bluetooth: pid,
                app,
            } = tumr_device::focus::look(port, &serial);
            if focus == tumr_device::focus::Focus::Unknown && !answers(port, &serial) {
                silent += 1;
                let idle = emulator_pid(&state, &serial).is_some_and(|p| still.hangs(p));
                if is_frozen(silent, idle) && frozen_note(&serial).is_none() {
                    frozen().push(serial.clone());
                    tracing::warn!(serial = %serial, silent, idle, "the emulator does not answer any more");
                    say_warning(&state, &frozen_note(&serial).unwrap_or_default());
                    // nothing is lost: it takes no processor time and never came back
                    if idle && crate::run_api::recover_frozen(&state, &serial) {
                        (silent, still) = (0, tumr_device::emulator::Idle::default());
                        frozen().retain(|s| *s != serial);
                    }
                }
                pause = CHECK;
                continue;
            }
            (silent, still) = (0, tumr_device::emulator::Idle::default());
            if frozen_note(&serial).is_some() {
                frozen().retain(|s| *s != serial);
                say_warning(&state, "the emulator answers again");
            }
            pause = if focus == tumr_device::focus::Focus::Fine {
                CHECK_FINE
            } else {
                CHECK
            };
            if bluetooth.see(pid, std::time::Instant::now()) {
                heal_bluetooth(&state, &serial, !healed);
                healed = true;
            }
            match focus {
                tumr_device::focus::Focus::Lost => lost += 1,
                tumr_device::focus::Focus::Fine => {
                    (lost, failed) = (0, 0);
                    if restart_note(&serial) == Some(STANDS_STILL) {
                        advise(&state, &serial, None);
                    }
                    if let Some((window, package)) = app {
                        apps.look(&state, &serial, &window, &package);
                    }
                }
                tumr_device::focus::Focus::Dialog => {
                    (lost, mute) = (0, 0);
                    crate::diag_api::answer_system_anr(&state.diag, port, &serial, &mut dialogs);
                    continue;
                }
                // the shell answers, but Android's window manager does not
                tumr_device::focus::Focus::Unknown => {
                    mute += 1;
                    let busy = tumr_device::pc::slack(emulator_pid(&state, &serial))
                        >= tumr_device::pc::BUSY;
                    if mute >= if busy { MUTE_BUSY } else { MUTE } {
                        advise(&state, &serial, Some(STANDS_STILL));
                    }
                    continue;
                }
            }
            mute = 0;
            if lost < LOST || failed >= REPAIRS {
                continue;
            }
            let busy = tumr_device::load::now(port, &serial)
                .is_some_and(tumr_device::load::Load::busy)
                || tumr_device::pc::slack(emulator_pid(&state, &serial)) >= tumr_device::pc::BUSY;
            if busy && lost < LOST_BUSY {
                continue;
            }
            // TB-149: a frozen screen stands still; one that moves only takes its time
            if picture_moves(&state, &serial) {
                lost = 0;
                continue;
            }
            lost = 0;
            let ok = tumr_device::focus::revive(port, &serial);
            failed += u32::from(!ok);
            tracing::warn!(serial = %serial, ok, "frozen emulator screen: turned off and on");
            if ok {
                say_warning(
                    &state,
                    "the emulator's screen was frozen; TUMR turned it off and on, and it works again",
                );
            }
            advise(&state, &serial, (!ok).then_some(STANDS_STILL));
        }
        frozen().retain(|s| *s != serial);
        broken().retain(|(s, _)| *s != serial);
        watched().retain(|s| *s != serial);
    });
}

/// Whether the emulator's own display is black as well. Android's screenshot alone is not enough: it
/// leaves out the windows of apps that forbid screenshots, such as a bank's.
fn display_black(r: &tumr_device::emulator::BootReport) -> bool {
    r.grpc_port
        .map(|p| tumr_device::grpc::Emulator::new(p, r.grpc_token.clone()))
        .and_then(|g| g.screenshot_rgba().ok())
        .is_some_and(|(pixels, w, h)| !tumr_device::health::assess_pixels(w, h, &pixels).ok)
}

/// Whether the emulator's picture changes within two seconds.
fn picture_moves(state: &ApiState, serial: &str) -> bool {
    let Some(r) = running(state).into_iter().find(|r| r.serial == serial) else {
        return false;
    };
    let Some(g) = r
        .grpc_port
        .map(|p| tumr_device::grpc::Emulator::new(p, r.grpc_token.clone()))
    else {
        return false;
    };
    let look = || g.screenshot_rgba().ok().map(|(pixels, ..)| pixels);
    let first = look();
    std::thread::sleep(Duration::from_secs(2));
    first.is_some() && first != look()
}

/// Waits for `pause`; TB-138: shorter when Android's log tells that something does not respond.
fn wait_for_news(pause: Duration, news: Option<&crate::run_api::AnrNews>) {
    let begun = std::time::Instant::now();
    while begun.elapsed() < pause {
        std::thread::sleep(Duration::from_secs(1));
        if news.is_some_and(crate::run_api::AnrNews::told) {
            break;
        }
    }
}

/// Whether the device's shell says anything at all within 5 s.
fn answers(port: u16, serial: &str) -> bool {
    tumr_device::adb::shell_bytes(port, serial, "echo 1", Duration::from_secs(5)).is_ok()
}

fn emulator_pid(state: &ApiState, serial: &str) -> Option<u32> {
    let map = state
        .emulators
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    map.values().find(|i| i.report.serial == serial)?.pid()
}

fn say_warning(state: &ApiState, text: &str) {
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .log("tumr", 'W', None, None, text);
}

/// TB-73: ends the crash loop of an emulator's Bluetooth service; the second time (`on` is false)
/// Bluetooth stays off.
fn heal_bluetooth(state: &ApiState, serial: &str, on: bool) {
    tumr_device::bluetooth::switch_off(state.adb_port, serial, on);
    tracing::warn!(serial = %serial, on, "the emulator's Bluetooth service kept crashing");
    let text = if on {
        "Bluetooth on the emulator kept crashing, which makes Android slow; TUMR switched it off and on"
    } else {
        "Bluetooth on the emulator crashed again and again; TUMR switched it off, so Android stays quick. Switch it on in the emulator's settings if your app needs it"
    };
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .log("tumr", 'W', None, None, text);
}

/// HW-09: a successful boot in the render-check history.
fn record_boot(state: &ApiState, r: &tumr_device::emulator::BootReport) {
    new_start(
        &r.serial,
        Some(r.mode == tumr_device::emulator::BootMode::Warm),
    );
    watch_screen(state, r.serial.clone());
    if let Some(note) = apps_gone_note(&r.apps_gone) {
        crate::run_api::say(state, &note);
    }
    // HW-12: what the emulator really used; `host` silently ending up in software means an
    // emulator update or a driver problem changed the rules
    let renderer = std::fs::read_to_string(&r.log)
        .ok()
        .and_then(|t| tumr_device::emulator::renderer_in_log(&t));
    let fell_back = r.gpu == "host" && renderer.as_deref().is_some_and(|x| x != "host");
    crate::render_log::record(
        state,
        "boot",
        Some(&r.gpu),
        !fell_back,
        &format!(
            "{:?} boot in {:.1} s, renderer {}{}, screen lit {:.0} %{}",
            r.mode,
            r.seconds,
            renderer.as_deref().unwrap_or("unknown"),
            if fell_back {
                " (asked for the graphics card, the emulator chose software)"
            } else {
                ""
            },
            r.health.lit * 100.0,
            r.cold_reason
                .as_deref()
                .map(|c| format!(" ({c})"))
                .unwrap_or_default()
        ),
    );
}

/// HW-01: boots; when the graphics card did not draw even after a cold boot and the mode was
/// TUMR's own choice, boots again with software graphics and says so in Problems.
fn boot_with_fallback(
    state: &ApiState,
    avd: &str,
    opts: &mut tumr_device::emulator::BootOptions,
    choice: &mut crate::gpu_mode::Choice,
) -> Result<tumr_device::emulator::Instance, String> {
    let booted = tumr_device::emulator::boot(opts);
    let Err(e) = &booted else { return booted };
    let Some(sw) = crate::gpu_mode::fallback(choice) else {
        return booted;
    };
    if !e.starts_with(tumr_device::emulator::RENDER_FAILED) {
        return booted;
    }
    tracing::warn!(avd = %avd, from = %choice.mode, error = %e, "the graphics card did not draw; booting with software graphics");
    crate::render_log::record(state, "boot", Some(&choice.mode), false, e);
    opts.gpu = sw.to_string();
    opts.force_cold = true;
    *choice = crate::gpu_mode::Choice {
        mode: sw.to_string(),
        source: crate::gpu_mode::Source::Fallback,
    };
    let again = tumr_device::emulator::boot(opts);
    if again.is_ok() {
        crate::gpu_mode::note_fallback(state);
    }
    again
}

/// Saves the state of an AVD's emulator (TB-28: apps and data stay) and stops it; returns whether
/// it was running.
pub(crate) fn stop_avd(state: &ApiState, name: &str) -> bool {
    stop_avd_as(state, name, true)
}

/// Stops an emulator that no longer draws: its state is not worth keeping.
pub(crate) fn stop_broken_avd(state: &ApiState, name: &str) -> bool {
    stop_avd_as(state, name, false)
}

/// Takes an emulator out of the running ones, to stop it.
fn take_emulator(state: &ApiState, name: &str) -> Option<tumr_device::emulator::Instance> {
    state
        .emulators
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(name)
}

fn stop_instance(inst: tumr_device::emulator::Instance, name: &str, keep: bool) {
    let start = std::time::Instant::now();
    let kept = if keep {
        inst.stop_keeping()
    } else {
        inst.stop_broken();
        Err("it no longer drew".into())
    };
    let (saved, why) = (kept.is_ok(), kept.err());
    tracing::info!(avd = %name, saved, why, seconds = start.elapsed().as_secs_f32(), "emulator stopped");
}

fn stop_avd_as(state: &ApiState, name: &str, keep: bool) -> bool {
    let inst = take_emulator(state, name);
    let stopped = inst.is_some();
    if let Some(i) = inst {
        // the phone windows wait for the next device instead of asking the one that stops
        crate::preview_api::refresh_target(state);
        stop_instance(i, name, keep);
        drop_exact_snapshot(state, name);
    }
    stopped
}

/// DEVP-02: the emulator saves its own quick-start snapshot (about 4 GB) when it stops, even
/// with `-no-snapshot-save`; the exact emulator never starts from one (its screen changes), so
/// it is deleted right after every stop.
fn drop_exact_snapshot(state: &ApiState, name: &str) {
    if name.starts_with(&format!("tumr_{}_", crate::custom_sizes::EXACT_AVD)) {
        let dir = avd_home(state).join(format!("{name}.avd"));
        let freed = tumr_device::emulator::prune_state(&dir);
        tracing::info!(avd = %name, freed, "exact emulator: quick-start snapshot deleted");
    }
}

/// TB-147: the emulator that shows a size: compact, large and the user's fast sizes are the standard
/// one, all exact sizes share one. `None`: there is no such size.
fn emulator_of(data_root: &Path, profile: &str) -> Option<&'static str> {
    if profile == crate::custom_sizes::EXACT_AVD {
        return Some(crate::custom_sizes::EXACT_AVD);
    }
    match crate::custom_sizes::find(data_root, profile) {
        Some(c) if c.exact => Some(crate::custom_sizes::EXACT_AVD),
        Some(_) => Some("standard"),
        None => tumr_device::catalog::host(profile).map(|h| h.id),
    }
}

pub fn stop(state: &ApiState, id: Id, p: &StopDeviceParams) -> Response {
    let Some(emulator) = emulator_of(&state.data_root, &p.profile) else {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                format!(
                    "unknown size '{}'; `tumr device profiles` lists them",
                    p.profile
                ),
            ),
        );
    };
    let name = match api_level(state, p.api.as_deref()) {
        Ok((_, api)) => tumr_device::avd::avd_name(emulator, &api),
        Err(e) => return Response::err(Some(id), e),
    };
    let mut stopped = stop_avd_background(state, &name);
    if p.now {
        // also one that sleeps already
        if let Some(e) = endings(state).get(&name) {
            e.no_sleep();
            stopped = true;
        }
    }
    ok(
        id,
        // TB-160: `saving`: its state is written after this answer
        &serde_json::json!({ "avd": name, "stopped": stopped, "saving": stopped }),
    )
}

/// So much memory should be free when two emulators overlap for a moment.
const FOR_TWO: u64 = 8 << 30;

/// Whether the PC has room for the end of one emulator beside the start of another.
fn room_for_two(small: bool, free: u64, slack: f64) -> bool {
    !small && (free == 0 || free >= FOR_TWO) && slack < tumr_device::pc::BUSY
}

/// TB-142: the emulator of the size before is saved (about 4 GB) and stopped. With enough room that
/// happens beside the start of the next one; else first the one, then the other: together they made
/// each other late, and Android's own parts with them.
pub(crate) fn stop_for_switch(state: &ApiState, name: &str, from: &str, to: &str) {
    let pid = running(state)
        .iter()
        .find(|r| r.avd == name)
        .and_then(|r| emulator_pid(state, &r.serial));
    let small = tumr_device::pc::Pc::here().small();
    let (free, slack) = (tumr_device::pc::free_memory(), tumr_device::pc::slack(pid));
    if room_for_two(small, free, slack) {
        stop_avd_background(state, name);
        return;
    }
    tracing::info!(
        small,
        free_mb = free >> 20,
        slack,
        "one emulator after the other"
    );
    crate::run_api::say(
        state,
        &format!("the PC is busy: saving {from} first, then {to} starts"),
    );
    stop_avd(state, name);
}

/// Takes the AVD's emulator out of the running set and stops it on a background thread (a device
/// switch boots the next one meanwhile).
///
/// TB-160: also every stop that a person asks for: the answer comes at once. A start of the same one
/// meanwhile gets it back instead of waiting for its end ([`wait_for_stop`]).
pub(crate) fn stop_avd_background(state: &ApiState, name: &str) -> bool {
    let ending = std::sync::Arc::new(Ending::default());
    let mut inst = {
        // both at once: a start that comes now finds it in one of the two
        let mut all = endings(state);
        let Some(inst) = take_emulator(state, name) else {
            return false;
        };
        all.insert(name.to_string(), ending.clone());
        inst
    };
    let Some(state) = state.self_ref.get().and_then(std::sync::Weak::upgrade) else {
        stop_instance(inst, name, true);
        drop_exact_snapshot(state, name);
        endings(state).remove(name);
        return true;
    };
    let name = name.to_string();
    crate::preview_api::refresh_target(&state);
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let ready = inst.ready_in_peace(&|| ending.undisturbed());
        let mut back = ending.goes_back(&ready) && inst.is_running();
        let (mut asked, mut fit) = (start, true);
        if !back && ready.is_ok() && inst.is_running() {
            let slept = sleep_until_wanted(&state.data_root, &inst, &ending);
            (back, fit) = (slept == Some(true), slept.is_some());
            asked = std::time::Instant::now();
        }
        let seconds = asked.elapsed().as_secs_f64();
        if back {
            inst.given_back(ready.is_ok(), seconds);
            let serial = inst.report.serial.clone();
            tracing::info!(avd = %name, ready = ready.is_ok(), seconds, "the stopped emulator is wanted again: it goes on");
            state
                .emulators
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .insert(name.clone(), inst);
            watch_screen(&state, serial);
        } else {
            let saved = match ready {
                Ok(()) if fit => inst.end_saved(&|| ending.undisturbed()),
                other => {
                    // the state from before is older than what the apps have written since
                    inst.stop_broken();
                    other.and(Err("it did not wake up".into()))
                }
            };
            let why = saved.as_ref().err();
            tracing::info!(avd = %name, saved = saved.is_ok(), why, seconds = start.elapsed().as_secs_f32(), "emulator stopped");
            drop_exact_snapshot(&state, &name);
        }
        endings(&state).remove(&name);
    });
    true
}

/// Stops every emulator the product started (Core shutdown).
pub fn stop_all(state: &ApiState) {
    let names: Vec<String> = state
        .emulators
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    let all: Vec<_> = names
        .into_iter()
        .filter_map(|n| take_emulator(state, &n).map(|i| (n, i)))
        .collect();
    let ending: Vec<String> = endings(state)
        .iter()
        .map(|(n, e)| {
            e.hurry();
            n.clone()
        })
        .collect();
    // side by side: each may take some seconds to save
    std::thread::scope(|s| {
        for (name, inst) in all {
            s.spawn(move || {
                stop_instance(inst, &name, true);
                drop_exact_snapshot(state, &name);
            });
        }
    });
    wait_for_endings(state, &ending, ENDS);
}

#[cfg(test)]
mod usb_tests {
    use super::{
        frozen_note, is_frozen, may_sleep, new_start, restart_note, AppLooks, Ending, APP_BLACK,
        BROKEN,
    };

    /// TB-160
    #[test]
    fn a_stopped_emulator_goes_back_only_when_wanted_and_in_order() {
        let (ok, early) = (
            Ok(()),
            Err(tumr_device::emulator::NOT_ASKED_ANY_MORE.to_string()),
        );
        let bad = Err("its screen did not draw".to_string());
        let e = Ending::default();
        assert!(e.undisturbed() && !e.goes_back(&ok), "nobody asked");
        e.want_back();
        assert!(!e.undisturbed(), "the waiting ends");
        assert!(e.goes_back(&ok) && e.goes_back(&early));
        assert!(!e.goes_back(&bad), "a broken one is started fresh");
        e.hurry();
        assert!(!e.goes_back(&ok), "TUMR ends");
        e.want_back();
        assert!(!e.goes_back(&ok), "and that stays");

        // TB-161
        let e = Ending::default();
        assert!(e.sleeps());
        e.no_sleep();
        assert!(!e.sleeps() && e.undisturbed(), "its state is still saved");
        let gb = 1u64 << 30;
        assert!(
            may_sleep(15, 8 * gb) && !may_sleep(0, 8 * gb),
            "switched off"
        );
        assert!(
            !may_sleep(15, 4 * gb) && !may_sleep(15, 0),
            "the PC needs it"
        );
    }

    /// TB-161
    #[test]
    fn a_new_start_is_noted_once() {
        assert_eq!(new_start("emulator-161", None), None);
        new_start("emulator-161", Some(true));
        new_start("emulator-161", Some(false));
        assert_eq!(new_start("emulator-161", None), Some(false), "the last one");
        assert_eq!(new_start("emulator-161", None), None);
    }

    /// TB-158
    #[test]
    fn each_app_in_front_is_looked_at_and_a_broken_screen_is_told() {
        let mut a = AppLooks::default();
        assert!(a.due("com.x", false) && a.due("com.x", false));
        assert!(!a.due("com.x", false), "it drew: enough");
        assert!(a.due("com.x", true), "until it draws again");
        assert!(a.due("com.y", false), "another app");
        assert!(a.due("com.x", false), "opened again");

        assert_eq!(restart_note("emulator-158"), None);
        BROKEN
            .lock()
            .unwrap()
            .push(("emulator-158".into(), APP_BLACK));
        assert_eq!(restart_note("emulator-158"), Some(APP_BLACK));
        BROKEN.lock().unwrap().retain(|(s, _)| s != "emulator-158");
    }

    /// TB-147
    #[test]
    fn every_size_names_the_emulator_that_shows_it() {
        let root = std::env::temp_dir().join(format!("tumr-emulator-of-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let add = |name: &str, exact| {
            let s = crate::custom_sizes::CustomSize {
                name: name.into(),
                width: 1080,
                height: 2424,
                density: 420,
                diagonal_in: None,
                exact,
            };
            crate::custom_sizes::add(&root, s).unwrap();
        };
        add("quick", false);
        add("own", true);
        let of = |p: &str| super::emulator_of(&root, p);
        assert_eq!(of("compact"), Some("standard"));
        assert_eq!(of("large"), Some("standard"));
        assert_eq!(of("fold"), Some("fold"));
        assert_eq!(of("custom-quick"), Some("standard"));
        assert_eq!(of("custom-own"), Some("custom"));
        assert_eq!((of("custom-none"), of("huge")), (None, None));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// TB-142
    #[test]
    fn two_emulators_overlap_only_with_room() {
        let gb = |n: u64| n << 30;
        assert!(super::room_for_two(false, gb(16), 1.0));
        assert!(super::room_for_two(false, 0, 1.0), "memory not known");
        assert!(!super::room_for_two(true, gb(16), 1.0));
        assert!(!super::room_for_two(false, gb(6), 1.0));
        assert!(!super::room_for_two(false, gb(16), 2.0), "a build runs");
    }

    #[test]
    fn a_frozen_emulator_is_told_from_a_busy_one() {
        assert!(!is_frozen(2, true), "a moment without an answer");
        assert!(is_frozen(3, true));
        assert!(!is_frozen(10, false), "busy: it works, and answers late");
        assert!(is_frozen(14, false));
        assert_eq!(frozen_note("emulator-1"), None);
    }

    #[test]
    fn gone_apps_are_named() {
        assert_eq!(super::apps_gone_note(&[]), None);
        let n = super::apps_gone_note(&["com.x.a".into(), "com.x.b".into()]).unwrap();
        assert!(
            n.contains("com.x.a, com.x.b") && n.contains("its data"),
            "{n}"
        );
    }

    #[test]
    fn an_emulator_given_as_a_phone_names_profile() {
        // TB-22: it said "plug it in (USB debugging on)"
        let m = super::emulator_named_as_phone("emulator-5554").unwrap();
        assert!(
            m.contains("--profile standard") && !m.contains("plug"),
            "{m}"
        );
        let m = super::emulator_named_as_phone("tablet").unwrap();
        assert!(m.contains("--profile tablet"), "{m}");
        assert_eq!(super::emulator_named_as_phone("d-0123456789ab"), None);
    }

    use super::{held_usb_phones, key_note, usb_notes};
    use tumr_device::adb::Device;
    use tumr_device::auth::KeyState;
    use tumr_device::foreign::{Coexistence, ForeignServer};
    use tumr_device::tracker::Snapshot;

    fn dev(serial: &str, state: &str) -> Device {
        Device {
            serial: serial.into(),
            state: state.into(),
            product: None,
            model: None,
            device: None,
            transport_id: None,
            usb: None,
        }
    }

    #[test]
    fn notes_say_what_tumr_does_with_phones() {
        let mut s = Snapshot {
            devices: vec![dev("emulator-5554", "device"), dev("PHONE4f2c", "detached")],
            ..Snapshot::default()
        };
        assert_eq!(
            held_usb_phones(&s),
            0,
            "emulators and detached phones are not held"
        );
        let n = usb_notes(&s, &Coexistence::default());
        assert!(n[0].contains("left 1 phone(s) free"), "{n:?}");
        // the fallback: this adb cannot detach → replug guidance (USB-D12 c)
        s.devices = vec![dev("PHONE4f2c", "device")];
        s.detach_unsupported = true;
        assert_eq!(held_usb_phones(&s), 1);
        let n = usb_notes(&s, &Coexistence::default());
        assert!(n[0].contains("unplug and replug"), "{n:?}");
        assert!(!n[0].contains("PHONE4f2c"), "no serial in notes");
        // another server's devices are left alone (USB-D2 wording: "another ADB server")
        let c = Coexistence {
            servers: vec![ForeignServer {
                port: 5037,
                protocol: 41,
                devices: 1,
            }],
            adb_processes: 2,
        };
        let n = usb_notes(&Snapshot::default(), &c);
        // USB-103-Q1: the key note
        let present = KeyState::Present {
            fingerprint: "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89".into(),
        };
        assert_eq!(key_note(Some(&present), Some(&present)), None);
        let created = key_note(Some(&KeyState::Missing), Some(&present)).unwrap();
        assert!(created.contains("created a new one (AB:CD…)"), "{created}");
        assert!(key_note(Some(&KeyState::Missing), Some(&KeyState::Missing))
            .unwrap()
            .contains("cannot be authorised"));
        assert_eq!(key_note(None, None), None);
        assert!(n[0].starts_with("Another ADB server (port 5037)"), "{n:?}");
    }
}

#[cfg(test)]
mod select_tests {
    use super::{pin, select, switch_blocker};
    use crate::api_server::ApiState;
    use std::sync::Arc;
    use tumr_api::rpc::{codes, Id};

    fn state(tmp: &crate::test_support::TempRoot) -> Arc<ApiState> {
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let s = Arc::new(ApiState::new(tmp.path().to_path_buf(), auth, db));
        let _ = s.self_ref.set(Arc::downgrade(&s));
        s
    }

    #[test]
    fn a_device_operation_blocks_switching_until_it_ends() {
        let tmp = crate::test_support::TempRoot::new("usb105-pin");
        let s = state(&tmp);
        assert_eq!(switch_blocker(&s), None);
        let a = pin(&s, "emulator-5554", "installing an app").unwrap();
        let b = pin(&s, "emulator-5554", "installing an app").unwrap();
        let why = switch_blocker(&s).unwrap();
        assert!(why.contains("installing an app"), "{why}");
        // selecting another device is refused while pinned; no adb is needed to refuse
        *s.active_device.lock().unwrap() = Some("d-aaaaaaaaaaaa".into());
        let r = select(&s, Id::Num(1), Some("d-bbbbbbbbbbbb"));
        assert_eq!(r.error.as_ref().map(|e| e.code), Some(codes::BUSY), "{r:?}");
        // selecting the same device again is a no-op, even while pinned
        let r = select(&s, Id::Num(2), Some("d-aaaaaaaaaaaa"));
        assert!(r.error.is_none(), "{r:?}");
        drop(a);
        assert!(switch_blocker(&s).is_some(), "still one operation");
        drop(b);
        assert_eq!(switch_blocker(&s), None);
        assert!(s.device_pins.lock().unwrap().is_empty());
        // clearing needs no device
        let r = select(&s, Id::Num(3), None);
        assert!(r.error.is_none(), "{r:?}");
        assert_eq!(*s.active_device.lock().unwrap(), None);
    }
}
