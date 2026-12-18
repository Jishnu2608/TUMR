//! `tumr update` (REL-002): checks the release manifest and installs a newer version.
//!
//! Installed copies (the NSIS per-user installer leaves `uninstall.exe` next to `tumr.exe`) are
//! updated by downloading the new installer, verifying its size and SHA-256 against the manifest
//! (and its Authenticode signature when `[update] require_signed`), stopping the Runtime Core and
//! running the installer silently. Portable / developer copies are told where to download.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use serde_json::json;
use tumr_installer::self_update::{self, Release};

use crate::core_process::CoreTarget;
use crate::fail;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn settings(target: &CoreTarget) -> Result<(String, String, bool), String> {
    let cfg =
        tumr_storage::config::Config::load_in(target.paths.root()).map_err(|e| e.to_string())?;
    let url = std::env::var("TUMR_UPDATE_URL")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| cfg.update.manifest().unwrap_or_default());
    Ok((url, cfg.update.channel, cfg.update.require_signed))
}

/// The installer leaves `uninstall.exe` in its folder; a portable or developer copy has none.
fn installed_dir() -> Option<PathBuf> {
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    if !dir.join("uninstall.exe").is_file() {
        return None;
    }
    // the full long path: the uninstaller removes shortcuts only when their target matches the
    // install folder exactly, so an 8.3 short path (C:\Users\ABCDEF~1\…) would leave them behind
    let long = std::fs::canonicalize(&dir).ok()?;
    let s = long.display().to_string();
    Some(PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s)))
}

fn windows_build() -> u32 {
    tumr_platform::os::windows_version().map_or(0, |v| v.build)
}

fn signature_ok(path: &Path) -> bool {
    let script = format!(
        "(Get-AuthenticodeSignature -LiteralPath '{}').Status -eq 'Valid'",
        path.display().to_string().replace('\'', "''")
    );
    Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "True")
}

fn describe(r: &Release) -> String {
    let size = r.file("installer").map_or(0, |f| f.size);
    #[allow(clippy::cast_precision_loss)]
    let mb = size as f64 / 1_048_576.0;
    format!(
        "{} ({}, {}{}, installer {mb:.1} MB){}",
        r.version,
        r.channel,
        r.date,
        if r.signed { ", signed" } else { ", unsigned" },
        if r.notes_url.is_empty() {
            String::new()
        } else {
            format!("\n  notes: {}", r.notes_url)
        }
    )
}

#[allow(clippy::fn_params_excessive_bools)] // one per command-line flag
pub async fn run(
    target: &CoreTarget,
    check_only: bool,
    yes: bool,
    relaunch: bool,
    json_out: bool,
) -> ExitCode {
    // STORE-004: the Microsoft Store updates its own copy
    if tumr_platform::package::store_install() {
        if json_out {
            println!(
                "{}",
                json!({ "current": VERSION, "configured": false, "store": true })
            );
        } else {
            println!(
                "Toolchain Universal Mobile Runtime {VERSION}. {}",
                tumr_platform::package::STORE_NOTE
            );
        }
        return ExitCode::SUCCESS;
    }
    let (url, channel, require_signed) = match settings(target) {
        Ok(s) => s,
        Err(e) => return fail(&e),
    };
    if url.is_empty() {
        if json_out {
            println!("{}", json!({ "current": VERSION, "configured": false }));
        } else {
            println!("Toolchain Universal Mobile Runtime {VERSION}. Update checks are off ([update] manifest_url = \"off\" in config.toml).");
        }
        return ExitCode::SUCCESS;
    }
    let u = url.clone();
    let manifest = match tokio::task::spawn_blocking(move || self_update::fetch_manifest(&u)).await
    {
        Ok(Ok(m)) => m,
        Ok(Err(e)) => return fail(&format!("cannot read the release manifest: {e}")),
        Err(e) => return fail(&e.to_string()),
    };
    let newer = self_update::pick(&manifest, VERSION, &channel, windows_build()).cloned();
    let attempt = previous_attempt(target);
    if json_out {
        println!(
            "{}",
            json!({ "current": VERSION, "channel": channel, "available": newer, "last_attempt": attempt })
        );
        if check_only || newer.is_none() {
            return ExitCode::SUCCESS;
        }
    } else if let Some(a) = &attempt {
        println!("{}", a["message"].as_str().unwrap_or_default());
    }
    let Some(rel) = newer else {
        println!("Toolchain Universal Mobile Runtime {VERSION} is up to date ({channel}).");
        return ExitCode::SUCCESS;
    };
    println!("Update available: {VERSION} → {}", describe(&rel));
    if check_only {
        println!("Install it with `tumr update`.");
        return ExitCode::SUCCESS;
    }
    let Some(dir) = installed_dir() else {
        let link = rel
            .file("portable")
            .map_or(rel.notes_url.as_str(), |f| f.url.as_str());
        println!("This copy was not installed with the installer (portable or developer build); download the new version: {link}");
        return ExitCode::SUCCESS;
    };
    let Some(file) = rel.file("installer").cloned() else {
        return fail("the release has no installer");
    };
    if require_signed && !rel.signed {
        return fail("this release is unsigned and [update] require_signed is on");
    }
    if !yes {
        print!("Download and install {} now? The Runtime Core and its emulators stop while it installs. [y/N] ", rel.version);
        let _ = std::io::Write::flush(&mut std::io::stdout());
        let mut a = String::new();
        let _ = std::io::stdin().read_line(&mut a);
        if !matches!(a.trim(), "y" | "Y" | "yes") {
            println!("Not updated.");
            return ExitCode::SUCCESS;
        }
    }
    download_and_install(target, &rel, &file, &url, &dir, require_signed, relaunch).await
}

/// Downloads and checks the installer, stops the app and the Core, and starts the installer
/// wrapper. If the wrapper cannot start, the app is opened again (when it was closed for this) and
/// the next check reports the failed attempt.
async fn download_and_install(
    target: &CoreTarget,
    rel: &Release,
    file: &self_update::ReleaseFile,
    url: &str,
    dir: &Path,
    require_signed: bool,
    relaunch: bool,
) -> ExitCode {
    // a fresh folder per run: nothing left from an earlier (or someone else's) download is used
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    // the installer runs after this program exits, so its folder cannot be removed now; earlier
    // update folders (a day or more old, long installed) are removed instead (TEST-004)
    remove_old_update_folders(&std::env::temp_dir(), std::time::SystemTime::now());
    let tmp = std::env::temp_dir().join(format!("tumr-update-{}-{nonce}", std::process::id()));
    let u = url.to_string();
    let f = file.clone();
    let t = tmp.clone();
    println!("Downloading {} …", file.name);
    let installer =
        match tokio::task::spawn_blocking(move || self_update::download(&u, &f, &t)).await {
            Ok(Ok(p)) => p,
            Ok(Err(e)) => {
                log(
                    target,
                    &format!("update {VERSION} -> {}: download failed: {e}", rel.version),
                );
                return fail(&format!("download failed: {e}"));
            }
            Err(e) => return fail(&e.to_string()),
        };
    println!("Verified size and SHA-256.");
    log(
        target,
        &format!(
            "update {VERSION} -> {}: downloaded and verified {}",
            rel.version,
            installer.display()
        ),
    );
    if require_signed && !signature_ok(&installer) {
        let _ = std::fs::remove_file(&installer);
        return fail("the installer has no valid Authenticode signature; not installed");
    }
    // the installer replaces tumr-core.exe: close the preview window first (it would start the
    // Core again), then stop the Core; the installer's hook does the same
    let _ = Command::new("taskkill")
        .args(["/F", "/IM", "tumr-desktop.exe"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    crate::stop_quiet(target).await;
    match spawn_installer(target, &installer, dir, &rel.version, relaunch) {
        Ok(()) => {
            println!("Installing {} in the background (about a minute). Run `tumr --version` afterwards to check.", rel.version);
            ExitCode::SUCCESS
        }
        Err(e) => {
            log(
                target,
                &format!(
                    "update {VERSION} -> {}: cannot start the installer: {e}",
                    rel.version
                ),
            );
            if relaunch {
                let _ = spawn_background(&mut Command::new(dir.join("tumr-desktop.exe")));
            }
            fail(&format!("cannot start the installer: {e}"))
        }
    }
}

/// Removes `tumr-update-*` folders in `temp` last changed more than a day before `now`: downloads
/// of earlier updates whose installer has long finished. Returns how many went.
fn remove_old_update_folders(temp: &Path, now: std::time::SystemTime) -> usize {
    const DAY: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
    let mut removed = 0;
    for e in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = e.file_name();
        if !name.to_string_lossy().starts_with("tumr-update-") || !e.path().is_dir() {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age > DAY));
        if old && std::fs::remove_dir_all(e.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

// ---- the installer run and what became of it (UPD-005) ---------------------------------------
//
// The installer must replace this tumr.exe, so it runs after this program exits, in a small
// PowerShell wrapper that waits for it, records its exit code and (with `relaunch`) opens the
// desktop app again. UPD-005: that wrapper was started with DETACHED_PROCESS, and Windows
// PowerShell 5.1 started without a console exits at once (exit code 0) without running its
// command, so "Update now" closed the app and never installed anything. It now starts with
// CREATE_NO_WINDOW (a hidden console), breaks away from the caller's job where allowed, and every
// attempt leaves a record (`update-result.json`, `logs\update.log`) that the next check reports.

/// The record of the last update attempt (in the data folder).
fn result_file(target: &CoreTarget) -> PathBuf {
    target.paths.root().join("update-result.json")
}

/// The update log (in the logs folder).
fn log_file(target: &CoreTarget) -> PathBuf {
    target.paths.logs_dir().join("update.log")
}

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Appends one line to the update log; a log that cannot be written is not an error.
fn log(target: &CoreTarget, line: &str) {
    use std::io::Write as _;
    let path = log_file(target);
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{} {line}", now_unix());
    }
}

/// PowerShell that runs the installer silently into `dir` and waits for it, writes the outcome to
/// `result` (JSON: `version`, `from`, `state` = `finished`, `exit_code` or `error`, `at_unix`) and a line to
/// `log`, then, with `relaunch`, opens the desktop app again. NSIS wants `/D=` last and unquoted,
/// so the arguments are one string.
fn installer_script(
    installer: &Path,
    dir: &Path,
    version: &str,
    result: &Path,
    log: &Path,
    relaunch: bool,
) -> String {
    let q = |p: &Path| p.display().to_string().replace('\'', "''");
    let v = version.replace('\'', "''");
    let mut s = format!(
        "$code = $null; $err = $null; \
         try {{ $p = Start-Process -FilePath '{inst}' -ArgumentList '/S /D={dir}' -Wait -PassThru -ErrorAction Stop; $code = $p.ExitCode }} \
         catch {{ $err = $_.Exception.Message }}; \
         $at = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); \
         [IO.File]::WriteAllText('{res}', (@{{ version = '{v}'; from = '{from}'; state = 'finished'; exit_code = $code; error = $err; at_unix = $at }} | ConvertTo-Json -Compress)); \
         Add-Content -LiteralPath '{log}' -Value (\"$at installer for {v} finished: exit code $code $err\")",
        inst = q(installer),
        dir = q(dir),
        res = q(result),
        log = q(log),
        from = VERSION,
    );
    if relaunch {
        use std::fmt::Write as _;
        let _ = write!(
            s,
            "; Start-Process -FilePath '{}'",
            q(&dir.join("tumr-desktop.exe"))
        );
    }
    s
}

/// Starts `cmd` in the background so it outlives this program: no console window (a hidden one:
/// Windows PowerShell without a console exits without running anything), its own process group,
/// and out of the caller's job when the job allows it (a job that ends with the desktop app would
/// end the installer too). Returns the process id.
fn spawn_background(cmd: &mut Command) -> std::io::Result<u32> {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB);
        if let Ok(c) = cmd.spawn() {
            return Ok(c.id());
        }
        // some jobs forbid breakaway
        cmd.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
    }
    cmd.spawn().map(|c| c.id())
}

/// The PowerShell command that runs `script` hidden.
fn powershell(script: &str) -> Command {
    let mut c = Command::new("powershell");
    c.args([
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-WindowStyle",
        "Hidden",
        "-Command",
        script,
    ]);
    c
}

/// Runs the installer silently into the same folder through the wrapper (above), after recording
/// that the attempt started; with `relaunch`, the desktop app opens again afterwards.
fn spawn_installer(
    target: &CoreTarget,
    installer: &Path,
    dir: &Path,
    version: &str,
    relaunch: bool,
) -> std::io::Result<()> {
    let result = result_file(target);
    let started = serde_json::json!({
        "version": version, "from": VERSION, "state": "started", "at_unix": now_unix(),
        "installer": installer.display().to_string(),
    });
    std::fs::write(&result, started.to_string())?;
    let script = installer_script(
        installer,
        dir,
        version,
        &result,
        &log_file(target),
        relaunch,
    );
    let pid = spawn_background(&mut powershell(&script))?;
    log(
        target,
        &format!(
            "update {VERSION} -> {version}: installer wrapper started (pid {pid}) for {} into {}",
            installer.display(),
            dir.display()
        ),
    );
    Ok(())
}

/// The last attempt for this copy (see [`last_attempt`]); a record of an attempt that reached this
/// version is removed and logged as installed.
fn previous_attempt(target: &CoreTarget) -> Option<serde_json::Value> {
    let path = result_file(target);
    let text = std::fs::read_to_string(&path).ok()?;
    let a = last_attempt(Some(&text), VERSION, now_unix());
    if a.is_none() {
        let _ = std::fs::remove_file(&path);
        log(target, &format!("update to {VERSION} installed"));
    }
    a
}

/// How long an attempt may stay "started" before it counts as not finished.
const ATTEMPT_GRACE_SECS: u64 = 10 * 60;

/// What the last update attempt left behind, for a copy at version `current`: `None` when there
/// was none or it worked (then the record is removed), otherwise why it did not.
#[must_use]
pub fn last_attempt(record: Option<&str>, current: &str, now: u64) -> Option<serde_json::Value> {
    let v: serde_json::Value = serde_json::from_str(record?.trim_start_matches('\u{feff}')).ok()?;
    let version = v["version"].as_str()?;
    let reached = match (
        self_update::version_key(current),
        self_update::version_key(version),
    ) {
        (Some(c), Some(t)) => c >= t,
        _ => false,
    };
    if reached {
        return None;
    }
    let at = v["at_unix"].as_u64().unwrap_or(0);
    let problem = match v["state"].as_str() {
        Some("started") if now.saturating_sub(at) < ATTEMPT_GRACE_SECS => return Some(serde_json::json!({
            "version": version, "state": "installing", "at_unix": at,
            "message": format!("The update to {version} is still installing."),
        })),
        Some("started") => format!("The update to {version} did not install: the installer did not run or did not finish."),
        _ => match (v["exit_code"].as_i64(), v["error"].as_str()) {
            (_, Some(e)) if !e.is_empty() => format!("The update to {version} did not install: the installer could not start ({e})."),
            (Some(0), _) => format!("The installer for {version} finished, but this copy is still {current}: its files were not replaced (are they in use?)."),
            (Some(c), _) => format!("The update to {version} did not install: the installer ended with exit code {c}."),
            (None, _) => format!("The update to {version} did not install."),
        },
    };
    Some(serde_json::json!({
        "version": version, "state": "failed", "at_unix": at, "exit_code": v["exit_code"],
        "message": problem,
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn old_update_folders_go_new_ones_and_others_stay() {
        let temp = std::env::temp_dir().join(format!("tumr-upd-sweep-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp);
        for d in ["tumr-update-1-1", "tumr-update-2-2", "something-else"] {
            std::fs::create_dir_all(temp.join(d)).unwrap();
        }
        let now = std::time::SystemTime::now();
        assert_eq!(super::remove_old_update_folders(&temp, now), 0, "all fresh");
        let later = now + std::time::Duration::from_secs(2 * 24 * 60 * 60);
        assert_eq!(super::remove_old_update_folders(&temp, later), 2);
        assert!(temp.join("something-else").is_dir());
        let _ = std::fs::remove_dir_all(&temp);
    }

    use super::*;

    #[test]
    fn the_wrapper_records_the_outcome_and_relaunches_only_when_asked() {
        let s = installer_script(
            Path::new(r"C:\Temp\it's\setup.exe"),
            Path::new(r"C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime"),
            "0.1.36",
            Path::new(r"C:\Users\u\.tumr\update-result.json"),
            Path::new(r"C:\Users\u\.tumr\logs\update.log"),
            true,
        );
        assert!(s.contains(r"-FilePath 'C:\Temp\it''s\setup.exe'"), "{s}");
        assert!(
            s.contains(r"-ArgumentList '/S /D=C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime' -Wait -PassThru"),
            "{s}"
        );
        assert!(
            s.contains("exit_code = $code") && s.contains("state = 'finished'"),
            "{s}"
        );
        assert!(s.ends_with(r"Start-Process -FilePath 'C:\Users\u\AppData\Local\Toolchain Universal Mobile Runtime\tumr-desktop.exe'"), "{s}");
        let no = installer_script(
            Path::new("a.exe"),
            Path::new("d"),
            "0.1.36",
            Path::new("r"),
            Path::new("l"),
            false,
        );
        assert!(!no.contains("tumr-desktop.exe"), "{no}");
    }

    #[test]
    fn last_attempt_says_what_went_wrong() {
        let rec = |v: serde_json::Value| v.to_string();
        let now = 1_000_000;
        // reached: nothing to report
        let ok = rec(
            serde_json::json!({"version": "0.1.36", "state": "finished", "exit_code": 0, "at_unix": now}),
        );
        assert!(last_attempt(Some(&ok), "0.1.36", now).is_none());
        // started recently: still installing
        let started =
            rec(serde_json::json!({"version": "0.1.36", "state": "started", "at_unix": now - 30}));
        assert_eq!(
            last_attempt(Some(&started), "0.1.35", now).unwrap()["state"],
            "installing"
        );
        // started long ago and never finished (the UPD-005 case)
        let a = last_attempt(Some(&started), "0.1.35", now + 3600).unwrap();
        assert_eq!(a["state"], "failed");
        assert!(a["message"]
            .as_str()
            .unwrap()
            .contains("did not run or did not finish"));
        // finished with an error code, or "success" without the files replaced
        let bad = rec(
            serde_json::json!({"version": "0.1.36", "state": "finished", "exit_code": 2, "at_unix": now}),
        );
        assert!(last_attempt(Some(&bad), "0.1.35", now).unwrap()["message"]
            .as_str()
            .unwrap()
            .contains("exit code 2"));
        let stale = rec(
            serde_json::json!({"version": "0.1.36", "state": "finished", "exit_code": 0, "at_unix": now}),
        );
        assert!(
            last_attempt(Some(&stale), "0.1.35", now).unwrap()["message"]
                .as_str()
                .unwrap()
                .contains("not replaced")
        );
        // PowerShell may write a BOM; garbage is ignored
        assert!(last_attempt(Some(&format!("\u{feff}{bad}")), "0.1.35", now).is_some());
        assert!(last_attempt(Some("not json"), "0.1.35", now).is_none());
        assert!(last_attempt(None, "0.1.35", now).is_none());
    }

    /// UPD-005 regression: the hidden PowerShell really runs its command (started with
    /// `DETACHED_PROCESS` it exited at once without running anything).
    #[test]
    fn the_background_powershell_runs_its_command() {
        let marker = std::env::temp_dir().join(format!("tumr-upd-ps-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        let script = format!(
            "[IO.File]::WriteAllText('{}', 'ran')",
            marker.display().to_string().replace('\'', "''")
        );
        spawn_background(&mut powershell(&script)).expect("powershell starts");
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while !marker.is_file() && std::time::Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        assert_eq!(std::fs::read_to_string(&marker).unwrap_or_default(), "ran");
        let _ = std::fs::remove_file(&marker);
    }
}
