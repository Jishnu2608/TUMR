//! `tumr path [status|add|remove|restore]` — W9 / DEC-042 (owner, 2026-11-19): the install
//! folder on the user's own PATH, **off by default**. Only the user turns it on (this command or
//! the desktop app's checkbox). The choice is remembered in the data folder (`path-on`), so the
//! uninstaller can take the folder out (`remove --keep-choice`) and the next install puts it back
//! (`restore`) without the user asking again.

use std::path::PathBuf;
use std::process::ExitCode;

use serde_json::json;

use crate::core_process::CoreTarget;

fn marker(target: &CoreTarget) -> PathBuf {
    target.paths.root().join("path-on")
}

fn install_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot locate tumr.exe: {e}"))?;
    exe.parent()
        .map(PathBuf::from)
        .ok_or_else(|| "tumr.exe has no folder".into())
}

pub fn run(target: &CoreTarget, action: &str, keep_choice: bool, json_out: bool) -> ExitCode {
    // STORE-004: the Store's alias is on PATH already; the versioned package folder must never be
    if tumr_platform::package::store_install() {
        if json_out {
            println!("{}", json!({ "on": true, "changed": false, "store": true }));
        } else {
            println!("{}", tumr_platform::package::STORE_NOTE);
        }
        return ExitCode::SUCCESS;
    }
    match act(target, action, keep_choice) {
        Ok((on, changed, dir)) => {
            if json_out {
                println!(
                    "{}",
                    json!({ "on": on, "changed": changed, "dir": dir.display().to_string(),
                            "chosen": marker(target).is_file() })
                );
            } else if on {
                println!(
                    "{} is on your PATH{}. New terminals can run `tumr`; open ones need a restart.",
                    dir.display(),
                    if changed { " now" } else { "" }
                );
            } else {
                // UX-AUDIT-01 C-02: `tumr` cannot be typed while it is off PATH, so show the
                // command with this exe's own full path (PowerShell form)
                let exe = std::env::current_exe().unwrap_or_else(|_| dir.join("tumr.exe"));
                println!(
                    "{} is not on your PATH{}. Turn it on with:
  & \"{}\" path add",
                    dir.display(),
                    if changed { " any more" } else { "" },
                    exe.display()
                );
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if json_out {
                println!("{}", json!({ "error": e }));
            } else {
                eprintln!("tumr path: {e}");
            }
            ExitCode::FAILURE
        }
    }
}

/// Returns (on the PATH now, changed, folder).
fn act(
    target: &CoreTarget,
    action: &str,
    keep_choice: bool,
) -> Result<(bool, bool, PathBuf), String> {
    let dir = install_dir()?;
    let e = |e: std::io::Error| format!("cannot change your PATH: {e}");
    match action {
        "status" => Ok((
            tumr_platform::user_path::contains(&dir).map_err(e)?,
            false,
            dir,
        )),
        "add" => {
            let changed = tumr_platform::user_path::add(&dir).map_err(e)?;
            if let Some(d) = marker(target).parent() {
                let _ = std::fs::create_dir_all(d);
            }
            let _ = std::fs::write(marker(target), dir.display().to_string());
            Ok((true, changed, dir))
        }
        "remove" => {
            let changed = tumr_platform::user_path::remove(&dir).map_err(e)?;
            if !keep_choice {
                let _ = std::fs::remove_file(marker(target));
            }
            Ok((false, changed, dir))
        }
        "restore" => {
            if marker(target).is_file() {
                let changed = tumr_platform::user_path::add(&dir).map_err(e)?;
                Ok((true, changed, dir))
            } else {
                Ok((
                    tumr_platform::user_path::contains(&dir).map_err(e)?,
                    false,
                    dir,
                ))
            }
        }
        other => Err(format!(
            "unknown action '{other}': status, add, remove or restore"
        )),
    }
}

/// UX-AUDIT-01 C-04: how the user can start this `tumr` from their own terminal: `tumr` when its
/// folder is on PATH, else this exe's full path in PowerShell form (`& "C:\…\tumr.exe"`).
pub fn runnable_tumr() -> String {
    // STORE-004: the Store copy is reached through its alias, on PATH in every terminal
    if tumr_platform::package::store_install() {
        return "tumr".into();
    }
    let Ok(exe) = std::env::current_exe() else {
        return "tumr".into();
    };
    let Some(dir) = exe.parent() else {
        return "tumr".into();
    };
    let norm = |p: &std::path::Path| {
        p.to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    let on_path = std::env::var_os("PATH")
        .is_some_and(|v| std::env::split_paths(&v).any(|p| norm(&p) == norm(dir)));
    if on_path {
        "tumr".into()
    } else {
        format!("& \"{}\"", exe.display())
    }
}

/// Rewrites every "`tumr …`" hint in a message to the command the user can run (see
/// [`runnable_tumr`]); unchanged when `tumr` is on PATH.
pub fn runnable_hints(msg: &str) -> String {
    let t = runnable_tumr();
    if t == "tumr" {
        msg.to_string()
    } else {
        msg.replace("`tumr ", &format!("`{t} "))
    }
}
