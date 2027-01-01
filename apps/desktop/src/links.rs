//! Opening things from the wizard and the preview window (Phase 9.6, WEB-012).
//!
//! * docs pages, in the user's browser: a fixed list of pages and anchors, so the web view can
//!   never open an arbitrary address. Until the website has a domain (W2) the pages are the
//!   user guides in the public repository, which the website shows too.
//! * the user's own PowerShell in a project folder. The page names the folder only, never a
//!   command, and the folder never becomes part of a command line.
//! * the live preview window: this program again with `--preview`, as `tumr run` does.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where the user guides are read today (the public repository; the website needs W2).
const DOCS_BASE: &str = "https://github.com/Jishnu2608/TUMR/blob/main/docs/user/";

/// The pages the app may open.
const PAGES: &[&str] = &[
    "getting-started",
    "create-project",
    "agents",
    "troubleshooting",
    "uninstall-and-data",
    "privacy-and-security",
    "cli-reference",
    "tumr-mate",
    "phones",
    "web-apps",
    "vscode",
    "requirements",
    "versions",
    "README",
];

/// Where a problem of TUMR is reported.
const REPORT: &str = "https://github.com/Jishnu2608/TUMR/issues/new/choose";

/// The docs address for a page and an optional section, or why it is refused.
pub fn docs_url(page: &str, anchor: Option<&str>) -> Result<String, String> {
    if !PAGES.contains(&page) {
        return Err(format!("unknown docs page '{page}'"));
    }
    let mut url = format!("{DOCS_BASE}{page}.md");
    if let Some(a) = anchor.filter(|a| !a.is_empty()) {
        if a.len() > 80
            || !a
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            return Err(format!("invalid section '{a}'"));
        }
        url.push('#');
        url.push_str(a);
    }
    Ok(url)
}

/// Opens a docs page in the default browser.
pub fn open_docs(page: &str, anchor: Option<&str>) -> Result<(), String> {
    let url = if page == "report" {
        REPORT.to_string()
    } else {
        docs_url(page, anchor)?
    };
    // explorer.exe hands an https address to the default browser; no shell is involved
    Command::new("explorer.exe")
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open {url}: {e}"))
}

/// PowerShell 7 when it is on `path`, else the one that is part of Windows.
fn shell(path: &std::ffi::OsStr, system: &Path) -> PathBuf {
    std::env::split_paths(path)
        .filter(|d| d.is_absolute())
        .map(|d| d.join("pwsh.exe"))
        // an app from the Store is a link that `is_file` cannot follow
        .find(|p| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir()))
        .unwrap_or_else(|| system.join(r"WindowsPowerShell\v1.0\powershell.exe"))
}

/// The folder a terminal opens in: `asked`, or the user's own folder.
fn terminal_folder(asked: Option<&str>) -> Result<PathBuf, String> {
    let Some(asked) = asked.map(str::trim).filter(|a| !a.is_empty()) else {
        return std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .ok_or_else(|| "no user folder".to_string());
    };
    let folder = PathBuf::from(asked);
    if asked.starts_with(r"\\") {
        return Err(format!(
            "PowerShell cannot be opened in a network folder from here: {asked}"
        ));
    }
    if !folder.is_absolute() || !folder.is_dir() {
        return Err(format!("this folder is not there: {asked}"));
    }
    Ok(folder)
}

/// Opens the user's PowerShell in `folder`, with this TUMR's folder first on its PATH, so `tumr`
/// works there also when it is not on the user's PATH.
pub fn open_terminal(folder: Option<&str>) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let folder = terminal_folder(folder)?;
    let system =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into()))
            .join("System32");
    let old = std::env::var_os("PATH").unwrap_or_default();
    let shell = shell(&old, &system);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let path = std::env::join_paths(
        me.parent()
            .map(Path::to_path_buf)
            .into_iter()
            .chain(std::env::split_paths(&old)),
    )
    .unwrap_or(old);
    // `start` gives it a console of its own. The folder is handed over as the working folder and
    // the program by a variable's name: neither is read as part of the command.
    Command::new(system.join("cmd.exe"))
        .raw_arg(r#"/d /v:off /c start "TUMR" "%TUMR_SHELL%" -NoLogo -NoExit"#)
        .env("TUMR_SHELL", shell)
        .env("PATH", path)
        .current_dir(&folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open PowerShell: {e}"))
}

/// Shows a folder in Explorer. Only a folder that is there: a file would be opened, or run.
pub fn open_folder(folder: &str) -> Result<(), String> {
    if folder.trim().is_empty() {
        return Err("no folder was named".into());
    }
    let folder = terminal_folder(Some(folder))?;
    Command::new("explorer.exe")
        .arg(&folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open the folder: {e}"))
}

/// Starts the docked preview window (a second instance of this program with `--preview`).
pub fn open_preview() -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    Command::new(me)
        .args(["--preview", "--dock", "right"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("cannot open the preview window: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_pages_and_plain_anchors() {
        assert!(docs_url("getting-started", Some("3-your-first-app"))
            .unwrap()
            .ends_with("docs/user/getting-started.md#3-your-first-app"));
        assert!(docs_url("troubleshooting", None)
            .unwrap()
            .ends_with("troubleshooting.md"));
        assert!(docs_url("../secrets", None).is_err());
        assert!(docs_url("agents", Some("x\" & calc")).is_err());
        assert!(docs_url("agents", Some("Upper")).is_err());
        assert!(docs_url("README", None).unwrap().ends_with("README.md"));
    }

    #[test]
    fn a_terminal_opens_only_in_a_folder_that_is_there() {
        let here = std::env::temp_dir();
        assert_eq!(terminal_folder(here.to_str()).unwrap(), here);
        assert!(terminal_folder(None).unwrap().is_dir());
        assert!(terminal_folder(Some(r"C:\no such folder\x")).is_err());
        assert!(terminal_folder(Some("relative")).is_err());
        assert!(terminal_folder(Some(r"\\server\share")).is_err());
        // a file is not a folder
        assert!(terminal_folder(std::env::current_exe().unwrap().to_str()).is_err());
    }

    #[test]
    fn powershell_7_wins_when_it_is_there() {
        let dir = std::env::temp_dir().join(format!("tumr-shell-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let system = Path::new(r"C:\Windows\System32");
        assert!(shell(dir.as_os_str(), system).ends_with("powershell.exe"));
        std::fs::write(dir.join("pwsh.exe"), b"").unwrap();
        assert_eq!(shell(dir.as_os_str(), system), dir.join("pwsh.exe"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Opens a real window: run by hand, then close it.
    #[test]
    #[ignore = "opens a PowerShell window"]
    fn a_real_terminal_opens() {
        let folder = std::env::var("TUMR_TEST_FOLDER").unwrap();
        open_terminal(Some(&folder)).unwrap();
    }
}
