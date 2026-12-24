//! TB-72: Claude Desktop needs a restart after TUMR was installed or updated under it.
//!
//! To replace `tumr.exe` the installer ends every `tumr mcp` server. Claude Desktop does not start
//! the one behind its chats again until it is started again itself (its log says "Server transport
//! closed unexpectedly", seen 2026-12-23 and 2026-12-24). A running `tumr mcp` proves nothing: the
//! app opens a second one for its code sessions. So the times decide: a Claude Desktop that
//! started before this TUMR was installed has lost its connection. Nothing is stored, and the
//! answer changes by itself when Claude Desktop starts again.

use std::path::Path;
use std::time::SystemTime;

use tumr_platform::process;

use crate::agent_clients::Client;

/// What to do about it, for the desktop app and `tumr agent doctor`.
pub const FIX: &str =
    "quit Claude Desktop completely (also from the tray: right-click its icon, Quit) and open it again";

/// Claude Desktop's own program: the packaged app or the older per-user install. Claude Code's
/// program is also called `claude.exe` and lives elsewhere.
fn is_claude_desktop(exe: &Path) -> bool {
    let p = exe.to_string_lossy().to_lowercase().replace('/', "\\");
    p.ends_with("\\claude.exe")
        && (p.contains("\\windowsapps\\claude_")
            || p.contains("\\appdata\\local\\anthropicclaude\\"))
}

/// Whether the app has been running since before the install. Its helper processes start later, so
/// the oldest process is the app itself.
fn older_than(started: &[SystemTime], installed: SystemTime) -> bool {
    started.iter().min().is_some_and(|s| *s < installed)
}

/// When this copy of TUMR was installed: the installer writes `uninstall.exe` anew each time,
/// while the programs keep the time they were built. `None` for a copy without an installer.
fn installed_at(exe: &Path) -> Option<SystemTime> {
    std::fs::metadata(exe.with_file_name("uninstall.exe"))
        .and_then(|m| m.modified())
        .ok()
}

/// Whether this client must be started again before it can reach TUMR. The caller knows that it
/// is connected.
#[must_use]
pub fn needed(c: &Client) -> bool {
    if c.id != "claude-desktop" {
        return false;
    }
    let Some(installed) = std::env::current_exe().ok().and_then(|e| installed_at(&e)) else {
        return false;
    };
    let started: Vec<SystemTime> = process::list_processes()
        .unwrap_or_default()
        .iter()
        .filter(|p| p.exe_name.eq_ignore_ascii_case("claude.exe"))
        .filter(|p| process::image_path(p.pid).is_ok_and(|e| is_claude_desktop(&e)))
        .filter_map(|p| process::started_at(p.pid).ok())
        .collect();
    older_than(&started, installed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn claude_code_is_not_claude_desktop() {
        for (path, desktop) in [
            (
                r"C:\Program Files\WindowsApps\Claude_19.1.0.0_x64__abc\app\claude.exe",
                true,
            ),
            (
                r"C:\Users\you\AppData\Local\AnthropicClaude\app-1.2.3\claude.exe",
                true,
            ),
            (
                r"C:\Users\you\AppData\Local\Claude-Data\claude_abc\claude-code\2.1.0\x\claude.exe",
                false,
            ),
            (r"C:\Users\you\.local\bin\claude.exe", false),
        ] {
            assert_eq!(is_claude_desktop(Path::new(path)), desktop, "{path}");
        }
    }

    #[test]
    fn only_an_app_older_than_the_install_needs_a_restart() {
        let installed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let before = installed - Duration::from_secs(60);
        let after = installed + Duration::from_secs(60);
        assert!(!older_than(&[], installed), "not running");
        assert!(!older_than(&[after], installed));
        // helper processes that started later do not hide the old app
        assert!(older_than(&[after, before], installed));
    }

    #[test]
    fn a_copy_without_an_installer_has_no_install_time() {
        let dir = std::env::temp_dir().join(format!("tumr-restart-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(installed_at(&dir.join("tumr.exe")), None);
        std::fs::write(dir.join("uninstall.exe"), "x").unwrap();
        assert!(installed_at(&dir.join("tumr.exe")).is_some());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
