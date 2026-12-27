//! ENV-003: Android SDK detection, installed packages, and adb/emulator functional checks.
//!
//! Candidates: `ANDROID_HOME`, `ANDROID_SDK_ROOT`, Android Studio's default
//! `%LOCALAPPDATA%\Android\Sdk`, and the managed `<root>\android-sdk`. Packages are read from
//! each package's `source.properties` (`Pkg.Revision`), without running any tool.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::context::ScanContext;
use crate::model::{AndroidSdk, Health, Origin, SdkPackage};
use crate::pathsearch::normalize;
use crate::runner::{run, CHECK_TIMEOUT};

/// Package folders: fixed ones, and parents whose children are packages.
const SINGLE: &[&str] = &["platform-tools", "emulator", "tools"];
const FAMILIES: &[&str] = &[
    "build-tools",
    "platforms",
    "cmdline-tools",
    "ndk",
    "cmake",
    "sources",
];

/// Where Android SDKs are (nothing is checked yet: a look at a few folders).
#[must_use]
pub fn roots(ctx: &ScanContext) -> Vec<(PathBuf, Vec<Origin>)> {
    let mut found: Vec<(PathBuf, Origin)> = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(v) = ctx.var(var) {
            found.push((PathBuf::from(v), Origin::EnvVar));
        }
    }
    if let Some(local) = &ctx.local_app_data {
        found.push((local.join("Android").join("Sdk"), Origin::CommonDir));
    }
    found.push((ctx.managed_root.join("android-sdk"), Origin::Managed));

    let mut merged: Vec<(String, PathBuf, Vec<Origin>)> = Vec::new();
    for (root, origin) in found {
        // Env vars are kept even when wrong, so the report can say so.
        if !root.is_dir() && origin != Origin::EnvVar {
            continue;
        }
        let key = normalize(&root);
        if let Some(e) = merged.iter_mut().find(|(k, _, _)| *k == key) {
            if !e.2.contains(&origin) {
                e.2.push(origin);
            }
        } else {
            merged.push((key, root, vec![origin]));
        }
    }
    merged
        .into_iter()
        .map(|(_, root, origins)| (root, origins))
        .collect()
}

/// Checks the SDKs in `roots`. `child_env` is used for the functional checks (isolated
/// environment).
#[must_use]
pub fn detect(
    ctx: &ScanContext,
    roots: &[(PathBuf, Vec<Origin>)],
    child_env: &HashMap<String, String>,
) -> Vec<AndroidSdk> {
    crate::runner::side_by_side(roots, |(root, origins)| {
        Some(inspect(ctx, root, origins.clone(), child_env))
    })
    .into_iter()
    .flatten()
    .collect()
}

fn inspect(
    ctx: &ScanContext,
    root: &Path,
    origins: Vec<Origin>,
    child_env: &HashMap<String, String>,
) -> AndroidSdk {
    let packages = if root.is_dir() {
        list_packages(root)
    } else {
        Vec::new()
    };
    let licenses = std::fs::read_dir(root.join("licenses"))
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| e.file_name().into_string().ok())
                .collect()
        })
        .unwrap_or_default();
    let adb = root.join("platform-tools").join("adb.exe");
    let emulator = root.join("emulator").join("emulator.exe");
    AndroidSdk {
        root: root.display().to_string(),
        origins,
        cmdline_tools: packages
            .iter()
            .any(|p| p.path.starts_with("cmdline-tools/")),
        packages,
        licenses,
        adb: adb_health(&adb),
        emulator: check(ctx, &emulator, &["-version"], child_env),
    }
}

/// adb is checked from its files, never run: adb always creates `%USERPROFILE%\.android`
/// (it asks Windows for the profile folder and ignores `ANDROID_USER_HOME`, `ANDROID_SDK_HOME`
/// and a redirected `USERPROFILE` / `HOME`; clean-machine run 43262678951). Starting it during
/// a scan would leak that folder onto machines that never had Android tools.
fn adb_health(exe: &Path) -> Health {
    if !exe.is_file() {
        return Health::Broken("not installed".into());
    }
    let Some(dir) = exe.parent() else {
        return Health::Broken("no platform-tools folder".into());
    };
    let props = std::fs::read_to_string(dir.join("source.properties")).unwrap_or_default();
    let has_version = props.lines().any(|l| l.starts_with("Pkg.Revision="));
    let dlls = ["AdbWinApi.dll", "AdbWinUsbApi.dll"]
        .iter()
        .all(|d| dir.join(d).is_file());
    match (has_version, dlls) {
        (true, true) => Health::Ok,
        (false, _) => Health::Broken("platform-tools/source.properties has no version".into()),
        (_, false) => Health::Broken("adb support DLLs are missing".into()),
    }
}

fn check(ctx: &ScanContext, exe: &Path, args: &[&str], env: &HashMap<String, String>) -> Health {
    if !exe.is_file() {
        return Health::Broken("not installed".into());
    }
    if !ctx.run_checks {
        return Health::NotChecked("checks disabled".into());
    }
    match run(exe, args, env, CHECK_TIMEOUT) {
        Ok(o) if o.success() => Health::Ok,
        Ok(o) => Health::Broken(format!("exited with {:?}", o.code)),
        Err(e) => Health::Broken(e.to_string()),
    }
}

/// Runs `emulator -accel-check` with the isolated environment; `None` if no emulator.
#[must_use]
pub fn accel_check(
    ctx: &ScanContext,
    roots: &[(PathBuf, Vec<Origin>)],
    env: &HashMap<String, String>,
) -> Option<String> {
    if !ctx.run_checks {
        return None;
    }
    let exe = roots
        .iter()
        .map(|(root, _)| root.join("emulator").join("emulator.exe"))
        .find(|p| p.is_file())?;
    run(&exe, &["-accel-check"], env, CHECK_TIMEOUT)
        .ok()
        .map(|o| o.combined().trim().to_string())
}

/// Lists installed packages under an SDK root.
#[must_use]
pub fn list_packages(root: &Path) -> Vec<SdkPackage> {
    let mut out = Vec::new();
    for name in SINGLE {
        let dir = root.join(name);
        if dir.is_dir() {
            out.push(SdkPackage {
                path: (*name).to_string(),
                version: revision(&dir),
            });
        }
    }
    for family in FAMILIES {
        for child in children(&root.join(family)) {
            // TB-35: build-tools whose tools sit one folder too deep (Android CLI kept the
            // zip's top folder) do not count as installed; installing them again repairs them
            if *family == "build-tools"
                && child.join("package.xml").is_file()
                && !child.join("aapt2.exe").is_file()
            {
                continue;
            }
            let name = child
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            out.push(SdkPackage {
                path: format!("{family}/{name}"),
                version: revision(&child),
            });
        }
    }
    // system-images/<api>/<tag>/<abi>
    for api in children(&root.join("system-images")) {
        for tag in children(&api) {
            for abi in children(&tag) {
                let rel = |p: &Path| {
                    p.file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default()
                };
                out.push(SdkPackage {
                    path: format!("system-images/{}/{}/{}", rel(&api), rel(&tag), rel(&abi)),
                    version: revision(&abi),
                });
            }
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

fn children(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.is_dir() && !is_hidden(p))
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn is_hidden(p: &Path) -> bool {
    p.file_name()
        .is_some_and(|n| n.to_string_lossy().starts_with('.'))
}

/// `Pkg.Revision=37.0.0` from `source.properties`.
fn revision(dir: &Path) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("source.properties")).ok()?;
    parse_revision(&text)
}

#[must_use]
pub fn parse_revision(text: &str) -> Option<String> {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("Pkg.Revision="))
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(root: &Path, rel: &str, rev: &str) {
        let d = root.join(rel);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("source.properties"),
            format!("Pkg.Desc=x\nPkg.Revision={rev}\n"),
        )
        .unwrap();
    }

    #[test]
    fn revision_parsing() {
        assert_eq!(
            parse_revision("Pkg.Desc=a\nPkg.Revision=36.5.11\n"),
            Some("36.5.11".into())
        );
        assert_eq!(parse_revision("nothing"), None);
    }

    #[test]
    fn lists_packages_of_a_fake_sdk() {
        let root = std::env::temp_dir().join(format!("tumr-sdk-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        pkg(&root, "platform-tools", "37.0.1");
        pkg(&root, "emulator", "37.2.13");
        pkg(&root, "build-tools/36.0.0", "36.0.0");
        pkg(&root, "platforms/android-36", "2");
        pkg(&root, "ndk/28.2.13676358", "28.2.13676358");
        pkg(&root, "cmdline-tools/latest", "23.0");
        pkg(&root, "system-images/android-36/google_apis/x86_64", "7");
        std::fs::create_dir_all(root.join(".temp")).unwrap();
        let p = list_packages(&root);
        let paths: Vec<_> = p.iter().map(|x| x.path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "build-tools/36.0.0",
                "cmdline-tools/latest",
                "emulator",
                "ndk/28.2.13676358",
                "platform-tools",
                "platforms/android-36",
                "system-images/android-36/google_apis/x86_64"
            ]
        );
        assert_eq!(
            p.iter()
                .find(|x| x.path == "emulator")
                .unwrap()
                .version
                .as_deref(),
            Some("37.2.13")
        );

        let ctx = ScanContext::for_test(
            root.join("managed"),
            &[("ANDROID_HOME", &root.display().to_string())],
        );
        let sdks = detect(&ctx, &roots(&ctx), &HashMap::new());
        assert_eq!(sdks.len(), 1);
        assert!(sdks[0].cmdline_tools);
        assert!(
            matches!(sdks[0].adb, Health::Broken(_)),
            "no adb.exe in the fake SDK"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn adb_is_checked_from_its_files_without_running_it() {
        let dir = std::env::temp_dir().join(format!("tumr-env-adb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let adb = dir.join("adb.exe");
        // not an executable: running it would fail, so Ok proves it was not run
        std::fs::write(&adb, b"not a program").unwrap();
        assert!(
            matches!(adb_health(&adb), Health::Broken(_)),
            "no version file yet"
        );
        std::fs::write(dir.join("source.properties"), "Pkg.Revision=37.0.1\n").unwrap();
        assert!(matches!(adb_health(&adb), Health::Broken(m) if m.contains("DLL")));
        std::fs::write(dir.join("AdbWinApi.dll"), b"x").unwrap();
        std::fs::write(dir.join("AdbWinUsbApi.dll"), b"x").unwrap();
        assert_eq!(adb_health(&adb), Health::Ok);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn wrong_android_home_is_kept_for_reporting() {
        let ctx = ScanContext::for_test(r"C:\none".into(), &[("ANDROID_HOME", r"Z:\nope\sdk")]);
        let sdks = detect(&ctx, &roots(&ctx), &HashMap::new());
        assert_eq!(sdks.len(), 1);
        assert_eq!(sdks[0].packages, Vec::<SdkPackage>::new());
    }
}
