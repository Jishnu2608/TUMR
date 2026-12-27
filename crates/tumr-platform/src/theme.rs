//! The dark and light theme of Windows (Settings, Personalisation, Colours). It has two switches:
//! one for the windows of apps, one for the taskbar and the Start menu.

use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegNotifyChangeKeyValue, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_NOTIFY,
    REG_NOTIFY_CHANGE_LAST_SET,
};

use crate::registry::{read_dword, Hive};
use crate::wide::to_wide;

const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// What is dark now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dark {
    /// The windows of apps, with their headings.
    pub apps: bool,
    /// The taskbar and the Start menu.
    pub taskbar: bool,
}

/// The theme now. Windows is light where a switch was never set.
#[must_use]
pub fn dark() -> Dark {
    dark_in(KEY)
}

fn dark_in(key: &str) -> Dark {
    let is = |value| matches!(read_dword(Hive::CurrentUser, key, value), Ok(Some(0)));
    Dark {
        apps: is("AppsUseLightTheme"),
        taskbar: is("SystemUsesLightTheme"),
    }
}

/// Waits for changes of the theme and calls `changed` after each one. Returns only when Windows
/// refuses to watch; run it on a thread of its own.
pub fn watch(changed: impl FnMut(Dark)) {
    watch_in(KEY, changed);
}

fn watch_in(name: &str, mut changed: impl FnMut(Dark)) {
    let key = to_wide(name);
    let mut h: HKEY = std::ptr::null_mut();
    // SAFETY: a NUL-terminated name and a valid out-pointer.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_NOTIFY, &raw mut h) };
    if rc != ERROR_SUCCESS {
        return;
    }
    let mut last = dark_in(name);
    // SAFETY: `h` is open; without an event the call returns at the next change of a value.
    while unsafe {
        RegNotifyChangeKeyValue(h, 0, REG_NOTIFY_CHANGE_LAST_SET, std::ptr::null_mut(), 0)
    } == ERROR_SUCCESS
    {
        // the key holds other colour settings too
        let now = dark_in(name);
        if now != last {
            last = now;
            changed(now);
        }
    }
    // SAFETY: closes the key opened above, once.
    unsafe { RegCloseKey(h) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::write_dword;
    use std::time::Duration;

    #[test]
    fn a_change_of_the_theme_is_seen() {
        // a key of the test's own, not the user's theme
        let key = format!(r"Software\TUMR-test-theme-{}", std::process::id());
        let set = |value: &str, v| write_dword(Hive::CurrentUser, &key, value, v).unwrap();
        set("AppsUseLightTheme", 1);
        let light = Dark {
            apps: false,
            taskbar: false,
        };
        assert_eq!(dark_in(&key), light, "a switch that was never set is light");
        let (tx, rx) = std::sync::mpsc::channel();
        let name = key.clone();
        std::thread::spawn(move || watch_in(&name, |d| tx.send(d).unwrap_or_default()));
        std::thread::sleep(Duration::from_millis(300));
        set("Another", 1);
        set("SystemUsesLightTheme", 0);
        let seen = rx.recv_timeout(Duration::from_secs(5));
        let name = to_wide(&key);
        // SAFETY: a NUL-terminated name; the key was made by this test.
        unsafe {
            windows_sys::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr())
        };
        assert_eq!(
            seen,
            Ok(Dark {
                apps: false,
                taskbar: true
            })
        );
    }
}
