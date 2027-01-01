//! TB-46: an emulator whose screen froze: Android runs, but no window has the focus and nothing
//! is drawn any more; `am start -W` then never returns. Seen after cold and warm starts, with the
//! graphics card and with software graphics. Turning the screen off and on wakes it up; the app
//! in front stays there. Only for TUMR's own emulators, never for a phone.

use std::time::Duration;

use crate::adb;

/// What `dumpsys window` and `dumpsys power` say about the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    /// A window has the focus, or the screen is off (nothing to repair).
    Fine,
    /// The screen is on, but no window has the focus. Normal for a moment while an app opens.
    Lost,
    /// TB-138: Android says that its own user interface does not answer. That is a question for
    /// [`crate::anr::Dialogs`]; turning the screen off and on only gives it more work, and with
    /// that the next dialog.
    Dialog,
    /// The device did not say.
    Unknown,
}

fn parse(out: &str) -> Focus {
    let focus: Vec<&str> = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("mCurrentFocus="))
        .collect();
    if focus.is_empty() || !out.contains("mWakefulness=") {
        return Focus::Unknown;
    }
    if !out.contains("mWakefulness=Awake") {
        return Focus::Fine;
    }
    if crate::anr::focused_anr(out).is_some_and(|p| crate::anr::is_system(&p)) {
        return Focus::Dialog;
    }
    // one line per display
    if focus.iter().all(|f| f.starts_with("null")) {
        Focus::Lost
    } else {
        Focus::Fine
    }
}

/// The name of the window in front, never what it shows.
#[must_use]
pub fn window(port: u16, serial: &str) -> Option<String> {
    let out = adb::shell(port, serial, "dumpsys window | grep mCurrentFocus").ok()?;
    out.lines()
        .filter_map(|l| l.trim().strip_prefix("mCurrentFocus="))
        .find(|w| *w != "null")
        .map(str::to_string)
}

const ASK: &str = "dumpsys window | grep mCurrentFocus; dumpsys power | grep mWakefulness=";

#[must_use]
pub fn state(port: u16, serial: &str) -> Focus {
    adb::shell_bytes(port, serial, ASK, Duration::from_secs(8))
        .map_or(Focus::Unknown, |o| parse(&String::from_utf8_lossy(&o)))
}

/// What one look at the emulator's screen tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Look {
    pub focus: Focus,
    /// The Bluetooth service's process ID.
    pub bluetooth: Option<u32>,
    /// The window in front (a new one each time an app opens) and its package; `None` for Android's
    /// own parts without an activity.
    pub app: Option<(String, String)>,
}

/// OPT-113: [`state`], the Bluetooth service and the app in front with one command.
#[must_use]
pub fn look(port: u16, serial: &str) -> Look {
    let cmd = format!("{ASK}; echo bluetooth=$({})", crate::bluetooth::PID);
    adb::shell_bytes(port, serial, &cmd, Duration::from_secs(8)).map_or(
        Look {
            focus: Focus::Unknown,
            bluetooth: None,
            app: None,
        },
        |o| {
            let out = String::from_utf8_lossy(&o);
            Look {
                focus: parse(&out),
                bluetooth: bluetooth_pid(&out),
                app: app(&out),
            }
        },
    )
}

/// `1` and `com.x` of `mCurrentFocus=Window{1 u0 com.x/com.x.Main}`.
fn app(out: &str) -> Option<(String, String)> {
    let windows = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("mCurrentFocus=Window{"));
    windows
        .filter_map(|w| {
            let (package, _) = w.split_whitespace().last()?.split_once('/')?;
            Some((w.split_whitespace().next()?, package))
        })
        .find(|(_, package)| package.contains('.'))
        .map(|(window, package)| (window.to_string(), package.to_string()))
}

fn bluetooth_pid(out: &str) -> Option<u32> {
    let line = out
        .lines()
        .find_map(|l| l.trim().strip_prefix("bluetooth="))?;
    line.split_whitespace().next()?.parse().ok()
}

/// Turns the emulator's screen off and on; whether a window has the focus afterwards.
#[must_use = "whether it helped"]
pub fn revive(port: u16, serial: &str) -> bool {
    if !serial.starts_with("emulator-") {
        return false;
    }
    let cmd = "input keyevent KEYCODE_SLEEP; sleep 2; input keyevent KEYCODE_WAKEUP; sleep 1; wm dismiss-keyguard";
    let _ = adb::shell_bytes(port, serial, cmd, Duration::from_secs(20));
    for _ in 0..10 {
        std::thread::sleep(Duration::from_millis(500));
        if state(port, serial) == Focus::Fine {
            return true;
        }
    }
    false
}

/// Whether the screen works, after a repair if it needs one: focus that stays away for some
/// seconds counts as frozen, a moment without it does not.
#[must_use]
pub fn ensure(port: u16, serial: &str) -> bool {
    for _ in 0..5 {
        match state(port, serial) {
            Focus::Fine => return true,
            Focus::Dialog => return crate::anr::settle(port, serial),
            Focus::Lost | Focus::Unknown => std::thread::sleep(Duration::from_secs(1)),
        }
    }
    revive(port, serial)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frozen_screen_is_told_from_a_dark_or_working_one() {
        // the frozen emulator of 2026-12-23
        let on = "  mWakefulness=Awake\n";
        assert_eq!(parse(&format!("  mCurrentFocus=null\n{on}")), Focus::Lost);
        let anr =
            "  mCurrentFocus=Window{3536f9d u0 Application Not Responding: com.android.systemui}\n";
        assert_eq!(parse(&format!("{anr}{on}")), Focus::Dialog, "TB-138");
        // the developer's own app does not answer: theirs to see
        let own = anr.replace("com.android.systemui", "com.x.app");
        assert_eq!(parse(&format!("{own}{on}")), Focus::Fine);
        // Android 17 lists one line per display
        let two = "  mCurrentFocus=null\n  mCurrentFocus=Window{1 u0 com.x/com.x.Main}\n";
        assert_eq!(parse(&format!("{two}{on}")), Focus::Fine);
        assert_eq!(
            parse("  mCurrentFocus=null\n  mWakefulness=Asleep\n"),
            Focus::Fine,
            "screen off"
        );
        assert_eq!(parse(""), Focus::Unknown);
    }

    #[test]
    fn one_answer_for_both_questions() {
        let out = "  mCurrentFocus=Window{1 u0 x}\n  mWakefulness=Awake\nbluetooth=812 90\n";
        assert_eq!((parse(out), bluetooth_pid(out)), (Focus::Fine, Some(812)));
        assert_eq!(bluetooth_pid("bluetooth=\n"), None, "switched off");
    }

    #[test]
    fn the_app_in_front_is_named() {
        let of = |w: &str| app(&format!("  mCurrentFocus={w}\n  mWakefulness=Awake\n"));
        assert_eq!(
            of("Window{1a u0 com.x.app/com.x.app.Main}"),
            Some(("1a".into(), "com.x.app".into()))
        );
        for none in [
            "null",
            "Window{2b u0 NotificationShade}",
            "Window{3c u0 Application Not Responding: com.x.app}",
        ] {
            assert_eq!(of(none), None, "{none}");
        }
    }

    #[test]
    fn a_phone_is_never_touched() {
        assert!(!revive(1, "PHONE123"));
    }
}
