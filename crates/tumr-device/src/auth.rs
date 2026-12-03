//! USB-103: what TUMR tells the user while a phone waits for "Allow USB debugging?".
//!
//! TUMR never changes phone settings and never creates, changes or deletes the adb key
//! (USB-D11: adb on Windows always uses the user's key in `%USERPROFILE%\.android`). It only
//! reads `adbkey.pub` to show the fingerprint the phone displays, so the user can check it.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

use crate::device_model::DeviceStatus;

/// The user's adb key as the phone will see it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case")]
pub enum KeyState {
    /// `adbkey.pub` is there; `fingerprint` is what the phone shows (`AA:BB:…`).
    Present { fingerprint: String },
    /// No `adbkey.pub` in the folder.
    Missing,
    /// The file is there but cannot be read or parsed.
    Unreadable,
}

/// The folder adb takes its key from: `%USERPROFILE%\.android` on Windows, `$HOME/.android`
/// elsewhere.
#[must_use]
pub fn user_key_dir() -> Option<PathBuf> {
    let home = if cfg!(windows) {
        std::env::var_os("USERPROFILE")
    } else {
        std::env::var_os("HOME")
    }?;
    Some(PathBuf::from(home).join(".android"))
}

/// Reads `adbkey.pub` in `dir` (read-only).
#[must_use]
pub fn key_state(dir: &Path) -> KeyState {
    match std::fs::read_to_string(dir.join("adbkey.pub")) {
        Ok(text) => fingerprint(&text).map_or(KeyState::Unreadable, |fingerprint| {
            KeyState::Present { fingerprint }
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => KeyState::Missing,
        Err(_) => KeyState::Unreadable,
    }
}

/// The fingerprint Android shows in "Allow USB debugging?": MD5 of the decoded public key, as
/// upper-case hex pairs joined by `:`.
#[must_use]
pub fn fingerprint(pub_text: &str) -> Option<String> {
    let b64 = pub_text.split_whitespace().next()?;
    let key = base64::engine::general_purpose::STANDARD.decode(b64).ok()?;
    let digest = Md5::digest(&key);
    Some(
        digest
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":"),
    )
}

/// What the user should do for a device in `status`; empty when nothing is needed.
#[must_use]
pub fn steps(status: &DeviceStatus, key: &KeyState) -> Vec<String> {
    match status {
        DeviceStatus::Unauthorized => {
            let mut v = vec![
                "Unlock the phone.".to_string(),
                "Tap Allow on \"Allow USB debugging?\" and tick \"Always allow from this computer\"."
                    .to_string(),
            ];
            match key {
                KeyState::Present { fingerprint } => v.push(format!(
                    "The phone shows a key fingerprint starting {}…: that is your own adb key, the one Android Studio and adb on this PC use; TUMR uses it too.",
                    // owner 2026-12-03: show at most ~10 % (2 of 16 bytes)
                    fingerprint.get(..5).unwrap_or(fingerprint)
                )),
                KeyState::Missing => v.push(
                    "Your adb key (.android\\adbkey.pub in your user folder) is missing. Start Android Studio or run `adb devices` once so adb creates it; TUMR does not create keys."
                        .to_string(),
                ),
                KeyState::Unreadable => v.push(
                    "Your adb key (.android\\adbkey.pub in your user folder) cannot be read; the fingerprint cannot be shown."
                        .to_string(),
                ),
            }
            v.push(
                "No prompt? Set the phone's USB mode to File transfer, or unplug and replug it. If it still does not appear, turn USB debugging off and on in Developer options (TUMR never changes phone settings)."
                    .to_string(),
            );
            v
        }
        DeviceStatus::Authorizing => vec!["The phone is checking the key; wait a moment.".into()],
        DeviceStatus::Offline => {
            vec!["The phone is connected but not answering: unplug and replug it.".into()]
        }
        DeviceStatus::Disconnected => {
            vec![
                "The phone is not connected (unplugged, rebooting, or held by another adb server)."
                    .into(),
            ]
        }
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // a throwaway public key (not anyone's real key)
    const PUB: &str =
        "QAAAAEF6bGx0aGlzaXNub3RhcmVhbGtleWJ1dGl0aXNiYXNlNjRkZWNvZGFibGU= test@host\n";

    #[test]
    fn fingerprint_is_md5_of_the_decoded_key() {
        let f = fingerprint(PUB).unwrap();
        assert_eq!(f.len(), 47, "16 pairs and 15 colons: {f}");
        assert!(f
            .chars()
            .all(|c| c == ':' || c.is_ascii_hexdigit() && !c.is_ascii_lowercase()));
        // same bytes → same fingerprint, whatever follows the key
        assert_eq!(fingerprint(&PUB.replace("test@host", "x")), Some(f));
        assert_eq!(fingerprint("not base64 !!"), None);
        assert_eq!(fingerprint(""), None);
    }

    #[test]
    fn key_state_reads_only() {
        let dir = std::env::temp_dir().join(format!("tumr-auth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(key_state(&dir), KeyState::Missing);
        assert!(!dir.join("adbkey.pub").exists(), "never creates a key");
        std::fs::write(dir.join("adbkey.pub"), PUB).unwrap();
        assert!(matches!(key_state(&dir), KeyState::Present { .. }));
        std::fs::write(dir.join("adbkey.pub"), "%%%").unwrap();
        assert_eq!(key_state(&dir), KeyState::Unreadable);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn steps_per_status() {
        let key = KeyState::Present {
            fingerprint: "AA:BB:CC:DD:00:00:00:00:00:00:00:00:00:00:00:00".into(),
        };
        let s = steps(&DeviceStatus::Unauthorized, &key);
        assert!(s.iter().any(|l| l.contains("Allow USB debugging?")));
        assert!(s.iter().any(|l| l.contains("AA:BB…")), "{s:?}");
        assert!(s.iter().any(|l| l.contains("never changes phone settings")));
        assert!(steps(&DeviceStatus::Unauthorized, &KeyState::Missing)
            .iter()
            .any(|l| l.contains("does not create keys")));
        assert_eq!(steps(&DeviceStatus::Authorised, &key).len(), 0);
        assert_eq!(steps(&DeviceStatus::Offline, &key).len(), 1);
    }
}
