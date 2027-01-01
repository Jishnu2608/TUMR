//! Device interaction API (DEV-005/006, step 2.5): app install / launch / stop / uninstall,
//! screenshot, UI tree, input, fold posture.
//!
//! Target device (USB-105): the `target` (device ID `d-…` or serial) if given, else the device
//! selected with `device.select`, else the current session's device, else the only emulator the
//! product started, else the only online emulator. A phone is used only when it is named or
//! selected, never picked implicitly. Emulators the product started get gRPC (screenshot,
//! touch, text, posture); other devices fall back to adb. A request pins its device while it
//! runs, so the active device cannot be switched under it.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use tumr_api::methods::{AppParams, InputAction, InputParams, InstallAppParams, TargetParams};
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_device::grpc::Emulator;

use crate::api_server::{ok, ApiState};
use crate::device_api;

/// The device a request acts on.
pub(crate) struct Target {
    pub serial: String,
    /// USB-D10: the device as shown outside the Core (opaque ID for phones, name for emulators).
    pub shown: String,
    /// gRPC endpoint when the product started this emulator.
    pub grpc: Option<Emulator>,
    /// AVD name when the product started this emulator.
    pub avd: Option<String>,
    /// USB-105: keeps the device from being switched away from while the request runs.
    _pin: Option<device_api::Pin>,
}

fn unavailable(msg: impl Into<String>) -> RpcError {
    RpcError::new(codes::UNAVAILABLE, msg)
}

fn failed(msg: impl Into<String>) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, msg)
}

pub(crate) fn target(state: &ApiState, wanted: Option<&str>) -> Result<Target, RpcError> {
    device_api::ensure_tracker(state)?;
    let emus = device_api::running(state);
    let make = |serial: &str| {
        let r = emus.iter().find(|r| r.serial == serial);
        Target {
            serial: serial.to_string(),
            shown: device_api::display_name(state, serial),
            grpc: r.and_then(|r| r.grpc_port.map(|p| Emulator::new(p, r.grpc_token.clone()))),
            avd: r.map(|r| r.avd.clone()),
            _pin: device_api::pin(state, serial, "running a device request"),
        }
    };
    let devices =
        tumr_device::adb::devices(state.adb_port).map_err(|e| unavailable(e.to_string()))?;
    // keeps the registry (IDs, masked serials) current for messages and `d-…` targets
    let _ = device_api::registry_views(state, &devices);
    let online: Vec<String> = devices
        .into_iter()
        .filter(tumr_device::adb::Device::is_ready)
        .map(|d| d.serial)
        .collect();
    let names = |list: &[String]| {
        list.iter()
            .map(|s| device_api::display_name(state, s))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some(w) = wanted {
        let serial = if w.starts_with("d-") {
            state
                .device_registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .and_then(|r| r.serial_of(w).map(str::to_string))
        } else {
            Some(w.to_string())
        };
        return match serial.filter(|s| online.contains(s)) {
            Some(s) => Ok(make(&s)),
            None => Err(unavailable(format!(
                "device {w} is not online (online: {})",
                names(&online)
            ))),
        };
    }
    // USB-105: the selected device comes first
    if let Some(s) = device_api::active_serial(state) {
        return if online.contains(&s) {
            Ok(make(&s))
        } else {
            Err(unavailable(format!(
                "the selected device {} is not online; select another with `tumr device select <id>` or clear it with `tumr device select --clear`",
                device_api::display_name(state, &s)
            )))
        };
    }
    let session_serial = state
        .session
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()
        .filter(|s| s.state.has_device())
        .and_then(|s| s.device_serial().map(str::to_string));
    if let Some(s) = session_serial.filter(|s| online.contains(s)) {
        return Ok(make(&s));
    }
    if let [only] = emus.as_slice() {
        return Ok(make(&only.serial));
    }
    // phones are never picked implicitly (USB-105): only emulators here
    let (emulators, phones): (Vec<String>, Vec<String>) = online.into_iter().partition(|s| {
        tumr_device::device_model::kind_of(s, None)
            == tumr_device::device_model::DeviceKind::Emulator
    });
    match emulators.as_slice() {
        [only] => Ok(make(only)),
        [] if phones.is_empty() => Err(unavailable(
            "no device is running; start one with `tumr device use <profile>`",
        )),
        [] => Err(unavailable(format!(
            "no emulator is running; to use a phone, select it with `tumr device select <id>` ({})",
            names(&phones)
        ))),
        many => Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!(
                "several devices are online ({}); select one with `tumr device select <id>` or pass `target`",
                names(many)
            ),
        )),
    }
}

/// Width and height from a PNG header.
fn png_size(png: &[u8]) -> Option<(u32, u32)> {
    if png.len() < 24 || &png[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let w = u32::from_be_bytes(png[16..20].try_into().ok()?);
    let h = u32::from_be_bytes(png[20..24].try_into().ok()?);
    Some((w, h))
}

/// Keeps the newest `keep` screenshots.
fn prune(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "png"))
        .collect();
    files.sort();
    let n = files.len().saturating_sub(keep);
    for f in files.into_iter().take(n) {
        let _ = std::fs::remove_file(f);
    }
}

/// USB-601 / WEB-MOBILE-01: the phone shows the run's app (and, for a web app in the user's
/// Chrome, the run's own tab); otherwise the screen is not read for an agent.
fn own_screen(state: &ApiState, serial: &str) -> Result<(), RpcError> {
    if crate::wifi_api::over_wifi(state, serial) {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            "over Wi-Fi TUMR cannot see which app the phone shows, so it does not read or touch the screen; saved changes, crashes and problems still arrive. For screenshots, taps and the UI tree connect the phone by cable, or use the emulator",
        ));
    }
    let app = in_front(state, serial)?;
    let shows_run = state
        .run_app
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_mut()
        .and_then(|a| a.shows_run_content());
    if shows_run == Some(false) {
        return Err(RpcError::new(
            codes::UNAVAILABLE,
            "Chrome on the phone is not showing the web app's tab right now (another tab or Chrome's own screens are in front); for privacy TUMR only captures the run's page — ask the user to switch back to it",
        ));
    }
    uncovered(state, serial, &app, POP_UP)
}

/// The run's app, when it has the focus.
fn in_front(state: &ApiState, serial: &str) -> Result<String, RpcError> {
    let app = crate::session_api::current(state).and_then(|s| s.app);
    let front = tumr_device::adb::shell(
        state.adb_port,
        serial,
        "dumpsys window | grep mCurrentFocus",
    )
    .ok()
    .and_then(|d| tumr_device::anr::focused_package(&d));
    app.filter(|a| front.as_ref() == Some(a)).ok_or_else(|| {
        RpcError::new(
            codes::UNAVAILABLE,
            "the phone is not showing your app right now (another app, the home screen or the lock screen is in front); for privacy TUMR only reads and touches the app it runs — ask the user to open it (a person at the terminal can add `--any-app`)",
        )
    })
}

/// TB-117: a notification pops up for about five seconds.
const POP_UP: std::time::Duration = std::time::Duration::from_secs(8);

/// TB-117: nothing lies over the app that is none of an agent's business. Waits for a pop-up to go;
/// a call or the open notification panel stays, and then the answer is no.
fn uncovered(
    state: &ApiState,
    serial: &str,
    app: &str,
    limit: std::time::Duration,
) -> Result<(), RpcError> {
    let begun = std::time::Instant::now();
    loop {
        let over = match tumr_device::front::covered(state.adb_port, serial, app) {
            Ok(None) => return Ok(()),
            Ok(Some(what)) => what.to_string(),
            // not known to be free: no
            Err(e) => format!("something TUMR cannot name ({e})"),
        };
        if begun.elapsed() >= limit {
            return Err(RpcError::new(
                codes::UNAVAILABLE,
                format!("{over} lies over your app on the phone; for privacy TUMR reads and touches only the app it runs — wait until it is gone, or ask the user to close it"),
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
}

/// TB-21: whether a phone's screen may only be read or touched while the run's app is in front.
/// The default for every caller; a person switches it off with `any_app` (never an agent:
/// the API server clears it for callers without admin rights). Emulators are TUMR's own.
/// The key `wakeup` only turns the screen on and is always allowed.
pub(crate) fn own_app_check(
    serial: &str,
    own_app_only: bool,
    any_app: bool,
    key: Option<&str>,
) -> bool {
    (!serial.starts_with("emulator-") || pretend_phone())
        && (own_app_only || !any_app)
        && key != Some("wakeup")
}

/// `TUMR_PRETEND_PHONE=1`: an emulator is guarded like a phone, to test it without one.
fn pretend_phone() -> bool {
    std::env::var_os("TUMR_PRETEND_PHONE").is_some()
}

pub fn screenshot(state: &ApiState, id: Id, p: &TargetParams) -> Response {
    let t = match target(state, p.target.as_deref()) {
        Ok(t) => t,
        Err(e) => return Response::err(Some(id), e),
    };
    // USB-601, TB-21: a phone screen showing another app is never captured, unless a person asks
    let guarded = own_app_check(&t.serial, p.own_app_only, p.any_app, None);
    if guarded {
        if let Err(e) = own_screen(state, &t.serial) {
            return Response::err(Some(id), e);
        }
    }
    let start = std::time::Instant::now();
    let scaled = |g: &Emulator, max: u32| {
        // a box `max` wide and far taller than any screen: the emulator fits the image into it
        // keeping the aspect ratio (a width alone is ignored)
        g.screenshot_png_at(max, max.saturating_mul(4))
    };
    // upside down, Android keeps its picture as it was and only the emulator's turns
    let own = own_screen_grpc(state, &t).filter(|g| g.turned().is_ok_and(|r| r != 2));
    let (png, source) = match own {
        Some(g) => match p
            .max_width
            .map_or_else(|| g.screenshot_png(), |m| scaled(g, m))
        {
            Ok((png, _, _)) => (png, "grpc"),
            Err(e) => return Response::err(Some(id), failed(e)),
        },
        None => match tumr_device::adb::shell_bytes(
            state.adb_port,
            &t.serial,
            "screencap -p",
            std::time::Duration::from_secs(30),
        ) {
            Ok(png) => (png, "adb"),
            Err(e) => return Response::err(Some(id), failed(e.to_string())),
        },
    };
    // TB-117: while the picture was taken something may have popped up, or the person may have
    // left the app; such a picture is never kept
    if guarded {
        let after = in_front(state, &t.serial)
            .and_then(|app| uncovered(state, &t.serial, &app, std::time::Duration::ZERO));
        if let Err(e) = after {
            return Response::err(Some(id), e);
        }
    }
    let Some((width, height)) = png_size(&png) else {
        return Response::err(Some(id), failed("the device returned no PNG image"));
    };
    let dir = state.data_root.join("screenshots");
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = dir.join(format!("{ms}-{}.png", t.shown));
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &png)) {
        return Response::err(Some(id), failed(format!("{}: {e}", path.display())));
    }
    prune(&dir, 50);
    let mut v = serde_json::json!({
        "serial": t.shown, "path": path, "width": width, "height": height,
        "bytes": png.len(), "source": source,
        "ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    });
    // a scaled image: also the device's own size, in the image's orientation (taps use it)
    if p.max_width.is_some() {
        if let Some((dw, dh)) = device_size(state.adb_port, &t.serial) {
            let (dw, dh) = if (width > height) == (dw > dh) {
                (dw, dh)
            } else {
                (dh, dw)
            };
            v["device_width"] = serde_json::json!(dw);
            v["device_height"] = serde_json::json!(dh);
        }
    }
    ok(id, &v)
}

/// `wm size`: the override size if set, else the physical one.
fn device_size(port: u16, serial: &str) -> Option<(u32, u32)> {
    let out = tumr_device::adb::shell(port, serial, "wm size").ok()?;
    let line = out
        .lines()
        .find(|l| l.starts_with("Override size:"))
        .or_else(|| out.lines().find(|l| l.starts_with("Physical size:")))?;
    let (w, h) = line.split_once(':')?.1.trim().split_once('x')?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// TB-53: Chrome on phones gives its page no nodes unless an accessibility service runs; a web
/// run then asks the page itself. Only the run's own page, and only while it is the visible tab.
fn add_page(state: &ApiState, nodes: &mut Vec<tumr_device::ui::UiNode>) {
    let page = {
        let mut run = state
            .run_app
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(app) = run.as_mut() else { return };
        if app.shows_run_content() != Some(true) {
            return;
        }
        app.page()
    };
    let Some(page) = page else { return };
    let known = |t: &str| nodes.iter().any(|n| n.text == t || n.desc == t);
    // Android has read the page already
    if page
        .elements
        .iter()
        .filter(|e| e.clickable && !e.text.is_empty())
        .take(5)
        .any(|e| known(&e.text))
    {
        return;
    }
    let Some([left, top]) = tumr_device::ui::chrome_page_origin(nodes, page.height) else {
        return;
    };
    nodes.extend(page.elements.into_iter().map(|e| {
        let on = e.bounds;
        let bounds = [on[0] + left, on[1] + top, on[2] + left, on[3] + top];
        tumr_device::ui::UiNode {
            text: e.text,
            desc: String::new(),
            id: e.id,
            class: e.class.to_string(),
            bounds,
            center: [
                i32::midpoint(bounds[0], bounds[2]),
                i32::midpoint(bounds[1], bounds[3]),
            ],
            clickable: e.clickable,
            scrollable: false,
            focused: e.focused,
            package: "web page".into(),
        }
    }));
}

pub fn ui(state: &ApiState, id: Id, p: &TargetParams) -> Response {
    let t = match target(state, p.target.as_deref()) {
        Ok(t) => t,
        Err(e) => return Response::err(Some(id), e),
    };
    let start = std::time::Instant::now();
    let read = || {
        // USB-601, TB-21: a phone screen showing another app is never read, unless a person asks
        if own_app_check(&t.serial, p.own_app_only, p.any_app, None) {
            own_screen(state, &t.serial)?;
        }
        tumr_device::ui::dump_xml(state.adb_port, &t.serial).map_err(failed)
    };
    // TB-10: the first reading only wakes a web page's tree; the next one has its content
    let xml = read().and_then(|xml| {
        if !tumr_device::ui::has_empty_web_view(&xml) {
            return Ok(xml);
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
        read()
    });
    let xml = match xml {
        Ok(x) => x,
        Err(e) => return Response::err(Some(id), e),
    };
    let mut nodes = tumr_device::ui::parse_dump(&xml);
    // TB-117: a notification may lie over the app; its text is nobody's business here
    if own_app_check(&t.serial, p.own_app_only, p.any_app, None) {
        let app = crate::session_api::current(state).and_then(|s| s.app);
        if !tumr_device::ui::keep_only(&mut nodes, app.as_deref().unwrap_or_default()) {
            return Response::err(
                Some(id),
                RpcError::new(
                    codes::UNAVAILABLE,
                    "something of the phone itself lies over your app (a notification, a call or a system panel); for privacy TUMR reads only the app it runs — wait until it is gone, or ask the user to close it",
                ),
            );
        }
    }
    add_page(state, &mut nodes);
    let mut v = serde_json::json!({
        "serial": t.shown, "count": nodes.len(), "nodes": nodes,
        "ms": u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX),
    });
    if tumr_device::ui::has_empty_web_view(&xml) {
        v["note"] = "a web page on the screen gave no content to read: compare with a screenshot, or read again in a moment".into();
    }
    ok(id, &v)
}

fn need<T: Copy>(v: Option<T>, name: &str) -> Result<T, RpcError> {
    v.ok_or_else(|| RpcError::new(codes::INVALID_PARAMS, format!("`{name}` is required")))
}

/// TB-153: the emulator's direct way for touches and pictures counts the pixels of its own screen. When
/// Android shows another size there (large, compact, a size of one's own, a closed foldable), the
/// numbers of `ui_tree` and of the picture did not fit, and taps landed beside their target. Then
/// Android is asked instead: it knows its own pixels.
fn own_screen_grpc<'a>(state: &ApiState, t: &'a Target) -> Option<&'a Emulator> {
    let cover = t
        .avd
        .as_deref()
        .and_then(|avd| crate::fold_api::view(state, &t.serial, avd));
    let other = cover.is_some() || crate::device_api::other_size(&t.serial).is_some();
    t.grpc.as_ref().filter(|_| !other)
}

/// TB-154: the same for touches, which the emulator takes in the pixels of the upright phone only: a
/// turned one is left to Android.
fn upright_grpc<'a>(state: &ApiState, t: &'a Target) -> Option<&'a Emulator> {
    own_screen_grpc(state, t).filter(|g| g.turned().is_ok_and(|r| r == 0))
}

#[allow(clippy::many_single_char_names)] // t / p / s / g / x / y
fn do_input(state: &ApiState, t: &Target, p: &InputParams) -> Result<&'static str, RpcError> {
    let port = state.adb_port;
    let s = t.serial.as_str();
    match p.action {
        InputAction::Tap => {
            let (x, y) = (need(p.x, "x")?, need(p.y, "y")?);
            match upright_grpc(state, t) {
                Some(g) => g.tap(x, y).map(|()| "grpc"),
                None => tumr_device::ui::tap(port, s, x, y).map(|()| "adb"),
            }
        }
        InputAction::Swipe => {
            let from = (need(p.x, "x")?, need(p.y, "y")?);
            let to = (need(p.x2, "x2")?, need(p.y2, "y2")?);
            let ms = p.ms.unwrap_or(300).clamp(50, 5000);
            match upright_grpc(state, t) {
                Some(g) => g.swipe(from, to, ms).map(|()| "grpc"),
                None => tumr_device::ui::swipe(port, s, from, to, ms).map(|()| "adb"),
            }
        }
        InputAction::Text => {
            let text = p
                .text
                .as_deref()
                .ok_or_else(|| RpcError::new(codes::INVALID_PARAMS, "`text` is required"))?;
            match &t.grpc {
                Some(g) => g.text(text).map(|()| "grpc"),
                None => tumr_device::ui::text(port, s, text).map(|()| "adb"),
            }
        }
        InputAction::Key => {
            let key = p
                .key
                .as_deref()
                .ok_or_else(|| RpcError::new(codes::INVALID_PARAMS, "`key` is required"))?;
            if tumr_device::ui::keycode(key).is_none() {
                return Err(RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("unknown key '{key}'"),
                ));
            }
            tumr_device::ui::key(port, s, key).map(|()| "adb")
        }
    }
    .map_err(failed)
}

pub fn input(state: &ApiState, id: Id, p: &InputParams) -> Response {
    let r = target(state, p.target.as_deref()).and_then(|t| {
        // TB-21: a tap or text never lands in another app on a phone, unless a person asks
        if own_app_check(&t.serial, p.own_app_only, p.any_app, p.key.as_deref()) {
            own_screen(state, &t.serial)?;
        }
        let via = do_input(state, &t, p)?;
        Ok(serde_json::json!({ "serial": t.shown, "via": via }))
    });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// What `dumpsys window` and `dumpsys fingerprint` say about locking (PRV-016).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AuthState {
    pub locked: bool,
    pub sensor_active: bool,
    pub enrolled: u32,
}

/// Parses the output of [`AUTH_STATE_CMD`].
pub(crate) fn parse_auth_state(out: &str) -> AuthState {
    let locked = out
        .lines()
        .any(|l| l.trim() == "isKeyguardShowing=true" || l.trim() == "mKeyguardShowing=true");
    // BiometricScheduler: an authenticate / detect / enrol operation is listening for a finger
    let sensor_active = out.lines().any(|l| {
        l.trim()
            .strip_prefix("Current operation:")
            .is_some_and(|v| !v.trim().is_empty() && v.trim() != "null")
    });
    // `{"service":…,"prints":[{"id":0,"count":N,…}]}`: N enrolled fingers per user
    let enrolled = out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        .filter_map(|v| v["prints"].as_array().cloned())
        .flatten()
        .filter_map(|p| p["count"].as_u64())
        .map(|n| u32::try_from(n).unwrap_or(u32::MAX))
        .sum();
    AuthState {
        locked,
        sensor_active,
        enrolled,
    }
}

/// One shell call: lock screen, fingerprint operation, enrolled count, lock screen disabled.
/// Emulators only (tumr-guard: allow — USB-506, phones use [`AUTH_STATE_PHONE_CMD`]).
const AUTH_STATE_CMD: &str = "dumpsys window | grep -E 'isKeyguardShowing='; \
     dumpsys fingerprint | grep -E 'Current operation:|\"prints\"'; \
     echo lock_disabled=$(cmd lock_settings get-disabled 2>/dev/null)";

/// USB-506: on a phone only the lock-screen state; its fingerprint records are never read.
const AUTH_STATE_PHONE_CMD: &str = "dumpsys window | grep -E 'isKeyguardShowing='";

/// `device.auth_state` (PRV-016). The fingerprint part is for emulators (their test fingers).
pub fn auth_state(state: &ApiState, id: Id, p: &TargetParams) -> Response {
    let r = target(state, p.target.as_deref()).and_then(|t| {
        let phone = !t.serial.starts_with("emulator-");
        let cmd = if phone {
            AUTH_STATE_PHONE_CMD
        } else {
            AUTH_STATE_CMD
        };
        let out = tumr_device::adb::shell(state.adb_port, &t.serial, cmd)
            .map_err(|e| failed(e.to_string()))?;
        let a = parse_auth_state(&out);
        Ok(json!({
            "serial": t.shown,
            "locked": a.locked,
            "sensor_active": a.sensor_active,
            "enrolled": a.enrolled,
            "lock_disabled": out.contains("lock_disabled=true"),
        }))
    });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// `device.fingerprint` (PRV-016).
pub fn fingerprint(state: &ApiState, id: Id, p: &tumr_api::methods::FingerprintParams) -> Response {
    if !(1..=10).contains(&p.id) {
        return Response::err(
            Some(id),
            RpcError::new(codes::INVALID_PARAMS, "finger id must be 1-10"),
        );
    }
    let r = target(state, p.target.as_deref()).and_then(|t| {
        let Some(g) = &t.grpc else {
            return Err(unavailable(
                "the fingerprint sensor needs an emulator started by the product (gRPC)",
            ));
        };
        match p.touch.as_str() {
            "down" => g.fingerprint(true, p.id).map_err(failed)?,
            "up" => g.fingerprint(false, p.id).map_err(failed)?,
            "tap" => {
                g.fingerprint(true, p.id).map_err(failed)?;
                std::thread::sleep(std::time::Duration::from_millis(300));
                g.fingerprint(false, p.id).map_err(failed)?;
            }
            other => {
                return Err(RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("unknown touch '{other}': tap, down or up"),
                ))
            }
        }
        // what the touch did (unlocked? prompt answered?): the lock screen takes a moment to go
        // away, so read again for up to ~1.6 s until nothing is locked or waiting any more
        let mut after = None;
        for _ in 0..4 {
            std::thread::sleep(std::time::Duration::from_millis(400));
            let Ok(out) = tumr_device::adb::shell(state.adb_port, &t.serial, AUTH_STATE_CMD) else {
                break;
            };
            let a = parse_auth_state(&out);
            after = Some(json!({ "locked": a.locked, "sensor_active": a.sensor_active, "enrolled": a.enrolled }));
            if p.touch != "tap" || (!a.locked && !a.sensor_active) {
                break;
            }
        }
        Ok(json!({ "serial": t.shown, "id": p.id, "touch": p.touch, "after": after }))
    });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// Installs an APK; returns its package name.
pub(crate) fn install_apk(state: &ApiState, serial: &str, apk: &str) -> Result<String, RpcError> {
    let path = PathBuf::from(apk);
    if !path.is_absolute()
        || path
            .extension()
            .is_none_or(|x| !x.eq_ignore_ascii_case("apk"))
    {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            "`apk` must be the absolute path of an .apk file",
        ));
    }
    if !path.is_file() {
        return Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("{apk} does not exist"),
        ));
    }
    let sdk = state.toolchains.join("android-sdk");
    let aapt2 = tumr_device::app::find_aapt2(&sdk)
        .ok_or_else(|| unavailable("Android build-tools (aapt2) are not installed"))?;
    let package = tumr_device::app::apk_package(&aapt2, &path).map_err(failed)?;
    let server = device_api::adb_server(state).map_err(unavailable)?;
    tumr_device::app::install(&server, serial, &path)
        .map_err(|e| failed(format!("install failed: {e}")))?;
    tracing::info!(serial, package = %package, "app installed");
    Ok(package)
}

pub fn install(state: &ApiState, id: Id, p: &InstallAppParams) -> Response {
    let r = target(state, p.target.as_deref()).and_then(|t| {
        let package = install_apk(state, &t.serial, &p.apk)?;
        Ok(serde_json::json!({ "serial": t.shown, "package": package }))
    });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

fn check_package(p: &str) -> Result<(), RpcError> {
    if tumr_device::app::valid_package(p) {
        Ok(())
    } else {
        Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!("'{p}' is not a valid Android package name"),
        ))
    }
}

pub fn launch(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            let l = tumr_device::app::launch(state.adb_port, &t.serial, &p.package, p.activity.as_deref())
                .map_err(failed)?;
            tracing::info!(device = %t.shown, component = %l.component, total_ms = ?l.total_ms, "app launched");
            crate::session_api::app_launched(
                state,
                &t.serial,
                &p.package,
                &format!("{} started in {} ms", l.component, l.total_ms.unwrap_or(0)),
            );
            Ok(serde_json::json!({
                "serial": t.shown, "component": l.component, "total_ms": l.total_ms, "pid": l.pid,
            }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-207: a gentle stop (`am stop-app`), or a force-stop where Android has no gentle one.
pub fn stop(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            let how = tumr_device::app::stop_app(state.adb_port, &t.serial, &p.package)
                .map_err(failed)?;
            crate::session_api::app_stopped(state, &t.serial, &p.package);
            Ok(serde_json::json!({ "serial": t.shown, "package": p.package, "how": how }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-207: `am force-stop` (also cancels the app's alarms and jobs).
pub fn force_stop(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            tumr_device::app::force_stop(state.adb_port, &t.serial, &p.package).map_err(failed)?;
            crate::session_api::app_stopped(state, &t.serial, &p.package);
            Ok(serde_json::json!({ "serial": t.shown, "package": p.package, "how": "force-stop" }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-207: force-stop, then launch (a fresh process).
pub fn restart(state: &ApiState, id: Id, p: &AppParams) -> Response {
    if let Err(e) = check_package(&p.package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            tumr_device::app::force_stop(state.adb_port, &t.serial, &p.package).map_err(failed)
        })
    {
        return Response::err(Some(id), e);
    }
    launch(state, id, p)
}

/// USB-207: package information from `dumpsys package`.
pub fn info(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            let info = tumr_device::app::package_info(state.adb_port, &t.serial, &p.package)
                .ok_or_else(|| {
                    RpcError::new(
                        codes::INVALID_PARAMS,
                        format!("{} is not installed on {}", p.package, t.shown),
                    )
                })?;
            Ok(serde_json::json!({ "serial": t.shown, "info": info }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-404: a basic performance snapshot of an app (the session's app by default).
pub fn perf(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let package = if p.package.is_empty() {
        crate::session_api::current(state).and_then(|s| s.app)
    } else {
        Some(p.package.clone())
    };
    let Some(package) = package else {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                "which app? pass a package, or run a project first",
            ),
        );
    };
    let r = check_package(&package)
        .and_then(|()| target(state, p.target.as_deref()))
        .map(|t| {
            let perf = tumr_device::perf::app_perf(state.adb_port, &t.serial, &package);
            // the start-up time Android logged, from TUMR's device log (USB-401)
            let log_id = state
                .device_registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map(|r| r.id_of(&t.serial));
            let startup_ms = log_id.and_then(|lid| {
                let buf = state
                    .device_logs
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .streams
                    .get(&lid)
                    .map(|s| s.buffer.clone())?;
                let b = buf
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                b.newest(|l| {
                    tumr_device::perf::parse_displayed(&format!("{}: {}", l.tag, l.text), &package)
                })
            });
            serde_json::json!({
                "serial": t.shown,
                "perf": perf,
                "startup_ms": startup_ms,
                "limits": tumr_device::perf::LIMITS,
            })
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-503/504: the app's permissions, the six diagnoses and the hardware view. Read only:
/// never grants or revokes (USB-D5).
#[allow(clippy::too_many_lines)] // read, diagnose, report: one flow
pub fn permissions(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let package = if p.package.is_empty() {
        crate::session_api::current(state).and_then(|s| s.app)
    } else {
        Some(p.package.clone())
    };
    let Some(package) = package else {
        return Response::err(
            Some(id),
            RpcError::new(
                codes::INVALID_PARAMS,
                "which app? pass a package, or run a project first",
            ),
        );
    };
    let r = check_package(&package)
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            let port = state.adb_port;
            let dump =
                tumr_device::adb::shell(port, &t.serial, &format!("dumpsys package {package}"))
                    .map_err(|e| {
                        RpcError::new(codes::UNAVAILABLE, format!("cannot read the app: {e}"))
                    })?;
            let pkg = tumr_device::permissions::parse_package(&dump);
            if pkg.requested.is_empty() && pkg.runtime.is_empty() && pkg.target_sdk.is_none() {
                return Err(RpcError::new(
                    codes::INVALID_PARAMS,
                    format!("{package} is not installed on {}", t.shown),
                ));
            }
            let ops = tumr_device::adb::shell(
                port,
                &t.serial,
                &format!("dumpsys appops --package {package}"),
            )
            .map(|o| tumr_device::permissions::parse_appops(&o, &package))
            .unwrap_or_default();
            let api = tumr_device::adb::shell(port, &t.serial, "getprop ro.build.version.sdk")
                .ok()
                .and_then(|s| s.trim().parse().ok());
            let caps = tumr_device::capabilities::read(port, &t.serial);
            // the app's warnings and errors from TUMR's device log (USB-401), and the system's
            // lines about it ("Permission Denial … ProcessRecord{… <pid>:<package>/…}")
            let pid = tumr_device::app::pid(port, &t.serial, &package);
            let log_id = state
                .device_registry
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .map(|r| r.id_of(&t.serial));
            let log: Vec<String> = log_id
                .and_then(|lid| {
                    let buf = state
                        .device_logs
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .streams
                        .get(&lid)
                        .map(|s| s.buffer.clone())?;
                    let b = buf
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    let f = crate::device_logs::Filter {
                        min_level: Some('W'),
                        ..crate::device_logs::Filter::default()
                    };
                    let (lines, _) = b.read(&f, 5000);
                    Some(
                        lines
                            .into_iter()
                            .filter(|l| Some(l.pid) == pid || l.text.contains(&package))
                            .map(|l| format!("{}: {}", l.tag, l.text))
                            .collect(),
                    )
                })
                .unwrap_or_default();
            // the phone's recent warnings too (read only, never cleared): TUMR's stream may have
            // started after the line, and some phones drop an app's own lines (USB-502-Q1)
            let mut log = log;
            if let Ok(recent) = tumr_device::adb::shell(port, &t.serial, "logcat -d *:W") {
                let pid_mark = pid.map(|p| format!(" {p} "));
                let all: Vec<&str> = recent.lines().collect();
                for &l in &all[all.len().saturating_sub(5000)..] {
                    if l.contains(&package) || pid_mark.as_deref().is_some_and(|m| l.contains(m)) {
                        let text = l.split_once(": ").map_or(l, |(_, t)| t);
                        if !log.iter().any(|x| x.ends_with(text)) {
                            log.push(l.to_string());
                        }
                    }
                }
            }
            let findings = tumr_device::permissions::diagnose(&pkg, &ops, api, &caps, &log);
            let hardware = tumr_device::permissions::hardware_rows(&pkg, &ops, &caps);
            {
                let mut diag = state
                    .diag
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for f in &findings {
                    let category = if f.case == 5 {
                        tumr_diagnostics::Category::Device
                    } else {
                        tumr_diagnostics::Category::Runtime
                    };
                    let mut d = tumr_diagnostics::from_message(
                        "permissions",
                        &format!("{package}: {}", f.message),
                        category,
                    );
                    d.category = category;
                    d.fix = Some(f.fix.clone());
                    diag.problem_once(d);
                }
            }
            Ok(serde_json::json!({
                "serial": t.shown,
                "package": package,
                "api": api,
                "target_sdk": pkg.target_sdk,
                "findings": findings,
                "hardware": hardware,
                "permissions": pkg.runtime,
            }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-207: refused unless the user confirmed a step that deletes data.
fn require_confirm(p: &AppParams, what: &str) -> Result<(), RpcError> {
    if p.confirm {
        Ok(())
    } else {
        Err(RpcError::new(
            codes::INVALID_PARAMS,
            format!(
                "{what} {} deletes its data on the device and cannot be undone; confirm it (`confirm: true`, or `--yes` on the command line)",
                p.package
            ),
        ))
    }
}

/// USB-207: deletes the app's data and cache (`pm clear`), only when confirmed.
pub fn clear_data(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| require_confirm(p, "clearing the data of"))
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            // USB-702: the debug-access fallback only for the app TUMR built and installed in
            // this session, on this device
            let own_build = state
                .run_info
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .as_ref()
                .is_some_and(|r| r.package == p.package && r.serial == t.serial);
            let how =
                tumr_device::app::clear_data(state.adb_port, &t.serial, &p.package, own_build)
                    .map_err(failed)?;
            crate::session_api::app_stopped(state, &t.serial, &p.package);
            tracing::info!(package = %p.package, device = %t.shown, "app data cleared (confirmed)");
            Ok(serde_json::json!({ "serial": t.shown, "package": p.package, "how": how }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

/// USB-207: uninstalls, only when confirmed (the app's data goes with it).
pub fn uninstall(state: &ApiState, id: Id, p: &AppParams) -> Response {
    let r = check_package(&p.package)
        .and_then(|()| require_confirm(p, "uninstalling"))
        .and_then(|()| target(state, p.target.as_deref()))
        .and_then(|t| {
            tumr_device::app::uninstall(state.adb_port, &t.serial, &p.package).map_err(failed)?;
            Ok(serde_json::json!({ "serial": t.shown, "package": p.package }))
        });
    match r {
        Ok(v) => ok(id, &v),
        Err(e) => Response::err(Some(id), e),
    }
}

#[cfg(test)]
mod tests {

    /// TB-21: the phone check is the default for everyone; only a person's explicit switch
    /// turns it off; emulators and the wake-up key are never checked.
    #[test]
    fn own_app_check_is_the_default_on_phones() {
        use super::own_app_check;
        assert!(
            own_app_check("0123456789ABCDEF", false, false, None),
            "phone, nobody asked: checked"
        );
        assert!(own_app_check("0123456789ABCDEF", true, false, None));
        assert!(
            own_app_check("0123456789ABCDEF", true, true, None),
            "own_app_only wins over any_app"
        );
        assert!(
            !own_app_check("0123456789ABCDEF", false, true, None),
            "a person switched it off"
        );
        assert!(
            !own_app_check("emulator-5554", false, false, None),
            "emulators are TUMR's own"
        );
        assert!(!own_app_check(
            "0123456789ABCDEF",
            false,
            false,
            Some("wakeup")
        ));
        assert!(own_app_check(
            "0123456789ABCDEF",
            false,
            false,
            Some("home")
        ));
    }

    /// USB-207: deleting data is refused unless confirmed.
    #[test]
    fn clear_and_uninstall_need_confirmation() {
        let mut p = AppParams {
            target: None,
            package: "com.x.app".into(),
            activity: None,
            confirm: false,
        };
        let e = require_confirm(&p, "uninstalling").unwrap_err();
        assert!(
            e.message.contains("cannot be undone") && e.message.contains("--yes"),
            "{}",
            e.message
        );
        p.confirm = true;
        assert!(require_confirm(&p, "uninstalling").is_ok());
    }

    use super::*;

    #[test]
    fn auth_state_is_read_from_dumpsys() {
        // captured from an API 36 emulator: unlocked, nothing listening, no finger enrolled
        let idle = "    isKeyguardShowing=false\nCurrent operation: null\n{\"service\":\"FingerprintProvider/default\",\"prints\":[{\"id\":0,\"count\":0,\"accept\":0}]}\nlock_disabled=true\n";
        assert_eq!(
            parse_auth_state(idle),
            AuthState {
                locked: false,
                sensor_active: false,
                enrolled: 0
            }
        );
        let locked = "    isKeyguardShowing=true\nCurrent operation: {[2] FingerprintDetectClient, proto=6}\n{\"prints\":[{\"id\":0,\"count\":2}]}\n";
        assert_eq!(
            parse_auth_state(locked),
            AuthState {
                locked: true,
                sensor_active: true,
                enrolled: 2
            }
        );
    }

    #[test]
    fn png_header_and_profile_names() {
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&1080u32.to_be_bytes());
        png.extend_from_slice(&2400u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((1080, 2400)));
        assert_eq!(png_size(b"GIF89a"), None);
        assert_eq!(
            crate::fold_api::profile_of_avd("tumr_fold_api36").map(|p| p.id),
            Some("fold")
        );
        assert!(crate::fold_api::profile_of_avd("tumr_fold_api36")
            .unwrap()
            .fold
            .is_some());
        assert!(crate::fold_api::profile_of_avd("Pixel_8").is_none());
    }
}
