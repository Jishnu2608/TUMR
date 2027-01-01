//! Method names, parameters and results of the Core API.
//!
//! Authentication (CORE-004): a connection starts unauthenticated. Only [`PING`] and
//! [`AUTH_LOGIN`] are allowed before a successful `auth.login`. Every other method needs a
//! scope: `observe`, `interact`, `control` or `admin` (admin grants all).

use serde::{Deserialize, Serialize};

// ---- core ---------------------------------------------------------------------------------

/// `core.ping` → [`Pong`]. Liveness check. No authentication needed.
pub const PING: &str = "core.ping";
/// `core.info` → [`CoreInfo`]. Scope: observe.
pub const INFO: &str = "core.info";
/// `core.doctor` → [`DoctorReport`]. Basic health checks. Scope: observe.
pub const DOCTOR: &str = "core.doctor";
/// `env.scan` → environment report (JSON object, see `tumr_env::EnvReport`). Scope: observe.
/// Takes a few seconds: runs read-only tool checks. The result is also stored by the Core.
pub const ENV_SCAN: &str = "env.scan";
/// `project.plan` [`ProjectPlanParams`] → [`ProjectPlan`]-shaped JSON
/// (`{ "project": tumr_resolver::project::ProjectFacts, "plan": tumr_resolver::plan::Plan }`).
/// Scope: observe. Reads the project (never changes it) and uses the latest stored environment
/// scan, scanning first if there is none or `rescan` is set. Installs nothing.
pub const PROJECT_PLAN: &str = "project.plan";
/// OPT-9: the saved "run on" choice: `{ "run_on": "emulator" | "phone" | "both", "chosen": bool,
/// "mate": bool }`; `mate`: the person opens projects in TUMR Mate (MATE-135).
pub const SETTINGS_RUN_ON: &str = "settings.run_on";
/// OPT-9: saves the "run on" choice (`{ "run_on": "phone", "mate": true }`); admin only.
pub const SETTINGS_SET_RUN_ON: &str = "settings.set_run_on";
/// OPT-144: `{ "battery_mode": "auto" | "off" }`: whether TUMR saves the battery when the PC is not
/// plugged in; admin only. [`CoreInfo::battery_mode`] tells the choice.
pub const SETTINGS_SET_BATTERY: &str = "settings.set_battery";
/// `project.detect` [`ProjectPathParams`] → `{ "detection": tumr_resolver::detect::Detection,
/// "trusted": bool }`. Reads files only. Scope: observe.
pub const PROJECT_DETECT: &str = "project.detect";
/// `project.trust` [`TrustParams`] → [`TrustResult`]. Workspace trust: the product only runs a
/// project's build scripts after the user trusted the folder. Scope: admin.
pub const PROJECT_TRUST: &str = "project.trust";
/// TB-162: `project.trusted` → `{ folders: [{ path, trusted_unix, exists }] }`, the newest first.
/// Scope: admin.
pub const PROJECT_TRUSTED: &str = "project.trusted";

/// `device.list` → `{ "server": {port, protocol, connected, last_error}, "devices": [Device],
/// "coexistence": Coexistence }`. Starts the product's private adb server on first use
/// (never touches port 5037). Scope: observe.
pub const DEVICE_LIST: &str = "device.list";
/// `device.info` [`DeviceInfoParams`] → `{ id, kind, serial, status, info }` (USB-102): model,
/// Android version, API, ABI, screen, battery and storage of one authorised device, addressed by
/// its opaque ID from `device.list` `registry`; `serial` is masked. Scope: observe.
pub const DEVICE_INFO: &str = "device.info";
/// `device.capabilities` [`DeviceInfoParams`] → `{ id, capabilities: [{ id, name, status,
/// evidence, note? }] }` (USB-501): the hardware an authorised device reports and whether it is
/// on; statuses available / unavailable / `user_action_required` / unknown (never "unavailable"
/// when unread). Read only. Scope: observe.
pub const DEVICE_CAPABILITIES: &str = "device.capabilities";
/// `device.logs` [`DeviceLogsParams`] → `{ device, lines, cursor, streaming }` (USB-401): the
/// device log (logcat) of a device TUMR streams (the session's device by default), filtered by
/// package / PID / level / tag / text / time; sanitised. Scope: observe.
pub const DEVICE_LOGS: &str = "device.logs";
/// `device.logs_clear` [`DeviceLogsParams`] → `{ device }`: empties the visible log only; the
/// phone's own log and the retained files stay (USB-D6). Scope: control.
pub const DEVICE_LOGS_CLEAR: &str = "device.logs_clear";
/// `device.logs_export` [`DeviceLogsParams`] → `{ path, warning, runs }`: a sanitised export of
/// the retained runs (current + previous), with a personal-data warning; no raw export
/// (USB-D6). Scope: control.
pub const DEVICE_LOGS_EXPORT: &str = "device.logs_export";
/// `device.logs_delete` [`DeviceLogsParams`] with `confirm: true` → `{ deleted }`: removes the
/// retained device logs (of one device, or all with `all: true`). Agents need the user's
/// approval. Scope: control.
pub const DEVICE_LOGS_DELETE: &str = "device.logs_delete";
/// `device.wait` [`SessionWaitParams`] → `{ version, changed, registry, active, notes }`
/// (USB-108, USB-D8): long-poll for device changes (plug, unplug, authorisation, online /
/// offline). Returns at once when `since` is 0 or older than the current version, else when the
/// version changes or the timeout ends (at most 60 s). Several changes in one wait collapse into
/// the latest state. Scope: observe.
pub const DEVICE_WAIT: &str = "device.wait";
/// `device.select` [`SelectDeviceParams`] → `{ active, previous }` (USB-105): makes one device
/// the active one; app, screenshot and input requests without `target` go to it. `id: null`
/// clears it. Refused (`BUSY`) while a build, launch or device operation runs. A phone is used
/// only once it is selected (never picked implicitly). Scope: control.
pub const DEVICE_SELECT: &str = "device.select";
/// `device.doctor` → `{ findings: [{case, phone, summary, steps}], usb_phones }` (USB-104): why a
/// phone does not work over USB (no phone seen, USB debugging off, Windows driver missing, prompt
/// not accepted, another adb server, unstable cable, not listed), from the USB devices Windows
/// sees and the adb servers. Read-only. Scope: observe.
pub const DEVICE_DOCTOR: &str = "device.doctor";
/// `device.authorize` [`AuthorizeParams`] → `{ id, status, authorised, waited_s, key, steps }`
/// (USB-103): waits until a phone that shows "Allow USB debugging?" is accepted, up to
/// `timeout_s`; `steps` say what to do on the phone, `key` is the user's adb key fingerprint.
/// Never changes phone settings. Scope: observe.
pub const DEVICE_AUTHORIZE: &str = "device.authorize";
/// `device.profiles` [`ProfilesParams`] → `{ "api": "36", "profiles": [{profile, avd}] }`:
/// the size-class catalogue and which AVDs exist. Scope: observe.
pub const DEVICE_PROFILES: &str = "device.profiles";
/// DEVP-02: add (or replace) a size of the user's own; `device.size_remove` deletes it.
pub const DEVICE_SIZE_ADD: &str = "device.size_add";
pub const DEVICE_SIZE_REMOVE: &str = "device.size_remove";
/// `device.prepare` [`CreateDeviceParams`] → `{ profile, status }`: AUD-P1-45 — gets a
/// profile's emulator ready for fast switching in the background: creates the AVD, cold-boots
/// it once to save its warm snapshot, then stops it (`status`: `preparing`, `ready` = it has a
/// snapshot, `running` = it runs now). `device.profiles` reports `warm` per profile. Scope: control.
pub const DEVICE_PREPARE: &str = "device.prepare";
/// `device.create` [`CreateDeviceParams`] → AVD info. Creates the AVD for a profile from the
/// product's own hardware definition (lazy; keeps user data). Scope: control.
pub const DEVICE_CREATE: &str = "device.create";
/// `device.boot` [`BootDeviceParams`] → boot report `{avd, serial, console_port, grpc_port, gpu,
/// mode: cold|warm, cold_reason, seconds, boot_completed_seconds, health, snapshot_saved,
/// attempts, log}`. Creates the AVD if needed, boots it headless (`-gpu host`, gRPC with token),
/// waits for `sys.boot_completed`, runs the render health check and keeps a warm snapshot whose
/// GPU mode is recorded (DEV-003/009). Returns the running report if already booted.
/// Scope: control.
pub const DEVICE_BOOT: &str = "device.boot";
/// `device.stop` [`StopDeviceParams`] → `{ "avd", "stopped": bool, "saving": bool }`. Stops an emulator
/// the product started. It answers at once; with `saving` its state is written afterwards, then it sleeps
/// for some minutes (`[device] sleep_minutes`), and a start meanwhile takes it back. Scope: control.
pub const DEVICE_STOP: &str = "device.stop";

// ---- device interaction (DEV-005/006, step 2.5) ---------------------------------------------
// `target` (optional) is a device serial; without it the Core uses the current session's
// device, else the only emulator it started, else the only online device.

/// `device.screenshot` [`TargetParams`] → `{ serial, path, width, height, bytes, source }`
/// (PNG saved under `<home>/screenshots`; gRPC on emulators, `screencap` otherwise). Scope: observe.
pub const DEVICE_SCREENSHOT: &str = "device.screenshot";
/// `device.ui` [`TargetParams`] → `{ serial, count, nodes: [UiNode], note? }`: compact UI tree;
/// `note` when a web page on the screen gave no content (TB-10). Scope: observe.
pub const DEVICE_UI: &str = "device.ui";
/// `device.input` [`InputParams`] → `{ serial, via }`: tap, swipe, text or key. Scope: interact.
pub const DEVICE_INPUT: &str = "device.input";
/// `device.posture` [`PostureParams`] → `{ serial, kind, angle, posture, label, cover, steps,
/// device_state, ms }`: moves the hinge of a foldable emulator to an angle (0 closed … 180 flat)
/// or a posture; closed, a foldable with a cover screen switches to it (DEV-008b, AUD-P1-41).
/// Without `angle` and `posture` it reports the hinge as it is. Scope: interact.
pub const DEVICE_POSTURE: &str = "device.posture";
/// `device.fingerprint` [`FingerprintParams`] → `{ serial, id, touch, after: {locked,
/// sensor_active, enrolled} }` (PRV-016): a finger on
/// the emulator's fingerprint sensor — `tap` (down, 300 ms, up), `down` or `up`. Unlocks the lock
/// screen and answers an app's `BiometricPrompt` once a finger is enrolled. Emulators started by
/// the product only (gRPC). Scope: interact.
pub const DEVICE_FINGERPRINT: &str = "device.fingerprint";
/// `device.auth_state` [`TargetParams`] → `{ serial, locked, sensor_active, enrolled,
/// lock_disabled }` (PRV-016): the lock screen is up; the fingerprint sensor is waiting for a
/// finger (lock screen, an app's biometric prompt, enrolment in Settings); how many fingers are
/// enrolled. The preview shows its in-display sensor from this. Scope: observe.
pub const DEVICE_AUTH_STATE: &str = "device.auth_state";
/// `app.install` [`InstallAppParams`] → `{ serial, package }`. Scope: control.
pub const APP_INSTALL: &str = "app.install";
/// `app.launch` [`AppParams`] → `{ serial, component, total_ms, pid }`. Scope: control.
pub const APP_LAUNCH: &str = "app.launch";
/// `app.stop` [`AppParams`] → `{ serial, package, how }` (USB-207): a gentle stop (`am stop-app`,
/// Android 14+; scheduled alarms and jobs stay); older Android force-stops and `how` says so.
/// Scope: control.
pub const APP_STOP: &str = "app.stop";
/// `app.force_stop` [`AppParams`] → `{ serial, package }` (`am force-stop`: also cancels alarms
/// and jobs). Scope: control.
pub const APP_FORCE_STOP: &str = "app.force_stop";
/// `app.restart` [`AppParams`] → `{ serial, component, total_ms, pid }`: force-stop, then launch.
/// Scope: control.
pub const APP_RESTART: &str = "app.restart";
/// `app.info` [`AppParams`] → `{ serial, info }` (version, minSdk/targetSdk, debuggable,
/// install times, installer) from `dumpsys package`. Scope: observe.
pub const APP_INFO: &str = "app.info";
/// TMW-01: `mate.status` [`MateStatusParams`] → `{ device, api, preview_supported, mates,
/// debug_key_sha256 }`: the TUMR Mate apps on the device with version and engines. `device` is
/// null with a `device_note` when there is none. Starts and installs nothing. Scope: observe.
pub const MATE_STATUS: &str = "mate.status";
/// TMW-02: `mate.check` [`MateCheckParams`] → `{ project, kind, answer, opens, reasons, mate }`:
/// what of a project will not work in Preview, before anything is built. Answers: `ready`,
/// `limited`, `custom-mate`, `full-only`, `not-on-this-device`, `not-known-yet`. Reads files,
/// runs nothing of the project. Without a device or Mate it is checked against the standard Mate
/// of this TUMR (`mate.package` is null). Scope: observe; agents only in folders they may read.
pub const MATE_CHECK: &str = "mate.check";
/// AP-04: `mate.install` [`MateInstallParams`] → `{ device, package, version, installed, bytes,
/// signed_by, keeps_projects, refused, done }`: TUMR Mate on the device in use. Without `confirmed`
/// it only looks and says what would happen, so that the person can be asked. Scope: admin.
pub const MATE_INSTALL: &str = "mate.install";
/// TMW-05: `mate.build` [`MateBuildParams`] → `{ device, package, name, projects, parts, needless,
/// tools_missing, last_seconds, done, apk, seconds }`: a custom TUMR Mate with the native parts of the
/// projects. Without `confirmed` it only says what it would build. Scope: admin.
pub const MATE_BUILD: &str = "mate.build";
/// MATE-082: the address of TUMR Mate's release and its QR code; nothing before the first release.
pub const MATE_RELEASE: &str = "mate.release";
/// MATE-172: takes TUMR Mate off a device ([`AppParams`], `confirm`): `{ asked }`, true: Android asks
/// on the phone (without a cable). The pairing ends with it. Scope: admin.
pub const MATE_REMOVE: &str = "mate.remove";
/// MATE-171: devices whose TUMR Mate is older than its newest release: `{ version, notes, devices:
/// [{ id, name, installed, here }] }`; `version` null: nothing newer is known. Scope: admin.
pub const MATE_UPDATES: &str = "mate.updates";
/// TB-13: `mate.send` [`MateSendParams`] → `{ device, package, project, bytes, seconds }`: hands a
/// project (and its built file) to TUMR Mate, which opens it. Scope: admin (it reads a file of
/// this PC; agents get projects opened by `project.run` instead).
pub const MATE_SEND: &str = "mate.send";
/// TMW-04: `mate.list` [`MateListParams`] → `{ device, projects }`: the projects TUMR opened in Mate
/// or installed as their own app on the device, the last used first. Scope: admin.
pub const MATE_LIST: &str = "mate.list";
/// TMW-04: `mate.clean` [`MateCleanParams`] → `{ device, items, done }`: removes own apps that TUMR
/// installed, and with `forget` the projects' files and data in Mate. Without `confirmed` it only
/// says what would go. Scope: admin.
pub const MATE_CLEAN: &str = "mate.clean";
/// MATE-101: `mate.wifi` [`MateWifiParams`] → `{ on, phones, code_seconds, paired, last }`: the
/// phones that reach TUMR over Wi-Fi, in the owner's order. With `on`, `forget`, `order` or `rename`
/// it changes that first. Scope: admin.
pub const MATE_WIFI: &str = "mate.wifi";
/// MATE-101: `mate.pair` → `{ url, link, digits, seconds, rows, terminal }`: a new code that
/// connects one phone, once, for five minutes. Only for a person: whoever scans it can open
/// projects of TUMR on the phone and read what TUMR sends there. Scope: admin.
pub const MATE_PAIR: &str = "mate.pair";
/// MATE-123: `mate.remove_custom` [`RemoveComponentParams`] → `{ id, path, freed_bytes }`: deletes a
/// TUMR Mate that was built on this PC (`mate/<name>` of `components.list`), and nothing else.
/// Scope: admin.
pub const MATE_REMOVE_CUSTOM: &str = "mate.remove_custom";
/// MATE-050: `mate.demo` [`MateDemoParams`] → `{ device, package, project, bytes, seconds }`: a
/// finished copy of a web, React Native or Expo project in TUMR Mate that runs without the PC.
/// Scope: admin.
pub const MATE_DEMO: &str = "mate.demo";
/// `app.perf` [`AppParams`] → `{ serial, perf, startup_ms, limits }` (USB-404): a basic snapshot
/// of an app (the session's app when `package` is empty): memory (PSS/RSS, heaps) from `dumpsys
/// meminfo`, CPU from one `top` sample, the last start-up time Android logged. Not a profiler.
/// Scope: observe.
pub const APP_PERF: &str = "app.perf";
/// `app.permissions` [`AppParams`] → `{ serial, package, findings, hardware, permissions }`
/// (USB-503/504): the app's permissions and what it did with the phone's hardware, read from
/// `dumpsys package` and `dumpsys appops`; findings name six cases (denied, permanently
/// denied, not declared, restricted by the Android version, hardware unavailable, granted but
/// failing) and are also added to the problems. Never grants or revokes (USB-D5). Scope: observe.
pub const APP_PERMISSIONS: &str = "app.permissions";
/// `app.clear_data` [`AppParams`] with `confirm: true` → `{ serial, package }`: deletes the
/// app's data and cache (cannot be undone). Refused without `confirm`; agents also need the
/// user's approval. Scope: control.
pub const APP_CLEAR_DATA: &str = "app.clear_data";
/// `app.uninstall` [`AppParams`] with `confirm: true` → `{ serial, package }`: removes the app
/// and its data. Refused without `confirm`; agents also need the user's approval. Scope: control.
pub const APP_UNINSTALL: &str = "app.uninstall";

// ---- sessions (step 2.6) ---------------------------------------------------------------------

/// `session.start` [`StartSessionParams`] → session. Boots the profile's emulator (switching away
/// from another session's device), optionally installs + launches an app; recovers a session
/// the previous Core left in `device_error`. Scope: control.
pub const SESSION_START: &str = "session.start";
/// `session.status` → `{ session, events, processes, ports }` (checks the device and app are
/// still alive first). Scope: observe.
pub const SESSION_STATUS: &str = "session.status";
/// `session.stop` → session (emulator stopped). Scope: control.
pub const SESSION_STOP: &str = "session.stop";
/// `session.wait` [`SessionWaitParams`] → `{ version, changed, session }` (SES-002): returns as
/// soon as the session changed after `since` (a state change, a device or app that died), or
/// at `timeout_ms`. A client follows the session with one call at a time instead of polling
/// `session.status`. Scope: observe.
pub const SESSION_WAIT: &str = "session.wait";

// ---- running projects (Phase 3: ADP-001..003) -------------------------------------------------

/// `project.run` [`RunParams`] → `{ status: running|build_failed|launch_failed|failed, adapter,
/// package, seconds, problems, session }`. Trusted folders only; the toolchain must be installed.
/// Boots (or reuses) the session's device, then the adapter builds, installs and launches.
/// Scope: control.
pub const PROJECT_RUN: &str = "project.run";
/// `project.reload` [`ReloadParams`] → `{ status: reloaded|unsupported|build_failed|failed, kind,
/// ms, problems }`. Scope: control.
pub const PROJECT_RELOAD: &str = "project.reload";
/// `project.stop` → `{ stopped }`: stops the app and its tools (Gradle daemon, Flutter tool).
/// Scope: control.
pub const PROJECT_STOP: &str = "project.stop";
/// TB-18: `project.build` [`BuildParams`] → `{ status: built|build_failed, apk, package, bytes,
/// sha1, reused, seconds, problems }`: builds the debug APK (Kotlin, Java) and touches no device;
/// with `release` `{ status, files: [{ file, bytes, signed: own|debug|no }], … }` (TB-01).
/// Scope: admin.
pub const PROJECT_BUILD: &str = "project.build";
/// TB-77: `project.test` [`TestParams`] → `{ status: passed|failed|no_tests|build_failed|busy,
/// passed, failed, skipped, failures: [problem], seconds }`: runs the project's unit tests on this
/// PC; no device is used. While they run, another call for the folder waits for the same result.
/// Scope: control.
pub const PROJECT_TEST: &str = "project.test";
/// TB-25: `project.debug_key` [`DebugKeyParams`] → `{ project, uses, keys, last_build }`: the
/// debug keys on this PC with their fingerprints, and the choice for a project. Scope: admin
/// (it decides what signs the user's builds).
pub const PROJECT_DEBUG_KEY: &str = "project.debug_key";
/// TB-11: `project.serve` [`ServeParams`] → `{ served, started }`: starts another project's dev
/// server next to the running app and links it to the same device. Scope: control.
pub const PROJECT_SERVE: &str = "project.serve";
/// TB-11: `project.serve_stop` [`ServeStopParams`] → `{ stopped, running }`. Scope: control.
pub const PROJECT_SERVE_STOP: &str = "project.serve_stop";
/// `project.status` [`RunStatusParams`] → `{ run, alive, events, cursor }`: adapter events
/// (progress, problems with file and line, reloads) after `since`. Scope: observe.
pub const PROJECT_STATUS: &str = "project.status";
/// `adapter.check` [`AdapterCheckParams`] → `{ passed, report }`: the adapter contract test kit
/// run live on the session's device (start, each reload kind, stop). Scope: control.
pub const ADAPTER_CHECK: &str = "adapter.check";

// ---- diagnostics (Phase 5) --------------------------------------------------------------------
// Everything returned is passed through the log sanitiser (DIA-005) first.

/// `diagnostics.list` [`DiagnosticsParams`] → `{ entries, counts, total, cursor, run }`: the
/// current run's problems, one entry per fingerprint (`category`, `origin`, `severity`, `source`,
/// `message`, `file`, `line`, `column`, `fingerprint`, `count`, `first_seen_ms`, `last_seen_ms`,
/// `seq`, `stack_frames`), new or repeated after `since`; `counts` per category. Scope: observe.
pub const DIAGNOSTICS_LIST: &str = "diagnostics.list";
/// `diagnostics.get` [`DiagnosticGetParams`] → one entry with its stack. Scope: observe.
pub const DIAGNOSTICS_GET: &str = "diagnostics.get";
/// Marks a problem for the agent's next stop hook ("Send to agent").
pub const DIAGNOSTICS_FLAG: &str = "diagnostics.flag";
/// The setup window's home screen: recent projects, status, problems, agent-fix feed.
pub const HOME_SUMMARY: &str = "home.summary";

/// MATE-170: a recent project's own icon (`{path}`), a PNG as base64; `null`: it has none.
pub const HOME_ICON: &str = "home.icon";
/// MATE-170: another name for a recent project (`{path, name}`); an empty one: its folder's again.
pub const HOME_RENAME: &str = "home.rename";
/// Takes a project off the list (`{path}`); its folder stays. Scope: admin.
pub const HOME_REMOVE: &str = "home.remove";
/// Moves a listed project's folder to the Recycle Bin and takes it off the list (`{path, confirm}`).
/// Scope: admin, after a person said yes in the window.
pub const HOME_DELETE: &str = "home.delete";
/// `logs.tail` [`LogsParams`] → `{ lines: [{seq, at_ms, source, level, tag, pid, text}], cursor }`:
/// the run's tool output (`tool`), progress (`tumr`) and the app's device log (`logcat`).
/// Scope: observe.
pub const LOGS_TAIL: &str = "logs.tail";

// ---- preview (Phase 4) ------------------------------------------------------------------------

/// `preview.open` [`PreviewOpenParams`] → `{ url, device, profile, state }`: a single-use
/// `ws://127.0.0.1:<port>/preview?token=…` for a preview window (frames + input, the current
/// session's device). Scope: interact.
pub const PREVIEW_OPEN: &str = "preview.open";
/// `preview.status` → `{ running, port, windows, device, stats }` (NFR-02a pipeline timing).
/// Scope: observe.
pub const PREVIEW_STATUS: &str = "preview.status";
/// `preview.selftest` [`SelfTestParams`] → `{ selftest, pipeline, verdict }`: touch → visible
/// latency and frame rate on the device, with the NFR-02a/02b/03 verdict (NFR-02c). Taps the
/// home screen. Scope: interact.
pub const PREVIEW_SELFTEST: &str = "preview.selftest";
/// `device.rotate` [`RotateParams`] → `{ serial, rotated }`. Scope: interact.
pub const DEVICE_ROTATE: &str = "device.rotate";

// ---- install (INS-001…004) -----------------------------------------------------------------
// Installing changes the machine, so all install calls except status need the admin scope
// (agents never get it in the MVP). Licences are accepted only through `install.licence.accept`
// for a text this Core has shown; `install.start` refuses while any is missing.

/// `install.prepare` [`ProjectPlanParams`] → `{ "plan": Plan, "prepared": tumr_installer::engine::Prepared }`.
/// Reads official release metadata (network) and returns the exact downloads and the full
/// licence texts that need acceptance. Downloads nothing large, installs nothing. Scope: admin.
pub const INSTALL_PREPARE: &str = "install.prepare";
/// `install.licence.accept` [`AcceptLicenceParams`] → [`AcceptLicenceResult`]. Scope: admin.
pub const INSTALL_ACCEPT_LICENCE: &str = "install.licence.accept";
/// `install.start` [`ProjectPlanParams`] → [`InstallStarted`]. Starts a background job. Scope: admin.
pub const INSTALL_START: &str = "install.start";
/// `install.status` [`JobParams`] → `tumr_installer::engine::JobStatus`. Scope: observe.
pub const INSTALL_STATUS: &str = "install.status";
/// `install.cancel` [`JobParams`] → [`CancelResult`]. Downloads are kept for resume. Scope: admin.
pub const INSTALL_CANCEL: &str = "install.cancel";

// ---- TUMR Create (CRT-A) ------------------------------------------------------------------------
/// `project.create.frameworks` → the five framework choices (id, name, description, language,
/// creation tools, whether this version can create them). Scope: admin.
pub const PROJECT_CREATE_FRAMEWORKS: &str = "project.create.frameworks";
/// `project.create.check` `tumr_create::CreateRequest` → `{ target, creates_folder, package_id,
/// warnings }`, or the reason it would be refused (CRT-E: the desktop wizard's inline check of
/// the name, package id and folder). Writes nothing. Scope: admin.
pub const PROJECT_CREATE_CHECK: &str = "project.create.check";
/// `project.create.start` `tumr_create::CreateRequest` → `{ job_id }`. Checks the inputs and
/// the framework's creation tools first (nothing is written when either fails). Scope: admin.
pub const PROJECT_CREATE_START: &str = "project.create.start";
/// `project.create.status` [`JobParams`] → stages, progress, result or error. Scope: admin.
pub const PROJECT_CREATE_STATUS: &str = "project.create.status";
/// `project.create.cancel` [`JobParams`] → [`CancelResult`]; the creation rolls back what it
/// made. Scope: admin.
pub const PROJECT_CREATE_CANCEL: &str = "project.create.cancel";

// ---- components and administrator actions (INS-005/006) ------------------------------------

/// `components.list` `{ "sizes": bool }` → `{ "components":
/// [tumr_installer::manage::ComponentHealth], "disk": DiskUsage }`. Verifies every recorded component
/// (starts JDK/Node once). Counting the sizes reads hundreds of thousands of files; without them
/// (`sizes: false`) the answer comes at once, `disk` is null and every size 0 (TB-97). Scope: observe.
pub const COMPONENTS_LIST: &str = "components.list";
/// `components.remove` [`RemoveComponentParams`] → `tumr_installer::manage::Removed`. Managed
/// components only. Scope: admin.
pub const COMPONENTS_REMOVE: &str = "components.remove";
/// `components.repair` → `{ "removed": [Removed] }`: removes broken managed components so the
/// next `install.start` restores them. Scope: admin.
pub const COMPONENTS_REPAIR: &str = "components.repair";
/// `components.clean` → `{ "freed_bytes": u64 }`: download cache and old logs. With
/// `{ "leftovers": true }` only the states of stopped emulators that TUMR never loads (OPT-126).
/// Scope: admin.
pub const COMPONENTS_CLEAN: &str = "components.clean";
/// `admin.run` [`AdminRunParams`] → [`AdminRunResult`]. Starts the elevated helper for one
/// fixed action; Windows shows its UAC prompt. Scope: admin.
pub const ADMIN_RUN: &str = "admin.run";

/// `core.shutdown` → [`ShutdownAccepted`]. Scope: admin.
pub const SHUTDOWN: &str = "core.shutdown";

// ---- auth ---------------------------------------------------------------------------------

/// `auth.login` [`LoginParams`] → [`LoginResult`]. No authentication needed.
pub const AUTH_LOGIN: &str = "auth.login";
/// `auth.client.create` [`CreateClientParams`] → [`CreateClientResult`]. Scope: admin.
pub const AUTH_CLIENT_CREATE: &str = "auth.client.create";
/// `auth.client.list` → `Vec<ClientInfo>`. Scope: admin.
pub const AUTH_CLIENT_LIST: &str = "auth.client.list";
/// `auth.client.revoke` [`RevokeClientParams`] → [`RevokeClientResult`]. Scope: admin.
pub const AUTH_CLIENT_REVOKE: &str = "auth.client.revoke";

// ---- agents (Phase 6) ---------------------------------------------------------------------------

/// `runtime.digest` [`DigestParams`] → [`Digest`]-shaped JSON (≤ 1 KB): session, device, app,
/// run state, problem counts, up to 3 new problems since `since`, the next cursor. The first
/// call an agent makes after each change (MCP `runtime_status`). Scope: observe.
pub const RUNTIME_DIGEST: &str = "runtime.digest";
/// `agent.check` [`AgentCheckParams`] → `{ status: ok|not_running|busy, problems: [{fp,
/// category, at, msg, count}], cursor, alive }` (HOOK-001): waits until the file watcher and any
/// rebuild or reload it started have finished, then returns the app-code problems an agent should
/// fix: every open build problem (they are cleared by the next good build) and runtime / crash
/// problems seen after `since`. Called by the agents' stop hooks (`tumr agent hook`), so an agent
/// cannot finish its turn while the app it changed does not build or crashes. Scope: observe.
pub const AGENT_CHECK: &str = "agent.check";
/// AG-01: an agent's fix-loop settings (`{ "client": "claude-code" }` → [`LoopSettings`]).
/// Scope: observe (the stop hook reads its own).
pub const AGENT_LOOP: &str = "agent.loop";
/// AG-01: saves an agent's fix-loop settings ([`LoopSettings`] plus `client`). Admin only.
pub const AGENT_LOOP_SET: &str = "agent.loop.set";
/// AG-01: asks the user in the TUMR window whether to send the agent back
/// (`{ "action": …, "detail": … }`); waits for the answer like other approvals and is asked
/// every time. Answer: `{ "allowed": true }`, or a `forbidden` error when declined or unanswered.
/// Scope: observe.
pub const AGENT_LOOP_ASK: &str = "agent.loop.ask";
/// `agent.note` [`AgentNoteParams`] → `{}`: a line in the home screen's agent feed, written by
/// `tumr mcp` (an agent connected through its plugin) and the stop hook (the loop gave up on a
/// problem). Scope: observe.
pub const AGENT_NOTE: &str = "agent.note";
/// `approvals.list` → `{ pending: [{id, client, action, detail, created_ms}] }`: requests from
/// agents waiting for the user (running an ungranted project, switching the device). Scope: admin.
pub const APPROVALS_LIST: &str = "approvals.list";
/// `approvals.decide` [`DecideParams`] → `{ id, decision }`. `always` also records a grant so
/// the same request from that client no longer asks. Scope: admin.
pub const APPROVALS_DECIDE: &str = "approvals.decide";
/// `audit.list` [`AuditParams`] → `{ entries: [{at_unix, client_id, action, detail}] }`: what
/// non-admin clients (agents) called, newest first. Scope: admin.
pub const AUDIT_LIST: &str = "audit.list";
/// `auth.client.grants` [`GrantsParams`] → `{ id, grants }`: set a client's grants
/// (`project:<folder>`, `device:switch`); an empty list removes them. Scope: admin.
pub const AUTH_CLIENT_GRANTS: &str = "auth.client.grants";

/// Scope names used on the wire.
pub mod scopes {
    pub const OBSERVE: &str = "observe";
    pub const INTERACT: &str = "interact";
    pub const CONTROL: &str = "control";
    pub const ADMIN: &str = "admin";
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pong {
    pub pong: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreInfo {
    pub version: String,
    pub api_version: u32,
    pub pid: u32,
    pub uptime_s: u64,
    /// Home folder (config, database, logs).
    pub data_root: String,
    /// Toolchains folder (SDKs, images, caches); same as `data_root` unless configured.
    #[serde(default)]
    pub toolchains_root: String,
    /// OPT-139: what TUMR and each kind of tool it started take of the PC right now.
    #[serde(default)]
    pub load: Vec<LoadPart>,
    /// OPT-144: the PC runs on its battery now.
    #[serde(default)]
    pub on_battery: bool,
    /// OPT-144: `auto` (TUMR saves the battery when the PC is not plugged in) or `off`.
    #[serde(default)]
    pub battery_mode: String,
}

/// One line of [`CoreInfo::load`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoadPart {
    /// `core`, `emulator`, `java`, `build`, `flutter`, `node`, `adb` or `other`.
    pub id: String,
    pub title: String,
    /// Reserved memory, as Task Manager's column "Commit size" shows it.
    pub memory_mb: u64,
    /// Percent of the whole PC, not of one processor.
    pub cpu_percent: u32,
    pub programs: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShutdownAccepted {
    pub stopping: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPlanParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// Run a fresh environment scan instead of using the stored one.
    #[serde(default)]
    pub rescan: bool,
    /// CRT-A: plan for a project that does not exist yet, of this TUMR Create framework
    /// (`expo`, `react-native`, `flutter`, `kotlin`, `java`); `path` is where it will go.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub framework: Option<String>,
    /// OPT-9: `emulator`, `phone` or `both`; missing = the saved choice (`settings.run_on`),
    /// else `emulator`. `phone` leaves out the emulator and its system image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// MATE-144: plan with the Flutter that TUMR Mate carries, though an older one would do.
    #[serde(default)]
    pub mate_flutter: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SizeAddParams {
    /// 1 to 24 characters a-z, 0-9 and -; the size's id becomes `custom-<name>`.
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub density: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagonal_in: Option<f64>,
    /// `true`: an exact size (an emulator of its own with this screen, restarted on a switch);
    /// `false`: fast, on the standard emulator.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// App module (missing: the one `tumr run` takes).
    #[serde(default)]
    pub module: Option<String>,
    /// TB-01: the release APK and AAB instead of the debug APK, for every framework.
    #[serde(default)]
    pub release: bool,
    /// With `release`: sign with the debug key, to try the release build on a device.
    #[serde(default)]
    pub debug_key: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// Gradle projects: only this module's tests (missing: every module with tests).
    #[serde(default)]
    pub module: Option<String>,
    /// Answer `status: "busy"` with the current step after this time; the tests go on and the next
    /// call returns their result. Default: answer when they ended.
    #[serde(default)]
    pub answer_after_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugKeyParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// `tumr`, `studio` or a keystore's absolute path; missing: only show.
    #[serde(default)]
    pub use_key: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServeParams {
    /// Absolute path of the project folder.
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServeStopParams {
    /// Project folder; all dev servers without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeRemoveParams {
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ProfilesParams {
    /// API level of the system image; newest installed when omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateDeviceParams {
    /// Profile id: `compact`, `standard`, `large`, `fold`, `flip`, `tablet`.
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BootDeviceParams {
    /// Profile id (see [`CreateDeviceParams`]).
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
    /// Ignore the warm snapshot and boot cold (a fresh snapshot is saved afterwards).
    #[serde(default)]
    pub cold: bool,
    /// Show the emulator's own window (debugging only; the product preview is headless).
    #[serde(default)]
    pub window: bool,
    /// GPU mode: `host` (default, DEC-006), or `swiftshader` (software graphics) for machines
    /// whose GPU driver fails; older names (`swiftshader_indirect`, `angle_indirect`) still work.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRefParams {
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
}

/// Parameters of [`DEVICE_STOP`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StopDeviceParams {
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
    /// End it as soon as its state is saved, instead of letting it sleep first.
    #[serde(default)]
    pub now: bool,
}

/// Parameters of [`DEVICE_AUTHORIZE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorizeParams {
    /// Opaque device ID (`d-…`) from `device.list` `registry`.
    pub id: String,
    /// Seconds to wait for the user to accept (default 60, at most 300; 0 = only report).
    #[serde(default = "default_auth_timeout")]
    pub timeout_s: u64,
}

fn default_auth_timeout() -> u64 {
    60
}

/// Parameters of the `device.logs*` methods (USB-401).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceLogsParams {
    /// Device ID (`d-…`); default: the session's device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Only lines of this app's processes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Lowest level: `V` `D` `I` `W` `E` `F`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Case-insensitive text (or tag) search.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grep: Option<String>,
    /// Only lines at or after this time (Unix ms, device clock).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_ms: Option<u64>,
    /// `device.logs_delete`: the user confirmed.
    #[serde(default)]
    pub confirm: bool,
    /// `device.logs_delete`: every device's retained logs.
    #[serde(default)]
    pub all: bool,
}

/// Parameters of [`DEVICE_SELECT`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectDeviceParams {
    /// Opaque device ID (`d-…`) from `device.list` `registry`; `None` clears the selection.
    #[serde(default)]
    pub id: Option<String>,
}

/// Parameters of [`DEVICE_INFO`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceInfoParams {
    /// Opaque device ID (`d-…`) from `device.list` `registry`.
    pub id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// USB-601: `device.screenshot` / `device.ui` for agents: on a phone, refused unless the
    /// session's app is in front (an agent never captures the user's other apps).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_app_only: bool,
    /// TB-21: on a phone the check above is the default for everyone; a person can switch it
    /// off on purpose (`--any-app` in the CLI, the Desktop app's own screenshot button).
    /// Ignored when `own_app_only` is set, and never honoured for callers without admin rights.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any_app: bool,
    /// `device.screenshot` only: scale the image down to at most this width (emulators scale
    /// on their side; physical devices return full size).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_width: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputAction {
    Tap,
    Swipe,
    Text,
    Key,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub action: InputAction,
    /// tap / swipe start (device pixels)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    /// swipe end
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x2: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y2: Option<i32>,
    /// swipe duration (default 300 ms)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// `home`, `back`, `recents`, `enter`, `delete`, `tab`, `escape`, `menu`, `power`,
    /// `volume_up`, `volume_down`, `up`, `down`, `left`, `right`, `wakeup`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// TB-21: on a phone, refused unless the session's app is in front (the default).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub own_app_only: bool,
    /// TB-21: a person's explicit switch to act on any app (see [`TargetParams::any_app`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub any_app: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PostureParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// `closed`, `half-opened`, `opened` (an angle wins when both are given)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posture: Option<String>,
    /// Hinge angle in degrees: 0 closed, 90 half open, 180 open flat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<f32>,
}

/// Parameters of [`DEVICE_FINGERPRINT`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FingerprintParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Enrolled finger id, 1-10 (default 1).
    #[serde(default = "default_finger")]
    pub id: i32,
    /// `tap` (default), `down` or `up`.
    #[serde(default = "default_touch")]
    pub touch: String,
}

fn default_profile() -> String {
    "standard".into()
}

fn default_finger() -> i32 {
    1
}

fn default_touch() -> String {
    "tap".into()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallAppParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Absolute path of the APK.
    pub apk: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    pub package: String,
    /// `app.launch` only: activity (`.Main` or `pkg/.Main`); default the launcher activity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<String>,
    /// USB-207: `app.clear_data` / `app.uninstall` only: the user confirmed (data is deleted).
    #[serde(default)]
    pub confirm: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateStatusParams {
    /// A phone's id or an emulator's serial; the device in use without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateCheckParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// A phone's id or an emulator's serial; the device in use without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Another Mate's package (default: the standard Mate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateSendParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Mate's package; default: the standard Mate with the project's Expo and React Native
    /// (`path`), else the newest standard one, else the custom one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// The project's folder, to choose between two standard Mates.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// `tumr_mate::link::Project`: id, name, engine, url, component.
    pub project: serde_json::Value,
    /// The built file (Kotlin / Java APK, Flutter assets as ZIP).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateWifiParams {
    /// Paired phones may connect, or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on: Option<bool>,
    /// The id of a phone whose pairing ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forget: Option<String>,
    /// The code is not shown any more: it stops working.
    #[serde(default)]
    pub hide_code: bool,
    /// MATE-166: the ids in the owner's order; the first one that is here gets a project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<Vec<String>>,
    /// The id of a phone and its new name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rename: Option<(String, String)>,
    /// MATE-167: a project opens on all paired devices that are here, not only on the first one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub together: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateDemoParams {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateListParams {
    /// A phone's id or an emulator's serial; the device in use without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateCleanParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Folders, names or ids; empty: every project with an own app.
    #[serde(default)]
    pub projects: Vec<String>,
    /// Also delete the projects' files and data in Mate.
    #[serde(default)]
    pub forget: bool,
    /// A person has said yes; without it nothing is removed.
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateInstallParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Absolute path of Mate's APK. Empty: its release, downloaded and checked first.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub apk: String,
    /// A person said yes to what the call without it answered.
    #[serde(default)]
    pub confirmed: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MateBuildParams {
    /// Project folders. The ones the custom Mate was built for before stay in it.
    pub paths: Vec<String>,
    /// Only for these: the parts of other projects are left out.
    #[serde(default)]
    pub only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The folder of TUMR Mate's source (default: its release).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// A person said yes to what the call without it answered.
    #[serde(default)]
    pub confirmed: bool,
}

/// Parameters of [`AGENT_CHECK`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCheckParams {
    /// The agent's project folder; only a run of this folder is checked. Empty: the current run,
    /// whatever its folder (the `wait_for_app` MCP tool, which does not know the agent's folder).
    #[serde(default)]
    pub project: String,
    /// Problem cursor from the previous check (0: all runtime / crash problems of the run).
    #[serde(default)]
    pub since: u64,
    /// The Core start the cursor belongs to (`epoch` of the previous answer). Problem numbers
    /// restart with the Core: a cursor from an earlier start would hide new problems.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub epoch: Option<u64>,
    /// A connection test (`tumr agent doctor`): answer, but record nothing (feed, flags).
    #[serde(default)]
    pub probe: bool,
    /// How long to wait for a rebuild to finish; capped at [`AGENT_CHECK_MAX_MS`]. Default 120 s.
    /// The wait is conditional: with nothing building it returns after the watcher's debounce;
    /// while a build or reload runs it waits for it, however long, up to this limit, and then
    /// answers `busy` with what is running and for how long.
    #[serde(default = "default_check_ms")]
    pub timeout_ms: u64,
}

fn default_check_ms() -> u64 {
    120_000
}

/// The longest [`AGENT_CHECK`] waits for a build (the stop hooks get 600 s from their agent).
pub const AGENT_CHECK_MAX_MS: u64 = 580_000;

/// Parameters of [`AGENT_NOTE`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentNoteParams {
    /// `connected` (an agent connected itself through its plugin) or `gave_up` (the loop stopped
    /// on a problem the agent did not get past).
    pub kind: String,
    pub message: String,
}

/// Parameters of [`SESSION_WAIT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionWaitParams {
    /// The `version` the client has seen (0: answer at once with the current one).
    #[serde(default)]
    pub since: u64,
    /// How long to wait for a change; capped at 60 s. Default 25 s.
    #[serde(default = "default_wait_ms")]
    pub timeout_ms: u64,
}

fn default_wait_ms() -> u64 {
    25_000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StartSessionParams {
    /// Device size class of the emulator (ignored when `device` is given).
    #[serde(default = "default_profile")]
    pub profile: String,
    /// USB-106: a phone, by its opaque ID from `device.list` (`d-…`), instead of an emulator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api: Option<String>,
    /// Boot cold (ignore the warm snapshot).
    #[serde(default)]
    pub cold: bool,
    /// APK to install and launch after boot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub apk: Option<String>,
    /// Package to launch (already installed, or the APK's package).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
    /// HW-02: GPU mode for this start (`host` or `swiftshader`); a
    /// running emulator in another mode is restarted. Default: `[device] gpu`, else the mode of
    /// the last successful start, else `host`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewOpenParams {
    /// Allow input from the window (default true).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interact: Option<bool>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfTestParams {
    /// Number of timed taps (default 20).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub taps: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RotateParams {
    /// `left` (default) or `right`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunParams {
    /// Absolute path of the project folder.
    pub path: String,
    /// USB-106: run on this phone (opaque ID `d-…`) instead of an emulator.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    /// Device size class (default `standard`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    #[serde(default)]
    pub cold: bool,
    /// ADP-006: reload on saved files (default on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watch: Option<bool>,
    /// HW-02: GPU mode for this start (`host` or `swiftshader`); a
    /// running emulator in another mode is restarted. Default: `[device] gpu`, else the mode of
    /// the last successful start, else `host`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu: Option<String>,
    /// TB-02: the app module to build when the project has several (`app`, `wear`, …);
    /// remembered for the folder's later runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<String>,
    /// TMW-03: `preview` opens the project inside TUMR Mate; default: as its own app. TMW-04: `full`:
    /// as its own app that belongs to Mate's list, without an icon on the home screen; `auto`: the
    /// way chosen last for this project, else `preview`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub route: Option<String>,
    /// TMW-03: with `preview`: open it also when parts of it will not work in TUMR Mate.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub accept_limits: bool,
    /// TMW-04: with `full`: the app keeps its icon on the home screen (`false`: no icon again).
    /// Remembered for the project.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show_icon: Option<bool>,
    /// MATE-126: with `full`, after a person's yes: make the `android` folder an Expo project needs
    /// for its own app (`expo prebuild`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub prebuild: bool,
    /// TB-74: answer `status: "busy"` with the current step after this time; the run goes on, and
    /// `agent.check` tells how it ends. Default: answer when the run ended.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer_after_ms: Option<u64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReloadParams {
    /// `hot` (default), `restart` or `full`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunStatusParams {
    /// Only events after this cursor (from the previous call).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticsParams {
    /// Only entries new or repeated after this cursor.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// `environment`, `build`, `runtime`, `crash`, `device` or `network`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// Include stack frames (default: only their number).
    #[serde(default)]
    pub stack: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiagnosticGetParams {
    pub fingerprint: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogsParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    /// `tool`, `tumr` or `logcat`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Lowest level shown: `V` `D` `I` `W` `E` `F`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// Case-insensitive text (or tag) filter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grep: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdapterCheckParams {
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectPathParams {
    /// Absolute path of the project folder.
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustParams {
    pub path: String,
    /// `false` removes trust.
    #[serde(default = "yes")]
    pub trusted: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustResult {
    pub path: String,
    pub trusted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptLicenceParams {
    /// Licence id, e.g. `android-sdk-license`.
    pub id: String,
    /// SHA-256 of the exact text that was shown to the user (from `install.prepare`).
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AcceptLicenceResult {
    pub accepted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallStarted {
    pub job_id: String,
    pub steps: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct JobParams {
    /// Job id; the latest job when omitted (status only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelResult {
    pub cancelling: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoveComponentParams {
    pub id: String,
    /// Remove even if other components depend on it.
    #[serde(default)]
    pub force: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminRunParams {
    /// `enable-whpx` | `enable-long-paths` | `allow-phones`
    pub action: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdminRunResult {
    pub action: String,
    /// `already-on` | `done` | `restart-required` | `declined` | `failed` | `needs-firmware`
    pub status: String,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginParams {
    pub token: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoginResult {
    pub client_id: String,
    pub name: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DigestParams {
    /// Cursor from the previous digest (`"<problems>.<events>"`); only changes after it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DecideParams {
    pub id: String,
    /// `allow` or `deny`.
    pub decision: String,
    /// With `allow`: remember it (records a grant for the client).
    #[serde(default)]
    pub always: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GrantsParams {
    pub id: String,
    pub grants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateClientParams {
    pub name: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateClientResult {
    pub id: String,
    /// Shown once. The Core stores only its hash.
    pub token: String,
    pub scopes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    pub id: String,
    pub name: String,
    pub scopes: Vec<String>,
    pub created_unix: u64,
    /// MCP-003 grants (`project:<folder>`, `device:switch`).
    #[serde(default)]
    pub grants: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokeClientParams {
    pub id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RevokeClientResult {
    pub revoked: bool,
}

/// Result of one doctor check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub id: String,
    pub title: String,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DoctorReport {
    pub checks: Vec<Check>,
}

impl DoctorReport {
    /// Worst status across all checks.
    #[must_use]
    pub fn overall(&self) -> CheckStatus {
        if self.checks.iter().any(|c| c.status == CheckStatus::Fail) {
            CheckStatus::Fail
        } else if self.checks.iter().any(|c| c.status == CheckStatus::Warn) {
            CheckStatus::Warn
        } else {
            CheckStatus::Ok
        }
    }
}

/// AG-01: how an agent's stop hook may send it back to fix the app. Settings saved by 0.1.39 may
/// still hold a fix budget (removed, owner 2026-12-23): it is ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoopSettings {
    /// `auto` (send back by itself), `ask` (the user allows each send-back) or `off` (never;
    /// problems are only listed).
    pub mode: String,
    /// Auto and Ask: at most this many send-backs per prompt, even when the problems change.
    pub cap: u32,
}

impl Default for LoopSettings {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            cap: 10,
        }
    }
}

impl LoopSettings {
    /// The settings when they are valid: a known mode and a cap of 1–100.
    pub fn validate(self) -> Result<Self, String> {
        if !matches!(self.mode.as_str(), "auto" | "ask" | "off") {
            return Err("mode must be auto, ask or off".into());
        }
        if !(1..=100).contains(&self.cap) {
            return Err("cap must be between 1 and 100 send-backs".into());
        }
        Ok(self)
    }
}
