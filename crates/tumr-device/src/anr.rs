//! AUD-P1-9: Android's "System UI isn't responding" dialog. On a cold or freshly restored
//! emulator, System UI is often slow for a moment and Android shows this dialog over the app;
//! a new user sees a broken phone before their app had a chance. The runtime notices it, chooses
//! "Wait" (the same as a person would; nothing is closed) and records a device warning.
//! The app's own ANR is not touched: that one is a real problem for the developer to see.

use std::time::Duration;

use crate::{adb, ui};

/// The package whose "isn't responding" dialog has the focus, from `dumpsys window`
/// (`mCurrentFocus=Window{… u0 Application Not Responding: com.android.systemui}`).
#[must_use]
pub fn focused_anr(dumpsys_window: &str) -> Option<String> {
    let line = dumpsys_window
        .lines()
        .find(|l| l.trim_start().starts_with("mCurrentFocus="))?;
    let at = line.find("Application Not Responding: ")? + "Application Not Responding: ".len();
    let pkg: String = line[at..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '_')
        .collect();
    (!pkg.is_empty()).then_some(pkg)
}

const SYSTEM: [&str; 3] = [
    "com.android.systemui",
    "com.google.android.apps.nexuslauncher",
    "com.android.launcher3",
];

/// The packages whose ANR dialog the runtime dismisses: Android's own, never the app's.
#[must_use]
pub fn is_system(pkg: &str) -> bool {
    SYSTEM.contains(&pkg)
}

/// Whether a system ANR dialog shows now; returns its package.
#[must_use]
pub fn system_anr(port: u16, serial: &str) -> Option<String> {
    let out = adb::shell_bytes(
        port,
        serial,
        "dumpsys window | grep mCurrentFocus",
        Duration::from_secs(5),
    )
    .ok()?;
    focused_anr(&String::from_utf8_lossy(&out)).filter(|p| is_system(p))
}

/// `input …`, sent only while an "isn't responding" dialog of these packages (a pattern) still has
/// the focus. The check runs on the device,
/// right before the input: reading the screen takes seconds, and a dialog that has closed itself
/// meanwhile must not leave its tap or its Back to the app behind it (TB-85: Back closed the app).
fn while_shown(input: &str, packages: &str) -> String {
    format!(
        "dumpsys window | grep mCurrentFocus= | grep -qE 'Application Not Responding: ({packages})' && input {input}"
    )
}

/// Taps "Wait" at this point while the dialog still shows, whichever app it is about (TB-31).
/// Whether it was tapped.
#[must_use]
pub fn tap_wait(port: u16, serial: &str, [x, y]: [i32; 2]) -> bool {
    let c = while_shown(&format!("tap {x} {y}"), ".*") + " && echo tapped";
    adb::shell(port, serial, &c).is_ok_and(|o| o.contains("tapped"))
}

/// Chooses "Wait" in the dialog (found in the UI tree); Back closes it the same way when the
/// button cannot be found. Returns whether the dialog is gone afterwards.
#[must_use = "whether the dialog is gone"]
pub fn dismiss(port: u16, serial: &str) -> bool {
    let wait = ui::dump(port, serial).ok().and_then(|nodes| {
        nodes
            .iter()
            .find(|n| n.text.eq_ignore_ascii_case("Wait"))
            .map(|n| format!("tap {} {}", n.center[0], n.center[1]))
    });
    let input = wait.unwrap_or_else(|| "keyevent KEYCODE_BACK".into());
    let _ = adb::shell(port, serial, &while_shown(&input, &SYSTEM.join("|")));
    std::thread::sleep(Duration::from_millis(600));
    system_anr(port, serial).is_none()
}

/// The name in `Window{40d2a90 u0 com.x.app/com.x.app.MainActivity}`: always the third word.
/// TB-51: some makers write more behind it (vivo `… com.x.app.MainActivity type=1}`, AI+
/// `… com.x.app.MainActivity}, [type=1, …`).
#[must_use]
pub fn window_name(window: &str) -> Option<&str> {
    let name = window.split_whitespace().nth(2)?.split('}').next()?;
    (!name.is_empty()).then_some(name)
}

/// USB-601: the package of the focused window (the first non-null `mCurrentFocus`; Android 17
/// lists one per display), `None` when nothing app-like is focused.
#[must_use]
pub fn focused_package(dump: &str) -> Option<String> {
    dump.lines()
        .filter_map(|l| l.trim_start().strip_prefix("mCurrentFocus="))
        .filter(|v| !v.starts_with("null"))
        .find_map(|v| {
            let pkg = window_name(v)?.split('/').next()?;
            (pkg.contains('.') && !pkg.contains(':')).then(|| pkg.to_string())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_focused_anr_dialog_is_recognised() {
        // captured on the API 36 emulator (2026-11-17)
        let live = "  mCurrentFocus=Window{40d2a90 u0 Application Not Responding: com.android.systemui}\n  mFocusedApp=ActivityRecord{…}";
        assert_eq!(focused_anr(live).as_deref(), Some("com.android.systemui"));
        assert!(is_system("com.android.systemui"));
        let app =
            "  mCurrentFocus=Window{1 u0 Application Not Responding: com.tumr.samples.rncalc}";
        assert_eq!(focused_anr(app).as_deref(), Some("com.tumr.samples.rncalc"));
        assert!(
            !is_system("com.tumr.samples.rncalc"),
            "the app's own ANR stays for the developer"
        );
        let normal = "  mCurrentFocus=Window{2 u0 com.tumr.samples.rncalc/com.tumr.samples.rncalc.MainActivity}";
        assert_eq!(focused_anr(normal), None);
        assert_eq!(focused_anr(""), None);
    }

    #[test]
    fn a_dialog_that_closed_itself_leaves_nothing_to_the_app() {
        let c = while_shown("keyevent KEYCODE_BACK", &SYSTEM.join("|"));
        assert!(c.ends_with("' && input keyevent KEYCODE_BACK"), "{c}");
        assert!(
            c.contains("grep -qE 'Application Not Responding: (com.android.systemui|"),
            "{c}"
        );
    }

    #[test]
    fn focused_package_of_the_front_app() {
        let d = "  mCurrentFocus=null\n  mCurrentFocus=Window{40d2a90 u0 com.x.app/com.x.app.MainActivity}\n";
        assert_eq!(focused_package(d).as_deref(), Some("com.x.app"));
        assert_eq!(
            focused_package("  mCurrentFocus=Window{1 u0 NotificationShade}"),
            None
        );
        assert_eq!(focused_package("  mCurrentFocus=null"), None);
        // vivo V2561, Android 17 (TB-51)
        let vivo = "  mCurrentFocus=Window{1 u0 com.x.app/com.x.app.MainActivity type=1}";
        assert_eq!(focused_package(vivo).as_deref(), Some("com.x.app"));
        // AI+ Pulse 2, Android 16
        let plus = "Window{1 u0 com.x.app/.Main}, [type=1, isChildWindow=false]-[Surface(name=*T)]";
        assert_eq!(window_name(plus), Some("com.x.app/.Main"));
        // a word behind the name is never taken for the app
        let other = "  mCurrentFocus=Window{1 u0 com.bank/.Main title=com.x.app/x}";
        assert_eq!(focused_package(other).as_deref(), Some("com.bank"));
        let shade = "  mCurrentFocus=Window{1 u0 NotificationShade type=2040}";
        assert_eq!(focused_package(shade), None);
    }
}
