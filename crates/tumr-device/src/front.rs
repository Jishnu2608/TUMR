//! What the person at the device sees: whether something lies over the app (TB-117), and whether the
//! app has drawn itself (MATE-148).

use crate::adb;

/// The lines of `dumpsys window windows` that [`cover`] reads, sorted out on the device: the whole
/// text is some hundred kilobytes.
const WINDOWS: &str =
    "dumpsys window windows | grep -E '^ *Window #|mOwnerUid=|mAttrs=|^ *isVisible='";

/// What lies over `app` and is not part of it: a notification that pops up, a call, the open
/// notification panel, or a floating window of another app. A pop-up does not take the focus, so
/// `mCurrentFocus` says nothing about it. While the person leaves the app, it keeps the focus for a
/// moment longer, but the home screen or the next app is already visible beside it.
#[must_use]
pub fn cover(windows: &str, app: &str) -> Option<&'static str> {
    let (mut name, mut package, mut kind) = ("", "", "");
    for line in windows.lines().map(str::trim) {
        if line.starts_with("Window #") {
            (name, package, kind) = (line, "", "");
        } else if let Some(p) = after(line, " package=") {
            package = p;
        } else if line.starts_with("mAttrs=") {
            kind = after(line, " ty=").unwrap_or("");
        } else if line == "isVisible=true" {
            if kind == "NOTIFICATION_SHADE" || name.contains(" NotificationShade") {
                return Some("a notification or a call");
            }
            if kind == "APPLICATION_OVERLAY" && package != app && !of_the_phone(package) {
                return Some("a floating window of another app");
            }
            // a screen of an app, or the picture Android shows while it starts
            let screen = matches!(
                kind,
                "BASE_APPLICATION" | "APPLICATION" | "APPLICATION_STARTING"
            );
            if screen && !package.is_empty() && package != app {
                return Some("another app or the home screen");
            }
        }
    }
    None
}

fn after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let rest = &line[line.find(key)? + key.len()..];
    rest.split([' ', '}', ')']).next()
}

/// Makers keep handles and side bars of their own over every app; they show nothing private.
fn of_the_phone(package: &str) -> bool {
    [
        "android",
        "com.android.",
        "com.oplus.",
        "com.coloros.",
        "com.oneplus.",
        "com.samsung.android.",
        "com.miui.",
        "com.google.android.apps.nexuslauncher",
    ]
    .iter()
    .any(|p| package == p.trim_end_matches('.') || (p.ends_with('.') && package.starts_with(p)))
}

/// [`cover`] now; an error when the device does not say, which counts as "not known to be free".
pub fn covered(port: u16, serial: &str, app: &str) -> Result<Option<&'static str>, String> {
    let windows = adb::shell(port, serial, WINDOWS).map_err(|e| e.to_string())?;
    if !windows.contains("Window #") {
        return Err("the device did not list its windows".into());
    }
    Ok(cover(&windows, app))
}

/// How to see that an app has drawn itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drawn {
    /// Android writes "Displayed" when a new screen has its first picture.
    Displayed,
    /// React Native shows an empty screen first; its own views come with the code.
    ReactViews,
}

/// The device's own time, as `logcat -T` takes it.
#[must_use]
pub fn now(port: u16, serial: &str) -> Option<String> {
    adb::shell(port, serial, "date '+%m-%d %H:%M:%S.000'")
        .ok()
        .map(|t| t.trim().to_string())
        .filter(|t| {
            t.len() == 18
                && t.bytes()
                    .all(|b| b.is_ascii_digit() || b" -:.".contains(&b))
        })
}

/// Whether `package` has drawn itself since `from` ([`now`]).
#[must_use]
pub fn drawn(port: u16, serial: &str, package: &str, how: Drawn, from: &str) -> bool {
    if !crate::app::valid_package(package) {
        return true;
    }
    let cmd = match how {
        Drawn::Displayed => format!("logcat -d -T '{from}' -s ActivityTaskManager:I"),
        Drawn::ReactViews => {
            format!("dumpsys activity {package} | grep -E 'react.views.(view|text|scroll)'")
        }
    };
    adb::shell(port, serial, &cmd).is_ok_and(|out| match how {
        Drawn::Displayed => displayed(&out, package),
        Drawn::ReactViews => !out.trim().is_empty(),
    })
}

fn displayed(log: &str, package: &str) -> bool {
    log.lines()
        .any(|l| l.contains(&format!(" Displayed {package}/")))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// From the API 36 emulator during a simulated call (2026-12-28), shortened.
    const CALL: &str = "  Window #4 Window{6acaf39 u0 NotificationShade}:
    mOwnerUid=10186 showForAllUsers=true package=com.android.systemui appop=NONE
    mAttrs={(0,0)(fillxfill) gr=TOP CENTER_VERTICAL sim={adjust=pan} layoutInDisplayCutoutMode=always ty=NOTIFICATION_SHADE fmt=TRANSLUCENT
    isVisible=true
  Window #5 Window{bf15f8a u0 StatusBar}:
    mOwnerUid=10186 showForAllUsers=true package=com.android.systemui appop=NONE
    mAttrs={(0,0)(fillx63) gr=TOP CENTER_VERTICAL sim={adjust=pan} ty=STATUS_BAR fmt=TRANSLUCENT
    isVisible=true
  Window #7 Window{40fd55e u0 com.x/com.x.MainActivity}:
    mOwnerUid=10250 showForAllUsers=false package=com.x appop=NONE
    mAttrs={(0,0)(fillxfill) sim={adjust=pan} ty=BASE_APPLICATION wanim=0x10302f8}
    isVisible=true
";

    #[test]
    fn a_pop_up_is_seen_and_a_quiet_screen_is_free() {
        assert_eq!(cover(CALL, "com.x"), Some("a notification or a call"));
        // the window is always there; only its visibility changes
        let quiet = CALL.replacen("isVisible=true", "isVisible=false", 1);
        assert_eq!(cover(&quiet, "com.x"), None);
    }

    #[test]
    fn a_screen_beside_the_app_is_seen_while_the_person_leaves_it() {
        let quiet = CALL.replacen("isVisible=true", "isVisible=false", 1);
        let home = |visible: bool| {
            format!(
                "{quiet}  Window #8 Window{{5 u0 com.launcher/com.launcher.Home}}:
    mOwnerUid=10186 showForAllUsers=false package=com.launcher appop=NONE
    mAttrs={{(0,0)(fillxfill) ty=BASE_APPLICATION fmt=TRANSPARENT}}
    isVisible={visible}\n"
            )
        };
        assert_eq!(cover(&home(false), "com.x"), None);
        assert_eq!(
            cover(&home(true), "com.x"),
            Some("another app or the home screen")
        );
    }

    #[test]
    fn floating_windows_of_others_are_seen() {
        let with = |package: &str| {
            format!(
                "{}  Window #8 Window{{1 u0 bubble}}:\n    mOwnerUid=1 showForAllUsers=false package={package} appop=SYSTEM_ALERT_WINDOW\n    mAttrs={{(0,0)(wrapxwrap) ty=APPLICATION_OVERLAY fmt=TRANSLUCENT}}\n    isVisible=true\n",
                CALL.replacen("isVisible=true", "isVisible=false", 1)
            )
        };
        assert_eq!(
            cover(&with("com.chat"), "com.x"),
            Some("a floating window of another app")
        );
        assert_eq!(cover(&with("com.x"), "com.x"), None, "the app's own");
        assert_eq!(cover(&with("com.oplus.sidebar"), "com.x"), None);
        assert_eq!(cover(&with("android"), "com.x"), None);
        assert!(cover(&with("androidx.other"), "com.x").is_some());
    }

    #[test]
    fn displayed_belongs_to_the_package() {
        let log = "12-28 23:52:28.052 I/ActivityTaskManager(  718): Displayed com.tumr.mate/.engine.ApkActivity for user 0: +1s602ms";
        assert!(displayed(log, "com.tumr.mate"));
        assert!(!displayed(log, "com.tumr.mat"));
        assert!(!displayed("--------- beginning of system", "com.tumr.mate"));
    }
}
