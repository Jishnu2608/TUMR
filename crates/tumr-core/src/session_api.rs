//! Session API (step 2.6): `session.start` / `session.status` / `session.stop`, recovery at
//! Core start and settling at Core stop. One session (one device) at a time in the MVP.

use std::sync::atomic::Ordering;
use std::sync::PoisonError;

use tumr_api::methods::StartSessionParams;
use tumr_api::rpc::{codes, Id, Response, RpcError};
use tumr_session::{Event, Session, State};

use crate::api_server::{ok, ApiState};
use crate::{app_api, device_api};

fn journal_error(e: &tumr_session::SessionError) -> RpcError {
    RpcError::new(codes::INTERNAL_ERROR, e.to_string())
}

/// Applies an event, journals it and publishes the new state.
pub(crate) fn apply(
    state: &ApiState,
    s: &mut Session,
    event: Event,
    detail: Option<&str>,
) -> Result<(), RpcError> {
    {
        let mut db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        s.apply(&mut db, event, detail)
            .map_err(|e| journal_error(&e))?;
    }
    tracing::info!(session = %s.id, event = event.as_str(), state = s.state.as_str(), detail, "session");
    publish(state, Some(s.clone()));
    Ok(())
}

/// Stores the current session and wakes every `session.wait` (SES-002).
pub(crate) fn publish(state: &ApiState, s: Option<Session>) {
    *state.session.lock().unwrap_or_else(PoisonError::into_inner) = s;
    *state
        .session_version
        .lock()
        .unwrap_or_else(PoisonError::into_inner) += 1;
    state.session_changed.notify_all();
}

fn version(state: &ApiState) -> u64 {
    *state
        .session_version
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// `session.wait`: answers when the session changed after `since`, or at the timeout. While it
/// waits it checks every 2 s whether the device or the app died (what a polling client used to
/// notice), so a crash wakes the waiters too.
pub fn wait(state: &ApiState, id: Id, p: tumr_api::methods::SessionWaitParams) -> Response {
    let timeout = std::time::Duration::from_millis(p.timeout_ms.clamp(0, 60_000));
    let deadline = std::time::Instant::now() + timeout;
    loop {
        let v = version(state);
        if p.since == 0 || v > p.since {
            return ok(
                id,
                &serde_json::json!({ "version": v, "changed": p.since != 0, "session": current(state) }),
            );
        }
        let left = deadline.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            return ok(
                id,
                &serde_json::json!({ "version": v, "changed": false, "session": current(state) }),
            );
        }
        let slice = left.min(std::time::Duration::from_secs(2));
        {
            let guard = state
                .session_version
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let _ = state
                .session_changed
                .wait_timeout_while(guard, slice, |ver| *ver <= p.since)
                .unwrap_or_else(PoisonError::into_inner);
        }
        if version(state) <= p.since {
            // nothing published: look for a dead device or app (moves the session on)
            let _ = refresh(state);
        }
    }
}

pub(crate) fn current(state: &ApiState) -> Option<Session> {
    state
        .session
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

/// Notices a dead emulator or app and moves the session on (`device_error` / `crashed`).
fn refresh(state: &ApiState) -> Option<Session> {
    let mut s = current(state)?;
    if s.state.has_device() {
        let alive = if s.is_phone() {
            s.adb_serial
                .as_deref()
                .is_some_and(|serial| device_api::phone_online(state, serial))
        } else {
            let now = device_api::running(state)
                .into_iter()
                .find(|r| r.avd == s.avd);
            // TB-28: stopped and started again (`tumr device stop`, `boot`), it may have another
            // number, and the app has ended with the old one
            if let Some(r) = now
                .as_ref()
                .filter(|r| s.serial.as_deref().is_some_and(|old| old != r.serial))
            {
                tracing::info!(avd = %s.avd, serial = %r.serial, "the session follows its restarted emulator");
                s.serial = Some(r.serial.clone());
                publish(state, Some(s.clone()));
            }
            now.is_some()
        };
        if !alive {
            let why = if s.is_phone() {
                "the phone was disconnected; TUMR reattaches it when it is back"
            } else {
                "the emulator stopped"
            };
            let _ = apply(state, &mut s, Event::DeviceFailed, Some(why));
            return Some(s);
        }
    }
    // #52: a run that is starting stops the previous app on purpose; that is not a crash
    let starting = state
        .run_starting
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    if preview_runs(state) {
        return Some(refresh_preview(state, s, starting));
    }
    if s.state == State::Running && !starting {
        if let (Some(app), Some(serial)) = (s.app.clone(), s.device_serial().map(str::to_string)) {
            if tumr_device::app::pid(state.adb_port, &serial, &app).is_none() {
                // TB-62: closed for a changed permission or by the user is no crash
                let closed = tumr_device::app::why_gone(state.adb_port, &serial, &app)
                    .filter(|why| tumr_device::app::is_no_crash(why));
                let (event, why) = match closed {
                    Some(why) => (Event::AppStop, format!("{app} was closed; {why}")),
                    None => (Event::ProcessDied, format!("{app} is no longer running")),
                };
                let _ = apply(state, &mut s, event, Some(&why));
            }
        }
    } else if matches!(s.state, State::Crashed | State::AppStopped) && !starting {
        // only while its run goes on (not after `tumr run --stop`); a reload holds the lock
        let run_goes_on = state.run_app.try_lock().is_ok_and(|a| a.is_some());
        if let (true, Some(app), Some(serial)) = (
            run_goes_on,
            s.app.clone(),
            s.device_serial().map(str::to_string),
        ) {
            if tumr_device::app::pid(state.adb_port, &serial, &app).is_some() {
                let why = format!("{app} is open again");
                let _ = apply(state, &mut s, Event::AppForeground, Some(&why));
            }
        }
    }
    Some(s)
}

/// TMW-03: whether the run is a project inside TUMR Mate.
fn preview_runs(state: &ApiState) -> bool {
    state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .is_some_and(|i| i.route == crate::run_api::Route::Preview)
}

/// Mate's own process says nothing about the project in it: the run knows, as Mate tells it.
/// A crash is told by Mate itself (`mate_host`); here the project is found open again.
fn refresh_preview(state: &ApiState, mut s: Session, starting: bool) -> Session {
    let gone = matches!(s.state, State::Crashed | State::AppStopped);
    // a reload holds the lock; it moves the session on by itself
    let open = state
        .run_app
        .try_lock()
        .is_ok_and(|mut a| a.as_mut().is_some_and(|a| a.is_alive()));
    if gone && open && !starting {
        let why = "the project is open again";
        let _ = apply(state, &mut s, Event::AppForeground, Some(why));
    }
    s
}

struct Busy<'a>(&'a ApiState);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.session_busy.store(false, Ordering::SeqCst);
    }
}

fn view(s: &Session, boot: Option<&tumr_device::emulator::BootReport>) -> serde_json::Value {
    serde_json::json!({ "session": s, "boot": boot })
}

/// The session's device for a profile is up (booted, switched or recovered); used by
/// `project.run`.
pub(crate) fn ensure_device(state: &ApiState, p: &StartSessionParams) -> Result<(), RpcError> {
    if state
        .session_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(RpcError::new(codes::BUSY, "a session is already starting"));
    }
    let _busy = Busy(state);
    start_inner(state, p).map(|_| ())
}

pub fn start(state: &ApiState, id: Id, p: &StartSessionParams) -> Response {
    if state
        .session_busy
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Response::err(
            Some(id),
            RpcError::new(codes::BUSY, "a session is already starting"),
        );
    }
    // a project running on the old device follows the switch (AC-CLI-03)
    let follow = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let busy = Busy(state);
    let r = start_inner(state, p);
    drop(busy);
    crate::preview_api::refresh_target(state);
    match r {
        Ok(v) => {
            // a screen-size change on the same emulator keeps the app running: no re-run
            let switched = follow
                .as_ref()
                .filter(|_| p.apk.is_none() && p.package.is_none() && v["resized"] != true);
            if let Some(run) = switched {
                let rerun = crate::run_api::run_inner(
                    state,
                    &run.project,
                    Some(&p.profile),
                    p.device.as_deref(),
                    false,
                    true,
                    None,
                    (run.route, crate::run_api::Yes::Limits),
                );
                return ok(
                    id,
                    &serde_json::json!({ "session": v["session"], "boot": v["boot"], "run": rerun.unwrap_or_else(|e| serde_json::json!({ "status": "failed", "error": e.message })) }),
                );
            }
            ok(id, &v)
        }
        Err(e) => Response::err(Some(id), e),
    }
}

#[allow(clippy::too_many_lines)] // the session lifecycle in order, one step per block
fn start_inner(state: &ApiState, p: &StartSessionParams) -> Result<serde_json::Value, RpcError> {
    if let Some(pkg) = &p.package {
        if !tumr_device::app::valid_package(pkg) {
            return Err(RpcError::new(
                codes::INVALID_PARAMS,
                format!("'{pkg}' is not a valid Android package name"),
            ));
        }
    }
    if let Some(device) = &p.device {
        return start_phone(state, p, device);
    }
    let avd = device_api::resolve_avd(state, &p.profile, p.api.as_deref())?;
    // HW-02: a GPU mode other than the running emulator's restarts it (the app stops with it)
    if let Some(want) = p.gpu.as_deref() {
        let want = crate::gpu_mode::validate(want)?;
        if device_api::running(state)
            .iter()
            .any(|r| r.avd == avd.name && r.gpu != want)
        {
            crate::run_api::stop_app(state);
            device_api::stop_avd(state, &avd.name);
        }
    }
    // TB-90: `--cold` means a fresh start, also when the emulator runs: that is what cures one whose
    // Android hangs
    if p.cold && device_api::running(state).iter().any(|r| r.avd == avd.name) {
        crate::run_api::stop_app(state);
        device_api::stop_avd(state, &avd.name);
    }
    let mut s = match refresh(state) {
        // the same device is already up and nothing new to launch (whatever the app's state:
        // a crashed or failed app does not mean the device has to go)
        Some(mut s)
            if s.avd == avd.name
                && s.state.has_device()
                && device_api::running(state).iter().any(|r| r.avd == s.avd)
                && p.apk.is_none()
                && p.package.is_none() =>
        {
            let boot = device_api::running(state)
                .into_iter()
                .find(|r| r.avd == avd.name);
            // SNAP-003: another size on the same emulator (compact / standard / large): change
            // the screen in place; the app keeps running
            if s.profile != p.profile {
                if let Some(serial) = s.serial.clone() {
                    if let Some(Err(e)) = device_api::apply_display(state, &serial, &p.profile) {
                        return Err(RpcError::new(
                            codes::INTERNAL_ERROR,
                            format!("could not switch the screen to {}: {e}", p.profile),
                        ));
                    }
                }
                {
                    let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
                    s.set_device(&db, &p.profile, &avd.name)
                        .map_err(|e| journal_error(&e))?;
                }
                publish(state, Some(s.clone()));
                let mut v = view(&s, boot.as_ref());
                v["resized"] = serde_json::json!(true);
                return Ok(v);
            }
            return Ok(view(&s, boot.as_ref()));
        }
        // recover the session the previous Core (or a crash) left behind
        Some(mut s) if s.avd == avd.name && s.state == State::DeviceError => {
            apply(state, &mut s, Event::Recover, Some("recovering"))?;
            s
        }
        // PRV-007: a device switch keeps the session (same id, journal continues)
        Some(mut old)
            if old.avd != avd.name
                && (old.state.has_device() || old.state == State::DeviceError) =>
        {
            // the app stops; the run's Gradle daemon stays warm for the re-run on the new device,
            // and the old emulator shuts down while the new one boots
            crate::run_api::stop_app(state);
            if !old.is_phone() {
                device_api::stop_avd_background(state, &old.avd);
            }
            apply(
                state,
                &mut old,
                Event::SwitchDevice,
                Some(&format!("switch to {}", p.profile)),
            )?;
            {
                let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
                old.set_device(&db, &p.profile, &avd.name)
                    .map_err(|e| journal_error(&e))?;
            }
            old.serial = None;
            old.app = None; // the app is not on the new device (yet)
            publish(state, Some(old.clone()));
            old
        }
        other => {
            if let Some(mut old) = other.filter(|o| o.state.is_active()) {
                if !old.is_phone() {
                    device_api::stop_avd(state, &old.avd);
                }
                apply(
                    state,
                    &mut old,
                    Event::Stop,
                    Some(&format!("switched to {}", p.profile)),
                )?;
            }
            let mut s = {
                let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
                Session::create(&db, &p.profile, &avd.name, None).map_err(|e| journal_error(&e))?
            };
            apply(state, &mut s, Event::Start, None)?;
            let emulator = state
                .toolchains
                .join("android-sdk")
                .join("emulator")
                .join("emulator.exe");
            if !emulator.is_file() {
                let msg = "the Android emulator is not installed yet; run `tumr install` for a project first";
                apply(state, &mut s, Event::EnvMissing, Some(msg))?;
                return Err(RpcError::new(codes::UNAVAILABLE, msg));
            }
            apply(state, &mut s, Event::EnvReady, None)?;
            s
        }
    };

    // Booting
    let boot = match device_api::boot_avd(state, &avd, p.cold, false, p.gpu.as_deref()) {
        Ok(b) => b,
        Err(e) => {
            apply(state, &mut s, Event::DeviceFailed, Some(&e.message))?;
            return Err(e);
        }
    };
    s.serial = Some(boot.serial.clone());
    // USB-106: a phone selected for an earlier phone session no longer takes the requests
    *state
        .active_device
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = None;
    // SNAP-003: the shared emulator keeps the last size it was set to (also in its snapshot):
    // set it for this profile on every boot
    if let Some(Err(e)) = device_api::apply_display(state, &boot.serial, &p.profile) {
        tracing::warn!(profile = %p.profile, error = %e, "setting the screen size failed");
    }
    // AUD-P1-41: a foldable starts open flat on its inner screen, whatever its snapshot held
    if let Some(r) = device_api::running(state)
        .into_iter()
        .find(|r| r.serial == boot.serial)
    {
        let g = r
            .grpc_port
            .map(|port| tumr_device::grpc::Emulator::new(port, r.grpc_token.clone()));
        crate::fold_api::on_boot(state, &boot.serial, &r.avd, g.as_ref());
    }
    let how = format!(
        "{:?} boot in {} s on {}",
        boot.mode, boot.seconds, boot.serial
    )
    .to_lowercase();
    apply(state, &mut s, Event::DeviceOnline, Some(&how))?;
    // USB-401: the device log of this run
    device_api::follow_session_device_log(state);
    // AUD-P1-9: in the first minute and a half after a boot Android's System UI is often slow
    // and shows "isn't responding" over the app: choose Wait for the user
    if let Some(weak) = state.self_ref.get().cloned() {
        let serial = boot.serial.clone();
        let news = crate::run_api::AnrNews::new(state, &serial);
        let _ = std::thread::Builder::new()
            .name("tumr-anr-guard".into())
            .spawn(move || {
                for i in 1..=30 {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    // OPT-127: at once when the log tells of one, else every 15 s
                    if !news.came() && i % 5 != 0 {
                        continue;
                    }
                    let Some(st) = weak.upgrade() else { return };
                    crate::diag_api::clear_system_anr(&st.diag, st.adb_port, &serial);
                }
            });
    }

    launch_part(state, &mut s, &boot.serial, p, Some(&boot))
}

/// Building → Launching / Running: installs and launches the app the start names (if any).
fn launch_part(
    state: &ApiState,
    s: &mut Session,
    serial: &str,
    p: &StartSessionParams,
    boot: Option<&tumr_device::emulator::BootReport>,
) -> Result<serde_json::Value, RpcError> {
    let package = match (&p.apk, &p.package) {
        (None, None) => {
            apply(state, s, Event::NothingToLaunch, Some("device only"))?;
            return Ok(view(s, boot));
        }
        (Some(apk), _) => {
            apply(state, s, Event::ArtifactReady, Some(apk))?;
            match app_api::install_apk(state, serial, apk) {
                Ok(pkg) => pkg,
                Err(e) => {
                    apply(state, s, Event::LaunchFailed, Some(&e.message))?;
                    return Err(e);
                }
            }
        }
        (None, Some(pkg)) => {
            apply(state, s, Event::ArtifactReady, Some("already installed"))?;
            pkg.clone()
        }
    };
    let pkg = p.package.clone().unwrap_or(package);
    s.app = Some(pkg.clone());
    match tumr_device::app::launch(state.adb_port, serial, &pkg, None) {
        Ok(l) => {
            apply(
                state,
                s,
                Event::AppForeground,
                Some(&format!(
                    "{} started in {} ms",
                    l.component,
                    l.total_ms.unwrap_or(0)
                )),
            )?;
            Ok(view(s, boot))
        }
        Err(e) => {
            apply(state, s, Event::LaunchFailed, Some(&e))?;
            Err(RpcError::new(codes::INTERNAL_ERROR, e))
        }
    }
}

/// USB-106: a session on a phone. "Booting" is attaching: no emulator starts. The same phone in
/// `DeviceError` (unplugged, or the Core restarted) is recovered; another device's session moves
/// to the phone (same session, journal continues).
fn start_phone(
    state: &ApiState,
    p: &StartSessionParams,
    device: &str,
) -> Result<serde_json::Value, RpcError> {
    let serial = device_api::phone_serial(state, device)?;
    let mut s = match refresh(state) {
        // already on this phone and nothing new to launch
        Some(mut s)
            if s.device_id.as_deref() == Some(device)
                && s.state.has_device()
                && p.apk.is_none()
                && p.package.is_none() =>
        {
            s.adb_serial = Some(serial.clone());
            publish(state, Some(s.clone()));
            select_phone(state, device);
            return Ok(view(&s, None));
        }
        // the same phone after an unplug or a Core restart: reattach
        Some(mut s) if s.device_id.as_deref() == Some(device) && s.state == State::DeviceError => {
            apply(
                state,
                &mut s,
                Event::Recover,
                Some("reattaching to the phone"),
            )?;
            s
        }
        // the session moves from another device (emulator or phone) to this phone
        Some(mut old) if old.state.has_device() || old.state == State::DeviceError => {
            crate::run_api::stop_app(state);
            if !old.is_phone() {
                device_api::stop_avd_background(state, &old.avd);
            }
            apply(
                state,
                &mut old,
                Event::SwitchDevice,
                Some(&format!("switch to phone {device}")),
            )?;
            {
                let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
                old.set_phone(&db, device).map_err(|e| journal_error(&e))?;
            }
            publish(state, Some(old.clone()));
            old
        }
        other => {
            if let Some(mut old) = other.filter(|o| o.state.is_active()) {
                if !old.is_phone() {
                    device_api::stop_avd(state, &old.avd);
                }
                apply(
                    state,
                    &mut old,
                    Event::Stop,
                    Some(&format!("switched to phone {device}")),
                )?;
            }
            let mut s = {
                let db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
                Session::create_phone(&db, device, None).map_err(|e| journal_error(&e))?
            };
            apply(state, &mut s, Event::Start, None)?;
            apply(
                state,
                &mut s,
                Event::EnvReady,
                Some("phone: no emulator needed"),
            )?;
            s
        }
    };
    s.adb_serial = Some(serial.clone());
    apply(
        state,
        &mut s,
        Event::DeviceOnline,
        Some(&format!("attached to phone {device}")),
    )?;
    select_phone(state, device);
    // USB-401: the device log of this run
    device_api::follow_session_device_log(state);
    start_phone_watch(state);
    launch_part(state, &mut s, &serial, p, None)
}

/// USB-107: how long a phone session waits for its phone to come back before it gives up.
pub const REATTACH_WINDOW: std::time::Duration = std::time::Duration::from_secs(600);

/// USB-107: watches the current phone session once a second: a phone that drops out (unplug,
/// reboot, adb restart) moves the session to `device_error`; the same phone back and authorised
/// within [`REATTACH_WINDOW`] reattaches the same session (no duplicate session). After the window
/// the session stays in `device_error` and says how to continue. One watcher per Core.
#[allow(clippy::too_many_lines)] // one watcher loop: lost, waiting, back
pub(crate) fn start_phone_watch(state: &ApiState) {
    if state.phone_watch.swap(true, Ordering::SeqCst) {
        return;
    }
    let Some(weak) = state.self_ref.get().cloned() else {
        state.phone_watch.store(false, Ordering::SeqCst);
        return;
    };
    let spawned = std::thread::Builder::new()
        .name("tumr-phone-watch".into())
        .spawn(move || {
            let mut lost_at: Option<std::time::Instant> = None;
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
                let Some(state) = weak.upgrade() else { return };
                let Some(mut s) = current(&state).filter(|s| s.is_phone() && s.state.is_active())
                else {
                    state.phone_watch.store(false, Ordering::SeqCst);
                    return;
                };
                let device = s.device_id.clone().unwrap_or_default();
                if s.state.has_device() {
                    lost_at = None;
                    let online = s
                        .adb_serial
                        .as_deref()
                        .is_some_and(|serial| device_api::phone_online(&state, serial));
                    if !online {
                        let _ = apply(
                            &state,
                            &mut s,
                            Event::DeviceFailed,
                            Some("the phone was disconnected; TUMR reattaches it when it is back"),
                        );
                        lost_at = Some(std::time::Instant::now());
                        // USB-402: a run that loses its phone reports it as a device problem
                        report_disconnect(&state, &device);
                        // USB-303: the preview shows "waiting" instead of a frozen picture
                        crate::preview_api::refresh_target(&state);
                    }
                    continue;
                }
                if s.state != State::DeviceError {
                    continue;
                }
                let since = *lost_at.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() >= REATTACH_WINDOW {
                    // device_error already: only the note changes (the journal keeps the drop)
                    s.detail = Some(
                        "the phone did not come back within 10 minutes; start the session again with `tumr device use <id>`"
                            .into(),
                    );
                    publish(&state, Some(s.clone()));
                    state.phone_watch.store(false, Ordering::SeqCst);
                    return;
                }
                // the phone is back and authorised: reattach (keeps TUMR's adb in use)
                let serial = match device_api::phone_serial(&state, &device) {
                    Ok(serial) => serial,
                    Err(e) => {
                        // USB-701: say why it is not back yet (e.g. waiting for "Allow USB
                        // debugging?"), not only "disconnected"
                        let why = if e.message.contains("not connected") {
                            "the phone was disconnected; TUMR reattaches it when it is back"
                                .to_string()
                        } else {
                            format!("{}; TUMR reattaches it when it is ready", e.message)
                        };
                        if s.detail.as_deref() != Some(why.as_str()) {
                            s.detail = Some(why);
                            publish(&state, Some(s.clone()));
                        }
                        continue;
                    }
                };
                if state
                    .session_busy
                    .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                    .is_err()
                {
                    continue;
                }
                let _busy = Busy(&state);
                if apply(&state, &mut s, Event::Recover, Some("the phone is back")).is_ok() {
                    s.adb_serial = Some(serial.clone());
                    // USB-206: an app that is not running on the device any more (a failed
                    // install, or killed while away) is not claimed as running, so it is not
                    // reported as a crash a moment later
                    let mut app_gone = false;
                    if let Some(app) = s.app.clone() {
                        if tumr_device::app::pid(state.adb_port, &serial, &app).is_none() {
                            s.app = None;
                            app_gone = true;
                        }
                    }
                    // USB-204: the running app's tools reconnect (React Native: adb reverse)
                    let restored = crate::run_api::device_back(&state);
                    let note = match (s.app.is_some(), restored) {
                        (true, Some(true)) => "reattached to the phone; the app's tools are connected again",
                        (true, Some(false)) => "reattached to the phone; the app's tools could not reconnect: run the project again",
                        (true, None) => "reattached to the phone; run the project again to rebuild",
                        (false, _) if app_gone => "reattached to the phone; the app is not running: run the project again",
                        (false, _) => "reattached to the phone",
                    };
                    let _ = apply(&state, &mut s, Event::DeviceOnline, Some(&format!("attached to phone {device}")));
                    let _ = apply(&state, &mut s, Event::NothingToLaunch, Some(note));
                    select_phone(&state, &device);
                    // USB-303: open preview windows start the phone stream again
                    crate::preview_api::refresh_target(&state);
                    // USB-401: a new run of the device log
                    device_api::follow_session_device_log(&state);
                    tracing::info!(session = %s.id, device = %device, "phone reattached");
                    lost_at = None;
                }
            }
        });
    if spawned.is_err() {
        state.phone_watch.store(false, Ordering::SeqCst);
    }
}

/// USB-402: the phone went away while a project ran on it: a device problem with the run's
/// context (not a crash of the app).
pub(crate) fn report_disconnect(state: &ApiState, device: &str) {
    let running = state
        .run_info
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .is_some();
    if !running {
        return;
    }
    let d = tumr_diagnostics::from_message(
        "device",
        &format!("the phone {device} was disconnected during the run (unplugged, rebooted or the USB connection dropped)"),
        tumr_diagnostics::Category::Device,
    );
    state
        .diag
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .problem(d);
}

/// USB-106: a phone session makes its phone the active device (app requests go there).
fn select_phone(state: &ApiState, device: &str) {
    *state
        .active_device
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Some(device.to_string());
}

pub fn status(state: &ApiState, id: Id) -> Response {
    let s = refresh(state);
    let events = s.as_ref().and_then(|s| {
        state
            .db
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .session_events(&s.id, 20)
            .ok()
    });
    let boot = s.as_ref().and_then(|s| {
        device_api::running(state)
            .into_iter()
            .find(|r| r.avd == s.avd)
    });
    ok(
        id,
        &serde_json::json!({
            "session": s,
            // TB-98: the emulator runs, but does not answer
            "device_note": boot.as_ref().and_then(|b| device_api::frozen_note(&b.serial)),
            "boot": boot,
            "events": events,
            "processes": state.supervisor.list(),
            "ports": state.ports.leases(),
        }),
    )
}

pub fn stop(state: &ApiState, id: Id) -> Response {
    match end(state, "stopped by the user") {
        Ok(s) => ok(id, &serde_json::json!({ "session": s })),
        Err(e) => Response::err(Some(id), e),
    }
}

/// Ends the session with its run and its emulator; `why` is what its last event says.
pub(crate) fn end(state: &ApiState, why: &str) -> Result<Option<Session>, RpcError> {
    let Some(mut s) = current(state) else {
        return Ok(None);
    };
    if s.state.is_active() {
        crate::run_api::stop_run(state);
        if !s.is_phone() {
            device_api::stop_avd(state, &s.avd);
        }
        apply(state, &mut s, Event::Stop, Some(why))?;
        // USB-401: the session's device log ends with it (the file stays as a retained run)
        device_api::follow_session_device_log(state);
    }
    Ok(Some(s))
}

/// Core start: settles sessions the previous Core left active; keeps the newest as current.
pub fn recover(state: &ApiState) {
    let recovered = {
        let mut db = state.db.lock().unwrap_or_else(PoisonError::into_inner);
        tumr_session::recover_after_restart(&mut db)
    };
    match recovered {
        Ok(list) if !list.is_empty() => {
            for s in &list {
                tracing::warn!(session = %s.id, avd = %s.avd, "session lost its device with the previous Core; `session.start` recovers it");
            }
            let phone = list.first().is_some_and(Session::is_phone);
            publish(state, list.into_iter().next());
            // USB-107: a phone session reattaches by itself when its phone is connected
            if phone {
                start_phone_watch(state);
            }
        }
        Ok(_) => {}
        Err(e) => tracing::error!(error = %e, "session recovery failed"),
    }
}

/// Core stop: the active session ends with it.
pub fn settle_on_shutdown(state: &ApiState) {
    crate::run_api::stop_run(state);
    if let Some(mut s) = current(state).filter(|s| s.state.is_active()) {
        let _ = apply(state, &mut s, Event::Stop, Some("the Runtime Core stopped"));
    }
}

/// `app.launch` on the session's device: a crashed / failed session runs again.
pub(crate) fn app_launched(state: &ApiState, serial: &str, package: &str, detail: &str) {
    let Some(mut s) = current(state) else { return };
    if s.device_serial() != Some(serial) {
        return;
    }
    let other_app = s.app.as_deref() != Some(package);
    let relaunch = matches!(
        s.state,
        State::Crashed | State::LaunchFailed | State::AppStopped
    ) || (s.state == State::Running && other_app);
    if relaunch {
        s.app = Some(package.to_string());
        let _ = apply(state, &mut s, Event::Restart, Some(package));
        let _ = apply(state, &mut s, Event::AppForeground, Some(detail));
    }
}

/// `app.stop` of the session's app: recorded as stopped on purpose, not as a crash.
pub(crate) fn app_stopped(state: &ApiState, serial: &str, package: &str) {
    let Some(mut s) = current(state) else { return };
    if s.device_serial() == Some(serial)
        && s.app.as_deref() == Some(package)
        && s.state == State::Running
    {
        let _ = apply(
            state,
            &mut s,
            Event::AppStop,
            Some(&format!("{package} stopped with app.stop")),
        );
    }
}
