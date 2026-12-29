//! DEV-005: app lifecycle on a device through the product's adb server (DEC-017: adb instead
//! of Android CLI for speed; Android CLI stays the SDK package backend).
//!
//! install (`adb install -r -t`), launch (launcher activity via `cmd package resolve-activity`,
//! `am start -W`), stop (`am force-stop`), uninstall (`pm uninstall`), state (`pidof`).

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::adb;
use crate::server::AdbServer;

/// Package names are `a.b_c` style; anything else is refused before it reaches a shell.
#[must_use]
pub fn valid_package(p: &str) -> bool {
    !p.is_empty()
        && p.len() <= 255
        && p.contains('.')
        && p.split('.').all(|seg| {
            !seg.is_empty() && seg.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
}

/// Component names `pkg/.Activity` or `pkg/pkg.Activity`.
#[must_use]
pub fn valid_component(c: &str) -> bool {
    c.split_once('/').is_some_and(|(p, a)| {
        valid_package(p)
            && !a.is_empty()
            && a.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '.' || ch == '$')
    })
}

fn check_package(p: &str) -> Result<(), String> {
    if valid_package(p) {
        Ok(())
    } else {
        Err(format!("'{p}' is not a valid Android package name"))
    }
}

/// `package: name='…'` from `aapt2 dump badging`.
#[must_use]
pub fn parse_badging_package(text: &str) -> Option<String> {
    let line = text.lines().find(|l| l.starts_with("package:"))?;
    let at = line.find("name='")? + 6;
    let end = line[at..].find('\'')? + at;
    Some(line[at..end].to_string())
}

/// OPT-114: what `aapt2 dump badging` says about an APK. One install asks several questions; the
/// answer of the last APK is kept for its path, size and time, so aapt2 runs once.
///
/// # Errors
/// aapt2 does not run, or cannot read the file.
pub fn badging(aapt2: &Path, apk: &Path) -> Result<std::sync::Arc<str>, String> {
    use std::sync::{Arc, Mutex, PoisonError};
    type Key = (std::path::PathBuf, u64, std::time::SystemTime);
    static LAST: Mutex<Option<(Key, Arc<str>)>> = Mutex::new(None);
    let last = || LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let key = std::fs::metadata(apk)
        .and_then(|m| Ok((apk.to_path_buf(), m.len(), m.modified()?)))
        .ok();
    if let Some((_, text)) = last().as_ref().filter(|(k, _)| Some(k) == key.as_ref()) {
        return Ok(text.clone());
    }
    let out = Command::new(aapt2)
        .args(["dump", "badging"])
        .arg(apk)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("cannot run aapt2: {e}"))?;
    let text: Arc<str> = String::from_utf8_lossy(&out.stdout).into();
    if parse_badging_package(&text).is_none() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    if let Some(key) = key {
        *last() = Some((key, text.clone()));
    }
    Ok(text)
}

/// The class of the activity an APK opens with, also in a build without an icon.
#[must_use]
pub fn apk_activity(aapt2: &Path, apk: &Path) -> Option<String> {
    let text = badging(aapt2, apk).ok()?;
    let line = text
        .lines()
        .find_map(|l| l.strip_prefix("launchable-activity: name='"))?;
    line.split('\'').next().map(str::to_string)
}

/// Package name of an APK (`<build-tools>/aapt2 dump badging`).
pub fn apk_package(aapt2: &Path, apk: &Path) -> Result<String, String> {
    badging(aapt2, apk)
        .and_then(|t| parse_badging_package(&t).ok_or_else(String::new))
        .map_err(|e| format!("cannot read the package name of {}: {e}", apk.display()))
}

/// Newest `aapt2.exe` under `<sdk>/build-tools/*`.
#[must_use]
pub fn find_aapt2(sdk: &Path) -> Option<std::path::PathBuf> {
    let mut dirs: Vec<_> = std::fs::read_dir(sdk.join("build-tools"))
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("aapt2.exe").is_file())
        .collect();
    dirs.sort();
    dirs.pop().map(|d| d.join("aapt2.exe"))
}

/// TB-67: how an install error begins when the emulator's Android hangs: a fresh (cold) start
/// helps, the app is not at fault.
pub const EMULATOR_HANGS: &str = "the emulator's Android hangs and installs nothing";

/// TB-67: the longest install on an emulator, where nobody has to answer a prompt.
const EMULATOR_INSTALL: Duration = Duration::from_secs(180);

/// TB-93: after so long an install on a phone probably waits for a tap there.
const ASKS_AFTER: Duration = Duration::from_secs(12);

/// Tells the person that an install waits for them; set once by the Core.
pub static ON_WAIT: std::sync::OnceLock<Tell> = std::sync::OnceLock::new();
pub type Tell = Box<dyn Fn(&str) + Send + Sync>;

/// Phones may ask their person. `TUMR_PRETEND_PHONE=1` treats an emulator as one, for tests.
fn asks_person(serial: &str) -> bool {
    !serial.starts_with("emulator-") || std::env::var_os("TUMR_PRETEND_PHONE").is_some()
}

/// Whether the window in front, by its name only, is an install question: Android's own, or a
/// maker's check of a new app (`OnePlus`: `com.oplus.stdsp/….InstallGuideActivity`).
fn is_install_question(window: &str) -> bool {
    let w = window.to_ascii_lowercase();
    w.contains("install") && !w.contains("uninstall")
}

fn waiting_text(window: Option<&str>) -> &'static str {
    if window.is_some_and(is_install_question) {
        "your phone shows its own install question: tap Install there, and the start goes on"
    } else {
        "the phone is still installing the app; if it shows a question, or is locked, answer it there"
    }
}

/// TB-67: a refused app comes with Android's own code (`Failure [INSTALL_...]`); without one its
/// package service went away in the middle of the install.
fn no_reason(text: &str) -> bool {
    !text.contains("INSTALL_") && !text.contains("Failure") && !text.contains("Exception")
}

/// Waits for `adb install`. An emulator whose Android hangs (its app starter or package service,
/// some seconds after a saved state was loaded) never ends it: that is looked for every 10 s. A
/// phone may wait for its user, so there the install has no limit.
fn wait_install(mut child: Child, port: u16, serial: &str) -> Result<Output, String> {
    let start = Instant::now();
    let mut look = Duration::from_secs(10);
    let since = crate::cancel::since_now();
    let mut said = false;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        std::thread::sleep(Duration::from_millis(100));
        if since.cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(
                "the install was cancelled. If the phone still shows its question, close it there"
                    .into(),
            );
        }
        if !said && start.elapsed() > ASKS_AFTER && asks_person(serial) {
            said = true;
            if let Some(tell) = ON_WAIT.get() {
                tell(waiting_text(crate::focus::window(port, serial).as_deref()));
            }
        }
        if !serial.starts_with("emulator-") || start.elapsed() < look {
            continue;
        }
        if start.elapsed() > EMULATOR_INSTALL || crate::emulator::starts_no_apps(port, serial) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "{EMULATOR_HANGS} ({} s); start it fresh: `tumr device use standard --cold`",
                start.elapsed().as_secs()
            ));
        }
        look = start.elapsed() + Duration::from_secs(10);
    }
    child.wait_with_output().map_err(|e| e.to_string())
}

/// The version an APK carries: its name and its number, which decides what is newer.
#[must_use]
pub fn apk_version(aapt2: &Path, apk: &Path) -> Option<(String, u64)> {
    parse_version(&badging(aapt2, apk).ok()?)
}

/// `package: name='x' versionCode='7' versionName='1.2' …`
fn parse_version(badging: &str) -> Option<(String, u64)> {
    let line = badging.lines().find(|l| l.starts_with("package:"))?;
    let get = |key: &str| {
        let rest = &line[line.find(&format!(" {key}='"))? + key.len() + 3..];
        rest.split('\'').next()
    };
    Some((
        get("versionName").unwrap_or_default().to_string(),
        get("versionCode")?.parse().ok()?,
    ))
}

const NO_COMPILING: [&str; 2] = ["--dexopt-compiler-filter", "skip"];

/// The device refused [`NO_COMPILING`] itself, not the app.
fn knows_no_option(answer: &str) -> bool {
    let a = answer.to_ascii_lowercase();
    a.contains("unknown option") || a.contains("dexopt-compiler-filter")
}

/// Installs (or updates) an APK; debuggable test builds allowed (`-t`).
pub fn install(server: &AdbServer, serial: &str, apk: &Path) -> Result<(), String> {
    if !apk.is_file() {
        return Err(format!("{} does not exist", apk.display()));
    }
    let run = |more: &[&str]| -> Result<(Output, String), String> {
        let child = Command::new(&server.adb_exe)
            .args(["-P", &server.port.to_string(), "-s", serial])
            .args(["install", "-r", "-t"])
            .args(more)
            .arg(apk)
            .envs(&server.env)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("cannot run adb: {e}"))?;
        let out = wait_install(child, server.port, serial)?;
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        Ok((out, text))
    };
    // TB-88: some phones compile the whole app while they install it, for minutes with a large test
    // build that is replaced at the next change anyway. Older Androids do not know the option.
    let (mut out, mut text) = if serial.starts_with("emulator-") {
        run(&[])?
    } else {
        run(&NO_COMPILING)?
    };
    if knows_no_option(&text) {
        (out, text) = run(&[])?;
    }
    if out.status.success() && text.contains("Success") {
        Ok(())
    } else if serial.starts_with("emulator-") && no_reason(&text) {
        Err(format!(
            "{EMULATOR_HANGS}: it ended the install without a reason; start it fresh: `tumr device use standard --cold`"
        ))
    } else {
        let reason = text
            .lines()
            .find(|l| l.contains("Failure") || l.contains("error"))
            .unwrap_or(text.trim());
        Err(format!(
            "install failed: {}",
            explain_install_failure(reason.trim())
        ))
    }
}

/// USB-202: what an install failure means and what to do, keeping adb's own code at the end.
/// TUMR never uninstalls an app by itself (that deletes the app's data on the device).
#[must_use]
pub fn explain_install_failure(reason: &str) -> String {
    let has = |code: &str| reason.contains(code);
    let what = if has("INSTALL_FAILED_UPDATE_INCOMPATIBLE")
        || reason.contains("signatures do not match")
    {
        "the app is already on the device, signed with another key (an app-store version or a build from another PC). Uninstall it on the device, or with `tumr app uninstall <package>`, then run again. Uninstalling deletes that app's data; TUMR never does it by itself"
    } else if has("INSTALL_FAILED_VERSION_DOWNGRADE") {
        "the device has a newer version of the app (higher versionCode). Uninstall it on the device or raise `versionCode` in build.gradle, then run again"
    } else if has("INSTALL_FAILED_INSUFFICIENT_STORAGE") {
        "the device is out of storage. Free some space (Settings → Storage) and run again"
    } else if has("INSTALL_FAILED_OLDER_SDK") {
        "the app needs a newer Android version than the device has (its minSdk is higher)"
    } else if has("INSTALL_FAILED_NO_MATCHING_ABIS") {
        "the app has no native code for this device's CPU type; build it for the device's CPU"
    } else if reason.contains("allow TUMR Mate to install apps") {
        "Android does not let TUMR Mate install apps yet. Allow it on the phone (Settings → Apps → TUMR Mate → Install unknown apps), then run again"
    } else if has("INSTALL_FAILED_USER_RESTRICTED") {
        "the phone refused installs over USB. Allow them on the phone: accept the install prompt if one shows, or turn on Developer options → \"Install via USB\" (Xiaomi and some other makers)"
    } else if has("INSTALL_FAILED_ABORTED") || has("INSTALL_FAILED_USER_REJECTED") {
        "the install was declined or cancelled on the phone. Run again and accept the prompt on the phone"
    } else if has("INSTALL_FAILED_VERIFICATION_FAILURE")
        || has("INSTALL_FAILED_VERIFICATION_TIMEOUT")
    {
        "the phone's app verification (Google Play Protect) blocked the install. Allow it on the phone, or turn off \"Verify apps over USB\" in Developer options, then run again"
    } else if has("INSTALL_FAILED_DUPLICATE_PERMISSION")
        || has("INSTALL_FAILED_CONFLICTING_PROVIDER")
    {
        "another app on the device already defines the same permission or content provider (often an older copy under another package name). Uninstall that app, then run again"
    } else if has("INSTALL_FAILED_INVALID_APK") || has("INSTALL_PARSE_FAILED") {
        "the device could not read the APK. Rebuild (`tumr reload full`) and run again"
    } else if reason.trim() == "Performing Streamed Install" {
        // adb says no more than that when the phone hung up in the middle
        "the connection to the phone ended before the install did. Look at the phone, then run again"
    } else if reason.contains("device offline") || reason.contains("not found") {
        "the device was disconnected during the install. Check the cable and run again"
    } else {
        return reason.to_string();
    };
    format!("{what} ({reason})")
}

/// The launcher activity (`pkg/.MainActivity`) of an installed package.
pub fn launcher_activity(port: u16, serial: &str, package: &str) -> Result<String, String> {
    check_package(package)?;
    for category in ["android.intent.category.LAUNCHER", FULL_CATEGORY] {
        let out = adb::shell(
            port,
            serial,
            &format!("cmd package resolve-activity --brief -a android.intent.action.MAIN -c {category} {package}"),
        )
        .map_err(|e| e.to_string())?;
        let found = out.lines().map(str::trim).rfind(|l| valid_component(l));
        if let Some(l) = found {
            return Ok(l.to_string());
        }
    }
    Err(format!(
        "{package} has no launcher activity (is it installed?)"
    ))
}

/// TMW-04: takes the launcher entry's place in a build that TUMR made without an icon
/// (`no-icon.init.gradle`).
pub const FULL_CATEGORY: &str = "com.tumr.mate.category.FULL";

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Launched {
    pub component: String,
    /// `TotalTime` reported by `am start -W` (ms).
    pub total_ms: Option<u64>,
    pub pid: Option<u32>,
}

/// Values from `am start -W` output.
#[must_use]
pub fn parse_am_start(text: &str) -> (bool, Option<u64>, Option<String>) {
    let ok = text.lines().any(|l| l.trim() == "Status: ok");
    let total = text
        .lines()
        .find_map(|l| l.trim().strip_prefix("TotalTime:"))
        .and_then(|v| v.trim().parse().ok());
    let error = text
        .lines()
        .find(|l| l.starts_with("Error") || l.contains("Exception"))
        .map(|l| l.trim().to_string());
    (ok, total, error)
}

/// Starts the app (its launcher activity unless `activity` is given) and waits until it is drawn.
pub fn launch(
    port: u16,
    serial: &str,
    package: &str,
    activity: Option<&str>,
) -> Result<Launched, String> {
    check_package(package)?;
    let component = match activity {
        Some(a) if a.contains('/') => a.to_string(),
        Some(a) => format!("{package}/{a}"),
        None => launcher_activity(port, serial, package)?,
    };
    if !valid_component(&component) {
        return Err(format!("'{component}' is not a valid activity"));
    }
    // A device that has just booted (or a PC under heavy load) can drop `am start` with
    // "Broken pipe" or time out while its system UI catches up. Such failures are tried again
    // after a pause; an app that did start in the meantime counts as launched.
    let mut last = String::new();
    for attempt in 0..LAUNCH_ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(Duration::from_secs(5 * u64::from(attempt)));
        }
        let text = match adb::shell_bytes(
            port,
            serial,
            &format!("am start -W -n {component}"),
            Duration::from_secs(60),
        ) {
            Ok(out) => String::from_utf8_lossy(&out).into_owned(),
            Err(e) => {
                let e = e.to_string();
                if !transient_launch_failure(&e) {
                    return Err(e);
                }
                last = e;
                continue;
            }
        };
        let (ok, total_ms, error) = parse_am_start(&text);
        if ok {
            return Ok(Launched {
                component,
                total_ms,
                pid: pid(port, serial, package),
            });
        }
        let message = error.unwrap_or_else(|| format!("launch failed: {}", text.trim()));
        if !transient_launch_failure(&text) {
            return Err(message);
        }
        if let Some(p) = pid(port, serial, package) {
            if in_front(port, serial, package) {
                return Ok(Launched {
                    component,
                    total_ms: None,
                    pid: Some(p),
                });
            }
        }
        last = message;
    }
    Err(last)
}

/// How many times `launch` tries `am start` when the device is too busy to answer.
const LAUNCH_ATTEMPTS: u32 = 4;

/// A launch failure that comes from a busy or just-booted device, not from the app.
#[must_use]
pub fn transient_launch_failure(text: &str) -> bool {
    const SIGNS: [&str; 7] = [
        "Broken pipe",
        "Status: timeout",
        "LaunchState: UNKNOWN",
        "Failure calling service",
        "Can't find service",
        "device offline",
        // no answer within the time limit; Windows words it in its own language
        "os error 10060",
    ];
    SIGNS.iter().any(|s| text.contains(s))
}

/// Whether the package's window has the focus.
#[must_use]
pub fn in_front(port: u16, serial: &str, package: &str) -> bool {
    adb::shell(port, serial, "dumpsys window | grep mCurrentFocus")
        .is_ok_and(|o| o.contains(&format!(" {package}/")))
}

/// PID of the app's main process, if it runs.
#[must_use]
pub fn pid(port: u16, serial: &str, package: &str) -> Option<u32> {
    if !valid_package(package) {
        return None;
    }
    adb::shell(port, serial, &format!("pidof {package}"))
        .ok()?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Whether the app's main process runs; `None` when the device did not answer (unplugged).
#[must_use]
pub fn runs(port: u16, serial: &str, package: &str) -> Option<bool> {
    if !valid_package(package) {
        return None;
    }
    let out = adb::shell(port, serial, &format!("pidof {package}; echo asked")).ok()?;
    let mut words = out.split_whitespace();
    let first = words.next()?;
    Some(first != "asked")
}

/// TB-50: why the app's process is gone, in the words of the device log: its crash, or the reason
/// Android gave when it ended the process (`start timeout`).
#[must_use]
pub fn why_gone(port: u16, serial: &str, package: &str) -> Option<String> {
    let cmd = "logcat -d -v brief -t 4000 -s ActivityManager:I AndroidRuntime:E";
    let out = adb::shell_bytes(port, serial, cmd, Duration::from_secs(10)).ok()?;
    parse_why_gone(&String::from_utf8_lossy(&out), package).or_else(|| {
        // a phone with a short log may have lost the lines; Android (11 and newer) keeps the last
        // ends of every app
        let cmd = format!("dumpsys activity exit-info {package}");
        parse_exit_info(&adb::shell(port, serial, &cmd).ok()?)
    })
}

/// TB-62: whether a reason of [`why_gone`] is a normal end: the user changed one of the app's
/// permissions, or closed the app.
#[must_use]
pub fn is_no_crash(why: &str) -> bool {
    let w = why.to_lowercase();
    ["permission", "user requested", "remove task"]
        .iter()
        .any(|k| w.contains(k))
        && !w.starts_with("it crashed")
}

/// The newest end of an app in `dumpsys activity exit-info`, unless TUMR ended it.
#[must_use]
pub fn parse_exit_info(text: &str) -> Option<String> {
    let line = |key: &str| text.lines().find_map(|l| l.split_once(key).map(|(_, r)| r));
    let reason = line(" reason=")?;
    let name = reason.split_once('(')?.1.split_once(')')?.0.trim();
    let said = line(" description=")
        .and_then(|d| d.split(" state=").next())
        .map(str::trim)
        .filter(|d| !d.is_empty() && *d != "null");
    if said.is_some_and(|d| d.starts_with("stop ")) {
        return None;
    }
    let name = name.to_lowercase();
    Some(match said {
        Some(d) => format!("Android ended it: {name} ({d})"),
        None => format!("Android ended it: {name}"),
    })
}

/// The newest reason in the text of [`why_gone`].
#[must_use]
pub fn parse_why_gone(log: &str, package: &str) -> Option<String> {
    let process = format!("Process: {package},");
    let killed = format!(":{package}/");
    let mut why = None;
    let mut lines = log.lines().peekable();
    while let Some(l) = lines.next() {
        if l.contains(&process) {
            // the exception is the line after `Process: …, PID: …`
            if let Some(e) = lines.peek().and_then(|n| n.split_once("): ")) {
                why = Some(format!("it crashed: {}", e.1.trim()));
            }
        } else if let Some((_, rest)) = l
            .split_once("Killing ")
            .filter(|(_, rest)| rest.contains(&killed))
        {
            let reason = rest.rsplit_once("): ").map_or("", |(_, r)| r.trim());
            // `stop com.x due to from pid …`: ended by TUMR itself before the start; a crash is
            // followed by Android cleaning up
            if !reason.is_empty() && !reason.starts_with("stop ") && !reason.contains("crash") {
                why = Some(format!("Android ended it: {reason}"));
            }
        }
    }
    why
}

/// TB-12: whether a process belongs to the app: the package itself or one of its own processes
/// (`com.example:rn1`, Android's name for `android:process=":rn1"`).
#[must_use]
pub fn is_app_process(name: &str, package: &str) -> bool {
    name == package
        || name
            .strip_prefix(package)
            .is_some_and(|r| r.starts_with(':'))
}

/// TB-12: `(pid, name)` of every process of the app in `ps -A -o PID,NAME` output.
#[must_use]
pub fn parse_app_pids(ps: &str, package: &str) -> Vec<(u32, String)> {
    ps.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let pid = it.next()?.parse().ok()?;
            let name = it.next()?;
            is_app_process(name, package).then(|| (pid, name.to_string()))
        })
        .collect()
}

/// TB-12: every running process of the app (main first), not only the one `pidof` names.
#[must_use]
pub fn pids(port: u16, serial: &str, package: &str) -> Vec<(u32, String)> {
    if !valid_package(package) {
        return Vec::new();
    }
    let mut v = adb::shell(port, serial, "ps -A -o PID,NAME")
        .map(|o| parse_app_pids(&o, package))
        .unwrap_or_default();
    v.sort_by_key(|(_, n)| n != package);
    v
}

pub fn force_stop(port: u16, serial: &str, package: &str) -> Result<(), String> {
    check_package(package)?;
    adb::shell(port, serial, &format!("am force-stop {package}"))
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// OPT-111: lets Android check an app's code once instead of at every start: a freshly installed
/// debug app is read straight from its APK. Measured on the emulator: 1.9 s once, then the Kotlin
/// sample opens in 0.8 s instead of 2.1 s. The app goes on running, and nothing in it changes. Only
/// for TUMR's own emulator (on phones TUMR leaves this out on purpose, TB-88).
pub fn check_code_once(port: u16, serial: &str, package: &str) {
    if !serial.starts_with("emulator-") || !valid_package(package) {
        return;
    }
    let cmd = format!(
        "dumpsys package {package} | grep -q 'status=run-from-apk' && cmd package compile -m verify {package}"
    );
    let _ = adb::shell_bytes(port, serial, &cmd, Duration::from_secs(60));
}

/// USB-207: stops an app gently (`am stop-app`, Android 14+): its scheduled alarms and jobs
/// stay. Older Android has no gentle stop: then it force-stops and says so. Returns how.
///
/// # Errors
/// Invalid package or adb failure.
pub fn stop_app(port: u16, serial: &str, package: &str) -> Result<&'static str, String> {
    check_package(package)?;
    let out =
        adb::shell(port, serial, &format!("am stop-app {package}")).map_err(|e| e.to_string())?;
    if out.contains("Unknown command") || out.contains("Error") || out.contains("Exception") {
        force_stop(port, serial, package)?;
        return Ok("force-stop (this Android has no gentle stop)");
    }
    Ok("stop-app")
}

/// USB-207: deletes the app's data and cache on the device (`pm clear`). The caller asks the
/// user first: this cannot be undone.
///
/// # Errors
/// Invalid package, adb failure, or the device refused.
/// `own_build`: the app is the one TUMR built and installed in this session. Only then may a
/// phone that refuses `pm clear` be cleared through the app's debug access (USB-702).
pub fn clear_data(
    port: u16,
    serial: &str,
    package: &str,
    own_build: bool,
) -> Result<&'static str, String> {
    check_package(package)?;
    let out =
        adb::shell(port, serial, &format!("pm clear {package}")).map_err(|e| e.to_string())?;
    if out.trim().ends_with("Success") {
        return Ok("pm clear");
    }
    // USB-602: some phones (seen on OxygenOS 17) refuse `pm clear` over USB debugging
    // (`CLEAR_APP_USER_DATA`). A debug build — every app TUMR builds — can still be cleared
    // through its own debug access: stop it, then empty its private folders.
    let refused = out.contains("CLEAR_APP_USER_DATA") || out.contains("SecurityException");
    if refused && !own_build {
        return Err(format!(
            "this phone does not let USB debugging clear an app's data (it refuses `pm clear`), and TUMR clears another way only for the app it built and installed in this session. Clear it on the phone: Settings → Apps → {package} → Storage → Clear data"
        ));
    }
    if refused {
        let _ = force_stop(port, serial, package);
        let cmd = format!(
            "run-as {package} sh -c 'rm -rf files cache code_cache databases shared_prefs no_backup app_* && echo TUMR_CLEARED'"
        );
        if adb::shell(port, serial, &cmd).is_ok_and(|o| o.contains("TUMR_CLEARED")) {
            return Ok("debug access (run-as); external storage not touched");
        }
        return Err(format!(
            "this phone does not let USB debugging clear an app's data (it refuses `pm clear`), and {package} could not be cleared through its debug access. Clear it on the phone: Settings → Apps → {package} → Storage → Clear data"
        ));
    }
    Err(format!(
        "clearing the app's data failed: {}",
        out.trim().lines().next().unwrap_or("")
    ))
}

/// USB-207: what `dumpsys package <pkg>` says about an installed app.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct PackageInfo {
    pub package: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_code: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_sdk: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_sdk: Option<u32>,
    pub debuggable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_install: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_update: Option<String>,
    /// Who installed it (`com.android.shell` = adb, `com.android.vending` = Play Store).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installer: Option<String>,
}

/// USB-207: package information, `None` when the app is not installed.
#[must_use]
pub fn package_info(port: u16, serial: &str, package: &str) -> Option<PackageInfo> {
    if !valid_package(package) {
        return None;
    }
    let out = adb::shell(port, serial, &format!("dumpsys package {package}")).ok()?;
    parse_package_info(&out, package)
}

/// Parses the `Package [<pkg>]` block of `dumpsys package <pkg>`.
#[must_use]
pub fn parse_package_info(text: &str, package: &str) -> Option<PackageInfo> {
    let head = format!("Package [{package}]");
    let start = text.find(&head)?;
    let block: Vec<&str> = text[start..]
        .lines()
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with("Package ["))
        .collect();
    let mut info = PackageInfo {
        package: package.to_string(),
        ..PackageInfo::default()
    };
    for l in block {
        let t = l.trim();
        for part in t.split_whitespace() {
            if let Some(v) = part.strip_prefix("versionCode=") {
                info.version_code = info.version_code.or_else(|| v.parse().ok());
            } else if let Some(v) = part.strip_prefix("minSdk=") {
                info.min_sdk = info.min_sdk.or_else(|| v.parse().ok());
            } else if let Some(v) = part.strip_prefix("targetSdk=") {
                info.target_sdk = info.target_sdk.or_else(|| v.parse().ok());
            }
        }
        if let Some(v) = t.strip_prefix("versionName=") {
            info.version_name.get_or_insert_with(|| v.to_string());
        } else if let Some(v) = t.strip_prefix("flags=[") {
            info.debuggable |= v.split_whitespace().any(|f| f == "DEBUGGABLE");
        } else if let Some(v) = t.strip_prefix("firstInstallTime=") {
            info.first_install.get_or_insert_with(|| v.to_string());
        } else if let Some(v) = t.strip_prefix("lastUpdateTime=") {
            info.last_update.get_or_insert_with(|| v.to_string());
        } else if let Some(v) = t.strip_prefix("installerPackageName=") {
            if v != "null" {
                info.installer.get_or_insert_with(|| v.to_string());
            }
        }
    }
    Some(info)
}

/// Whether the package is installed (`pm path`).
#[must_use]
pub fn is_installed(port: u16, serial: &str, package: &str) -> bool {
    valid_package(package)
        && adb::shell(port, serial, &format!("pm path {package}"))
            .is_ok_and(|o| o.starts_with("package:"))
}

pub fn uninstall(port: u16, serial: &str, package: &str) -> Result<(), String> {
    check_package(package)?;
    let out =
        adb::shell(port, serial, &format!("pm uninstall {package}")).map_err(|e| e.to_string())?;
    if out.contains("Success") {
        Ok(())
    } else {
        Err(format!("uninstall failed: {out}"))
    }
}

// ---- is this APK already installed? (moved from the Flutter adapter for AUD-P1-45) ----

/// SHA-256 of a file as lower-case hex.
#[must_use]
pub fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Some(
        h.finalize()
            .iter()
            .fold(String::with_capacity(64), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            }),
    )
}

/// The local APK's hash, cached next to it (keyed by size and modification time).
#[must_use]
pub fn apk_hash(apk: &Path) -> Option<String> {
    let m = std::fs::metadata(apk).ok()?;
    let mtime = m
        .modified()
        .ok()?
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_millis();
    let key = format!("{} {}", m.len(), mtime);
    let cache = apk.with_extension("apk.tumr-sha256");
    if let Ok(t) = std::fs::read_to_string(&cache) {
        if let Some((k, h)) = t.trim().rsplit_once(' ') {
            if k == key {
                return Some(h.to_string());
            }
        }
    }
    let h = sha256_file(apk)?;
    let _ = std::fs::write(&cache, format!("{key} {h}"));
    Some(h)
}

/// Whether the device has exactly this APK installed for `package`: one adb round trip instead
/// of three (pm path / stat / sha256sum), since each costs seconds under host load (PRV-012),
/// so the fast path stays fast only if it asks the device once.
#[must_use]
pub fn installed_same(port: u16, serial: &str, package: &str, apk: &Path) -> bool {
    let local = std::fs::metadata(apk).map_or(0, |m| m.len());
    let Some(hash) = apk_hash(apk) else {
        return false;
    };
    let cmd = format!(
        "p=$(pm path {package} 2>/dev/null | sed -n 's/^package://p' | grep base.apk | head -n1); \
         [ -n \"$p\" ] && stat -c %s \"$p\" && sha256sum \"$p\""
    );
    let Ok(out) = crate::adb::shell(port, serial, &cmd) else {
        return false;
    };
    let mut lines = out.lines();
    let Some(size) = lines.next().and_then(|v| v.trim().parse::<u64>().ok()) else {
        return false;
    };
    if size != local {
        return false;
    }
    let remote = lines
        .next()
        .and_then(|v| v.split_whitespace().next())
        .map(str::to_lowercase);
    remote.as_deref() == Some(hash.as_str())
}

#[cfg(test)]
mod tests {

    /// TB-12: the app's own processes count; other apps with a similar name do not.
    /// From a moto g86 power (Android 16), 2026-12-23: the owner changed a permission.
    /// TB-93: the names seen on phones, and windows that are no install question.
    #[test]
    fn an_install_that_waits_for_a_tap_is_named() {
        let w = |n: &str| format!("Window{{1a2b u0 {n}}}");
        for asks in [
            "com.oplus.stdsp/com.oplus.stdsp.install.InstallGuideActivity",
            "com.google.android.packageinstaller/com.android.packageinstaller.InstallStart",
        ] {
            assert!(
                waiting_text(Some(&w(asks))).contains("tap Install"),
                "{asks}"
            );
        }
        for other in [
            "com.example/com.example.MainActivity",
            "com.x/.UninstallConfirm",
        ] {
            assert!(!waiting_text(Some(&w(other))).contains("tap Install"));
        }
        assert!(!waiting_text(None).contains("tap Install"));
    }

    #[test]
    fn androids_own_record_of_an_end() {
        let live = "  package: com.x.app\n      ApplicationExitInfo #0:\n          timestamp=2026-12-23 15:41:33.016 pid=1234 realUid=10001\n          process=com.x.app reason=8 (PERMISSION CHANGE) subreason=0 (UNKNOWN) status=0\n          importance=400 pss=0.00 rss=267MB description=permissions revoked state=empty trace=null\n      ApplicationExitInfo #1:\n          process=com.x.app reason=10 (USER REQUESTED) subreason=21 (FORCE STOP) status=0\n          importance=100 description=stop com.x.app due to from pid 1 state=empty\n";
        assert_eq!(
            parse_exit_info(live).as_deref(),
            Some("Android ended it: permission change (permissions revoked)")
        );
        assert!(is_no_crash(&parse_exit_info(live).unwrap()));
        assert!(!is_no_crash("Android ended it: start timeout"));
        assert!(!is_no_crash("Android ended it: crash native"));
        assert!(!is_no_crash(
            "it crashed: java.lang.SecurityException: permission denied"
        ));
        let own = &live[live.find("ApplicationExitInfo #1").unwrap()..];
        assert_eq!(parse_exit_info(own), None);
        assert_eq!(parse_exit_info("no records"), None);
    }

    /// TB-50: the first two lines are from the emulator of 2026-12-23 whose saved state was sick.
    #[test]
    fn why_an_app_is_gone() {
        let p = "com.x.app";
        let timeout = "I/ActivityManager(  717): Start proc 5539:com.x.app/u0a223 for next-top-activity {com.x.app/com.x.app.MainActivity}\nI/ActivityManager(  717): Killing 5539:com.x.app/u0a223 (adj -10000): start timeout\n";
        assert_eq!(
            parse_why_gone(timeout, p).as_deref(),
            Some("Android ended it: start timeout")
        );
        let crash = "E/AndroidRuntime( 4321): FATAL EXCEPTION: main\nE/AndroidRuntime( 4321): Process: com.x.app, PID: 4321\nE/AndroidRuntime( 4321): java.lang.IllegalStateException: no key\nE/AndroidRuntime( 4321): \tat com.x.app.MainApplication.onCreate(MainApplication.kt:12)\n";
        assert_eq!(
            parse_why_gone(crash, p).as_deref(),
            Some("it crashed: java.lang.IllegalStateException: no key")
        );
        // TUMR's own stop before the start, and another app
        let own = "I/ActivityManager(  717): Killing 11:com.x.app/u0a223 (adj 0): stop com.x.app due to from pid 99\n";
        assert_eq!(parse_why_gone(own, p), None);
        assert_eq!(parse_why_gone(timeout, "com.x"), None);
    }

    #[test]
    fn every_process_of_the_app_counts() {
        assert!(is_app_process("com.x", "com.x"));
        assert!(is_app_process("com.x:rn1", "com.x"));
        assert!(!is_app_process("com.xy", "com.x"), "another app");
        assert!(!is_app_process("com.x.other", "com.x"));
        let ps = "  PID NAME\n 1835 com.x\n 1990 com.x:rn1\n 2001 com.xy\n 2100 com.x:apk\n";
        let v = parse_app_pids(ps, "com.x");
        assert_eq!(
            v,
            vec![
                (1835, "com.x".into()),
                (1990, "com.x:rn1".into()),
                (2100, "com.x:apk".into())
            ]
        );
    }

    #[test]
    fn package_info_from_dumpsys() {
        let text = "Packages:
  Package [com.x.calc] (8f2c1a):
    userId=10301
    codePath=/data/app/~~a==/com.x.calc-b==
    versionCode=7 minSdk=24 targetSdk=35
    minExtensionVersions=[]
    versionName=1.2.0
    flags=[ DEBUGGABLE HAS_CODE ALLOW_CLEAR_USER_DATA ]
    privateFlags=[ PRIVATE_FLAG_ACTIVITIES_RESIZE_MODE_RESIZEABLE ]
    firstInstallTime=2026-12-05 10:00:01
    lastUpdateTime=2026-12-05 10:05:09
    installerPackageName=com.android.shell
  Package [com.other] (1):
    versionCode=99 minSdk=21 targetSdk=30
";
        let i = super::parse_package_info(text, "com.x.calc").unwrap();
        assert_eq!(
            (i.version_code, i.min_sdk, i.target_sdk),
            (Some(7), Some(24), Some(35))
        );
        assert_eq!(i.version_name.as_deref(), Some("1.2.0"));
        assert!(i.debuggable);
        assert_eq!(i.installer.as_deref(), Some("com.android.shell"));
        assert_eq!(i.last_update.as_deref(), Some("2026-12-05 10:05:09"));
        assert_eq!(super::parse_package_info(text, "com.none"), None);
    }

    /// TB-67: seen when Android's services ended during the install (2026-12-23).
    #[test]
    fn an_android_without_the_compiling_option() {
        assert!(knows_no_option(
            "Error: java.lang.IllegalArgumentException: Unknown option --dexopt-compiler-filter"
        ));
        assert!(!knows_no_option("Performing Streamed Install\nSuccess"));
        assert!(!knows_no_option(
            "Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]"
        ));
    }

    #[test]
    fn an_install_that_ends_without_a_reason() {
        assert!(no_reason(
            "Performing Streamed Install\nadb.exe: failed to install D:/x/app-debug.apk:"
        ));
        assert!(!no_reason(
            "adb: failed to install a.apk: Failure [INSTALL_FAILED_INSUFFICIENT_STORAGE]"
        ));
    }

    #[test]
    fn install_failures_say_what_to_do() {
        let m = super::explain_install_failure("Failure [INSTALL_FAILED_UPDATE_INCOMPATIBLE: Package com.x signatures do not match previously installed version; ignoring!]");
        assert!(
            m.contains("signed with another key") && m.contains("tumr app uninstall"),
            "{m}"
        );
        assert!(
            m.contains("INSTALL_FAILED_UPDATE_INCOMPATIBLE"),
            "keeps adb's code: {m}"
        );
        assert!(super::explain_install_failure(
            "Failure [INSTALL_FAILED_USER_RESTRICTED: Install canceled by user]"
        )
        .contains("Install via USB"));
        let wifi = super::explain_install_failure("Failure [INSTALL_FAILED_USER_RESTRICTED: allow TUMR Mate to install apps on the phone, then try again]");
        assert!(wifi.contains("Install unknown apps") && !wifi.contains("USB"));
        assert!(
            super::explain_install_failure("Failure [INSTALL_FAILED_VERSION_DOWNGRADE]")
                .contains("versionCode")
        );
        assert_eq!(
            super::explain_install_failure("something new"),
            "something new"
        );
    }

    use super::*;
    use crate::adb::fake::FakeAdb;

    #[test]
    fn names_are_validated_before_any_shell() {
        assert!(valid_package("com.example.app_1"));
        for bad in [
            "",
            "noDot",
            "com..x",
            "com.x;reboot",
            "com.x y",
            "com.x&&rm",
        ] {
            assert!(!valid_package(bad), "{bad}");
        }
        assert!(valid_component("com.example/.MainActivity"));
        assert!(valid_component("com.example/com.example.Main$Inner"));
        assert!(!valid_component("com.example/.Main;reboot"));
        assert!(!valid_component("com.example"));
    }

    #[test]
    fn parses_tool_output() {
        assert_eq!(
            parse_badging_package(
                "package: name='com.tumr.probe' versionCode='1' versionName='1.0'\nsdkVersion:'24'"
            )
            .as_deref(),
            Some("com.tumr.probe")
        );
        let ok = "Starting: Intent { cmp=com.x/.A }\nStatus: ok\nLaunchState: COLD\nActivity: com.x/.A\nTotalTime: 412\nWaitTime: 415\nComplete\n";
        assert_eq!(parse_am_start(ok), (true, Some(412), None));
        let bad = "Starting: Intent { cmp=com.x/.B }\nError type 3\nError: Activity class {com.x/com.x.B} does not exist.\n";
        let (o, _, e) = parse_am_start(bad);
        assert!(!o && e.unwrap().starts_with("Error"));
    }

    #[test]
    fn lifecycle_against_fake_adb() {
        let f = FakeAdb::start(41, "");
        let s = "emulator-5554";
        f.set_shell(
            "cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.LAUNCHER com.x",
            b"priority=0 preferredOrder=0 match=0x108000\ncom.x/.MainActivity\n",
        );
        f.set_shell(
            "am start -W -n com.x/.MainActivity",
            b"Status: ok\nTotalTime: 300\n",
        );
        f.set_shell("pidof com.x", b"4242\n");
        f.set_shell("pm path com.x", b"package:/data/app/com.x/base.apk\n");
        f.set_shell("am force-stop com.x", b"");
        f.set_shell("pm uninstall com.x", b"Success\n");
        let l = launch(f.port, s, "com.x", None).unwrap();
        assert_eq!(
            l,
            Launched {
                component: "com.x/.MainActivity".into(),
                total_ms: Some(300),
                pid: Some(4242)
            }
        );
        assert!(is_installed(f.port, s, "com.x"));
        force_stop(f.port, s, "com.x").unwrap();
        uninstall(f.port, s, "com.x").unwrap();
        assert!(launch(f.port, s, "com.x;reboot", None).is_err());
    }

    /// USB-702: a phone that refuses `pm clear` is cleared through debug access only for the
    /// app TUMR built in this session; anything else gets the manual steps.
    #[test]
    fn clear_fallback_only_for_tumrs_own_build() {
        let f = FakeAdb::start(41, "");
        let s = "emulator-5554";
        f.set_shell(
            "pm clear com.x",
            b"Exception occurred while executing 'clear':
java.lang.SecurityException: does not have permission android.permission.CLEAR_APP_USER_DATA
",
        );
        f.set_shell("am force-stop com.x", b"");
        f.set_shell(
            "run-as com.x sh -c 'rm -rf files cache code_cache databases shared_prefs no_backup app_* && echo TUMR_CLEARED'",
            b"TUMR_CLEARED
",
        );
        let e = clear_data(f.port, s, "com.x", false).unwrap_err();
        assert!(
            e.contains("Settings") && e.contains("built and installed"),
            "{e}"
        );
        assert_eq!(
            clear_data(f.port, s, "com.x", true).unwrap(),
            "debug access (run-as); external storage not touched"
        );
    }
    #[test]
    fn launch_failures_from_a_busy_device_are_tried_again() {
        for t in [
            "adb connection: A connection attempt failed (os error 10060)",
            "cmd: Failure calling service activity: Broken pipe (32)",
            "Status: timeout\nLaunchState: UNKNOWN (-1)",
            "adb: device offline",
        ] {
            assert!(transient_launch_failure(t), "{t}");
        }
        for t in [
            "Error type 3\nError: Activity class {com.x/.Main} does not exist.",
            "java.lang.SecurityException: Permission Denial",
        ] {
            assert!(!transient_launch_failure(t), "{t}");
        }
    }
}
