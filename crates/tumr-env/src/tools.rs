//! ENV-004: Flutter, Node.js, package managers, Git, Android CLI and Android Studio.
//!
//! Functional checks are `--version`-style runs. Flutter itself is **not** run (it can be slow,
//! download artefacts or send analytics on first use); its version comes from the SDK files and
//! its health from the presence of the Dart SDK cache.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::context::ScanContext;
use crate::model::{Health, Origin, Tool};
use crate::pathsearch::{find, normalize};
use crate::runner::{run, CHECK_TIMEOUT};

/// Detects all tools, each at the same time (OPT-106). `child_env` is the isolated environment for
/// functional checks.
#[must_use]
pub fn detect(
    ctx: &ScanContext,
    sdk_roots: &[PathBuf],
    child_env: &HashMap<String, String>,
) -> Vec<Tool> {
    let android_cli_extra: Vec<PathBuf> = sdk_roots
        .iter()
        .map(|r| {
            r.join("cmdline-tools")
                .join("latest")
                .join("bin")
                .join("android.exe")
        })
        .collect();
    let version: &[&str] = &["--version"];
    let named = |name: &'static str, extra: Vec<PathBuf>| (name, name, version, extra);
    let checks: Vec<(&str, &str, &[&str], Vec<PathBuf>)> = vec![
        named("node", managed_bins(ctx, "node", &[""])),
        named("npm", vec![]),
        named("pnpm", vec![]),
        named("yarn", vec![]),
        named("bun", vec![]),
        // INS-008: the managed MinGit is `<toolchains>\git\<version>\cmd\git.exe`
        named("git", managed_bins(ctx, "git", &["cmd"])),
        (
            "android-cli",
            "android",
            &["-V", "--no-metrics"],
            android_cli_extra,
        ),
    ];
    let mut tools = flutter(ctx);
    tools.extend(
        crate::runner::side_by_side(&checks, |(name, exe, args, extra)| {
            simple(ctx, name, exe, args, extra, child_env)
        })
        .into_iter()
        .flatten(),
    );
    tools.extend(android_studio(ctx));
    tools
}

/// Android Studio's folder, which brings a JDK.
#[must_use]
pub fn studio_home(ctx: &ScanContext) -> Option<PathBuf> {
    android_studio(ctx).map(|t| PathBuf::from(t.path))
}

/// A tool found on PATH or at extra locations, checked with `args`.
fn simple(
    ctx: &ScanContext,
    name: &str,
    exe: &str,
    args: &[&str],
    extra: &[PathBuf],
    env: &HashMap<String, String>,
) -> Vec<Tool> {
    let mut found: Vec<(PathBuf, Origin)> = Vec::new();
    if let Some(p) = find(ctx, exe) {
        found.push((p, Origin::Path));
    }
    for p in extra.iter().filter(|p| p.is_file()) {
        let origin = if p.starts_with(&ctx.managed_root) {
            Origin::Managed
        } else {
            Origin::CommonDir
        };
        found.push((p.clone(), origin));
    }
    let mut out: Vec<Tool> = Vec::new();
    for (path, origin) in found {
        let key = normalize(&path);
        if let Some(t) = out
            .iter_mut()
            .find(|t| normalize(Path::new(&t.path)) == key)
        {
            if !t.origins.contains(&origin) {
                t.origins.push(origin);
            }
            continue;
        }
        let (version, health) = if ctx.run_checks {
            match run(&path, args, env, CHECK_TIMEOUT) {
                Ok(o) if o.success() => (parse_version(&o.combined()), Health::Ok),
                Ok(o) => (
                    None,
                    Health::Broken(format!(
                        "{name} {} exited with {:?}",
                        args.join(" "),
                        o.code
                    )),
                ),
                Err(e) => (None, Health::Broken(e.to_string())),
            }
        } else {
            (None, Health::NotChecked("checks disabled".into()))
        };
        out.push(Tool {
            name: name.into(),
            path: path.display().to_string(),
            version,
            origins: vec![origin],
            health,
        });
    }
    out
}

/// First version-looking token: `v26.13.0` → `26.13.0`, `git version 2.52.0.windows.1` → `2.52.0.windows.1`.
#[must_use]
pub fn parse_version(text: &str) -> Option<String> {
    text.split_whitespace()
        .map(|w| {
            w.trim_start_matches('v')
                .trim_matches(|c: char| c == ',' || c == '"')
        })
        .find(|w| w.chars().next().is_some_and(|c| c.is_ascii_digit()) && w.contains('.'))
        .map(String::from)
}

fn managed_bins(ctx: &ScanContext, family: &str, rel: &[&str]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for dir in std::fs::read_dir(ctx.managed_root.join(family))
        .into_iter()
        .flatten()
        .flatten()
    {
        for r in rel {
            let base = if r.is_empty() {
                dir.path()
            } else {
                dir.path().join(r)
            };
            out.push(base.join(format!("{family}.exe")));
        }
    }
    out
}

/// `3.50.4` as numbers, so that `3.9` comes before `3.10`.
fn numbers(version: &str) -> Vec<u32> {
    version
        .split(['.', '-'])
        .map_while(|n| n.parse().ok())
        .collect()
}

fn flutter(ctx: &ScanContext) -> Vec<Tool> {
    let mut roots: Vec<(PathBuf, Origin)> = Vec::new();
    if let Some(bat) = find(ctx, "flutter") {
        if let Some(root) = bat.parent().and_then(Path::parent) {
            roots.push((root.to_path_buf(), Origin::Path));
        }
    }
    // MATE-143: the newest first. A project that pins none gets it, and TUMR Mate has that one
    let mut managed: Vec<PathBuf> = std::fs::read_dir(ctx.managed_root.join("flutter"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|d| d.path())
        .collect();
    managed.sort_by_key(|p| std::cmp::Reverse(numbers(&flutter_version(p).unwrap_or_default())));
    roots.extend(managed.into_iter().map(|p| (p, Origin::Managed)));
    let mut out: Vec<Tool> = Vec::new();
    for (root, origin) in roots {
        if !root.join("bin").join("flutter.bat").is_file() {
            continue;
        }
        let key = normalize(&root);
        if let Some(t) = out
            .iter_mut()
            .find(|t| normalize(Path::new(&t.path)) == key)
        {
            t.origins.push(origin);
            continue;
        }
        let version = flutter_version(&root);
        let dart = root
            .join("bin")
            .join("cache")
            .join("dart-sdk")
            .join("bin")
            .join("dart.exe");
        let health = if dart.is_file() {
            Health::Ok
        } else {
            Health::NotChecked(
                "Flutter has not been run yet (its first run downloads the Dart SDK)".into(),
            )
        };
        out.push(Tool {
            name: "flutter".into(),
            path: root.display().to_string(),
            version,
            origins: vec![origin],
            health,
        });
    }
    out
}

/// Flutter version from `bin/cache/flutter.version.json` (`frameworkVersion`) or the legacy `version` file.
/// The version a Flutter SDK says it has.
#[must_use]
pub fn flutter_version(root: &Path) -> Option<String> {
    if let Ok(text) =
        std::fs::read_to_string(root.join("bin").join("cache").join("flutter.version.json"))
    {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(s) = v.get("frameworkVersion").and_then(|x| x.as_str()) {
                return Some(s.to_string());
            }
        }
    }
    std::fs::read_to_string(root.join("version"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn android_studio(ctx: &ScanContext) -> Option<Tool> {
    let mut candidates: Vec<(PathBuf, Origin)> = Vec::new();
    if ctx.use_registry {
        if let Ok(Some(p)) = tumr_platform::registry::read_string(
            tumr_platform::registry::Hive::LocalMachine,
            r"SOFTWARE\Android Studio",
            "Path",
        ) {
            candidates.push((PathBuf::from(p), Origin::Registry));
        }
    }
    for pf in &ctx.program_files {
        candidates.push((pf.join("Android").join("Android Studio"), Origin::CommonDir));
    }
    if let Some(local) = &ctx.local_app_data {
        candidates.push((
            local.join("Programs").join("Android Studio"),
            Origin::CommonDir,
        ));
    }
    let (home, origin) = candidates
        .into_iter()
        .find(|(p, _)| p.join("bin").join("studio64.exe").is_file())?;
    let version = std::fs::read_to_string(home.join("product-info.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("version").and_then(|x| x.as_str()).map(String::from));
    Some(Tool {
        name: "android-studio".into(),
        path: home.display().to_string(),
        version,
        origins: vec![origin],
        health: Health::NotChecked("not started (IDE)".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_parsing() {
        assert_eq!(parse_version("v26.13.0\n"), Some("26.13.0".into()));
        assert_eq!(
            parse_version("git version 2.52.0.windows.1"),
            Some("2.52.0.windows.1".into())
        );
        assert_eq!(parse_version("11.20.0"), Some("11.20.0".into()));
        assert_eq!(parse_version("1.1.16717390"), Some("1.1.16717390".into()));
        assert_eq!(parse_version("no digits here"), None);
    }

    #[test]
    fn flutter_found_via_path_with_version_file_and_missing_cache() {
        let base = std::env::temp_dir().join(format!("tumr-flutter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("flutter");
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("bin").join("flutter.bat"), "").unwrap();
        std::fs::write(root.join("version"), "3.47.9\n").unwrap();
        let path = root.join("bin").display().to_string();
        let ctx = ScanContext::for_test(
            base.join("managed"),
            &[("PATH", &path), ("PATHEXT", ".BAT")],
        );
        let f = flutter(&ctx);
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].version.as_deref(), Some("3.47.9"));
        assert!(matches!(f[0].health, Health::NotChecked(_)));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// MATE-143: `3.9` is older than `3.50`, whatever the folder's list says.
    #[test]
    fn the_newest_flutter_of_tumr_comes_first() {
        let base = std::env::temp_dir().join(format!("tumr-flutters-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for v in ["3.50.0", "3.50.4", "3.9.0"] {
            let bin = base.join("flutter").join(v).join("bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("flutter.bat"), "").unwrap();
            std::fs::write(bin.with_file_name("version"), v).unwrap();
        }
        let f = flutter(&ScanContext::for_test(base.clone(), &[]));
        let v: Vec<_> = f.iter().filter_map(|t| t.version.as_deref()).collect();
        assert_eq!(v, ["3.50.4", "3.50.0", "3.9.0"]);
        let _ = std::fs::remove_dir_all(&base);
    }
}
