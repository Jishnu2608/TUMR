//! MATE-123: the space custom Mates take. Their build output is many gigabytes and only makes the
//! next build quicker, so it goes when nobody builds; the finished app stays.

use std::path::{Path, PathBuf};
use std::sync::Weak;
use std::time::{Duration, SystemTime};

use serde::Serialize;

use crate::api_server::ApiState;

/// What a build needs at its height, measured with React Native 0.88 for one phone type: 12 GB.
pub(crate) const NEEDS: u64 = 14_000_000_000;
/// The build output stays this long after the last build.
const QUICK: Duration = Duration::from_secs(24 * 3600);
/// MATE-138 (owner, 2026-12-27): a custom Mate that opened no project for this long goes. The app on
/// the device stays; only the next build for it takes as long as the first.
pub(crate) const UNUSED_DAYS: u64 = 30;
/// Touched whenever a project opens in it.
const USED: &str = "used";
const LOOK_EVERY: Duration = Duration::from_secs(3600);
/// Written before a build and removed after it.
pub(crate) const BUILDING: &str = "building";
/// The finished app, apart from the build output.
pub(crate) const APK: &str = "mate.apk";

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CustomMate {
    /// For `components.remove`.
    pub id: String,
    pub name: String,
    pub projects: Vec<String>,
    pub bytes: u64,
    /// Since a project was last opened in it, or since its last build.
    pub unused_days: u64,
}

/// Every custom Mate on this PC.
pub(crate) fn list(state: &ApiState) -> Vec<CustomMate> {
    roots(state)
        .into_iter()
        .map(|r| CustomMate {
            id: format!("mate/{}", name(&r)),
            name: crate::mate_build::label_of(&name(&r)),
            projects: crate::mate_build::projects_of(&r),
            bytes: bytes(&r),
            unused_days: unused(&r).as_secs() / 86_400,
        })
        .collect()
}

/// Holds what [`bytes`] counted: a custom Mate is more than a hundred thousand files.
const SIZE: &str = "size.txt";

/// Counted once after each build (TB-97).
fn bytes(root: &Path) -> u64 {
    let at = |p: &str| {
        std::fs::metadata(root.join(p))
            .and_then(|m| m.modified())
            .ok()
    };
    let known = root.join(SIZE);
    let fresh = at(SIZE).is_some_and(|s| at("mate.json").is_none_or(|m| s >= m));
    let building = root.join(BUILDING).exists();
    if fresh && !building {
        if let Some(n) = std::fs::read_to_string(&known)
            .ok()
            .and_then(|t| t.trim().parse().ok())
        {
            return n;
        }
    }
    let n = tumr_installer::manage::size_of(root);
    if !building {
        let _ = std::fs::write(known, n.to_string());
    }
    n
}

fn name(root: &Path) -> String {
    root.file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn roots(state: &ApiState) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(state.toolchains.join("mate"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    v.sort();
    v
}

/// Since the last build.
fn age(root: &Path) -> Duration {
    let of = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    of(root.join("mate.json"))
        .or_else(|| of(root.to_path_buf()))
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .unwrap_or_default()
}

/// Since it was last built or a project was opened in it.
fn unused(root: &Path) -> Duration {
    let used = std::fs::metadata(root.join(USED))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok());
    used.map_or_else(|| age(root), |u| u.min(age(root)))
}

/// The folder of a custom Mate's package: `customrn85` is in `rn85`, `custom` in that of the newest
/// Expo SDK. `None` for a standard Mate.
fn folder_of(package: &str, newest: &str) -> Option<String> {
    let rest = package.strip_prefix("com.tumr.mate.custom")?;
    Some(if rest.is_empty() { newest } else { rest }.to_string())
}

/// A project was opened in this Mate.
pub(crate) fn used(state: &ApiState, package: &str) {
    let expo = tumr_mate::check::Contents::standard().modules["expo"].clone();
    let newest = expo.split('.').next().unwrap_or_default();
    if let Some(folder) = folder_of(package, newest) {
        let root = state.toolchains.join("mate").join(folder);
        if root.is_dir() {
            let _ = std::fs::write(root.join(USED), "");
        }
    }
}

/// Whether it has been unused for too long. One from before this was counted starts to count now.
fn too_old(root: &Path) -> bool {
    if !root.join(USED).exists() {
        let _ = std::fs::write(root.join(USED), "");
        return false;
    }
    !root.join(BUILDING).exists() && unused(root) >= Duration::from_secs(UNUSED_DAYS * 86_400)
}

/// The folders a build made, and nothing else: `build` only beside a Gradle file.
fn output(root: &Path) -> Vec<PathBuf> {
    let mut found = vec![root.join("x")];
    found.retain(|p| p.is_dir());
    let mut look = vec![(root.to_path_buf(), false)];
    while let Some((folder, module)) = look.pop() {
        let all: Vec<_> = std::fs::read_dir(&folder)
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        let has = |file: &str| {
            all.iter()
                .any(|e| e.file_name().to_string_lossy().starts_with(file))
        };
        // a module may be nothing but its output: `sdk57` builds the code of the other Mate
        let settings = has("settings.gradle");
        let gradle = module || settings || has("build.gradle");
        for e in all {
            // a link inside `node_modules` leads elsewhere
            if !e.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let path = e.path();
            match e.file_name().to_string_lossy().as_ref() {
                ".cxx" | ".gradle" | ".kotlin" => found.push(path),
                "build" if gradle => found.push(path),
                "x" if folder == root => {}
                _ => look.push((path, settings)),
            }
        }
    }
    found
}

/// Deletes what a build made; the next one takes as long as the first. Returns the bytes freed.
pub(crate) fn tidy(root: &Path) -> u64 {
    if root.join(BUILDING).exists() && age_of_marker(root) < Duration::from_secs(2 * 3600) {
        return 0;
    }
    let _ = std::fs::remove_file(root.join(SIZE));
    output(root)
        .iter()
        .map(|p| {
            let bytes = tumr_installer::manage::size_of(p);
            // deep paths of the C++ build are longer than Windows allows without the prefix
            let long = PathBuf::from(format!(
                r"\\?\{}",
                p.display().to_string().replace('/', "\\")
            ));
            if std::fs::remove_dir_all(long).is_ok() {
                bytes
            } else {
                bytes.saturating_sub(tumr_installer::manage::size_of(p))
            }
        })
        .sum()
}

fn age_of_marker(root: &Path) -> Duration {
    std::fs::metadata(root.join(BUILDING))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .unwrap_or_default()
}

/// `tumr clean`: all of them, now.
pub(crate) fn tidy_all(state: &ApiState) -> u64 {
    roots(state).iter().map(|r| tidy(r)).sum()
}

/// `components.remove` of `mate/<name>`; `None`: that is no custom Mate.
pub(crate) fn remove(state: &ApiState, id: &str) -> Option<Result<u64, String>> {
    let wanted = id.strip_prefix("mate/")?;
    let Some(root) = roots(state).into_iter().find(|r| name(r) == wanted) else {
        return Some(Err(format!("{id} is not there")));
    };
    if root.join(BUILDING).exists() && age_of_marker(&root) < Duration::from_secs(2 * 3600) {
        return Some(Err("it is being built now".into()));
    }
    Some(delete(&root))
}

pub(crate) fn delete(root: &Path) -> Result<u64, String> {
    let bytes = tumr_installer::manage::size_of(root);
    let long = format!(r"\\?\{}", root.display().to_string().replace('/', "\\"));
    std::fs::remove_dir_all(long)
        .map_err(|e| format!("{} is in use ({e})", root.display()))
        .map(|()| bytes)
}

/// Looks once an hour for custom Mates that nobody built since yesterday, or used for a month.
pub(crate) fn start_idle_watch(state: &std::sync::Arc<ApiState>) {
    let weak: Weak<ApiState> = std::sync::Arc::downgrade(state);
    let _ = std::thread::Builder::new()
        .name("mate-space".into())
        .spawn(move || loop {
            std::thread::sleep(LOOK_EVERY);
            let Some(state) = weak.upgrade() else { return };
            for root in roots(&state) {
                if too_old(&root) {
                    match delete(&root) {
                        Ok(bytes) => {
                            tracing::info!(mate = %name(&root), bytes, days = UNUSED_DAYS, "unused custom Mate deleted");
                        }
                        Err(e) => tracing::warn!(error = %e, "an unused custom Mate stays"),
                    }
                    continue;
                }
                // only where the finished app is kept apart
                if root.join(APK).is_file() && age(&root) > QUICK {
                    let freed = tidy(&root);
                    if freed > 0 {
                        tracing::info!(mate = %name(&root), bytes = freed, "build output of a custom Mate deleted");
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// MATE-138: counted from the last use, not from the last build.
    #[test]
    fn a_custom_mate_goes_a_month_after_its_last_use() {
        let t = crate::test_support::TempRoot::new("mate-unused");
        let root = t.path();
        let days_ago = |file: &str, days: u64| {
            let f = std::fs::File::create(root.join(file)).unwrap();
            let then = SystemTime::now() - Duration::from_secs(days * 86_400 + 60);
            f.set_modified(then).unwrap();
        };
        days_ago("mate.json", 90);
        assert!(!too_old(root), "from before: counts from today");
        assert!(root.join(USED).is_file());
        days_ago(USED, 29);
        assert!(!too_old(root));
        days_ago(USED, 30);
        assert!(too_old(root));
        std::fs::write(root.join(BUILDING), "").unwrap();
        assert!(!too_old(root), "never during a build");
        std::fs::remove_file(root.join(BUILDING)).unwrap();
        days_ago("mate.json", 1);
        assert!(!too_old(root), "built yesterday");

        assert_eq!(folder_of("com.tumr.mate.custom", "58").unwrap(), "58");
        assert_eq!(folder_of("com.tumr.mate.custom57", "58").unwrap(), "57");
        assert_eq!(folder_of("com.tumr.mate.customrn85", "58").unwrap(), "rn85");
        assert_eq!(folder_of("com.tumr.mate", "58"), None);
    }

    #[test]
    fn only_what_a_build_made_goes() {
        let t = crate::test_support::TempRoot::new("mate-space");
        let root = t.path();
        let file = |p: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "1234567890").unwrap();
        };
        for p in [
            "mate.json",
            "mate.apk",
            "android/build.gradle.kts",
            "android/app/build.gradle.kts",
            "android/app/src/Main.kt",
            "node_modules/a/build/index.js", // JavaScript, not Gradle's
            "node_modules/a/android/build.gradle",
            "sdk57/android/settings.gradle",
        ] {
            file(p);
        }
        let made = [
            "x/1/a.o",
            "android/.gradle/a",
            "android/app/build/out.apk",
            "android/app/.cxx/a.o",
            "node_modules/a/android/build/a.aar",
            "sdk57/android/app/build/b.apk",
        ];
        for p in made {
            file(p);
        }
        std::fs::write(root.join(BUILDING), "").unwrap();
        assert_eq!(tidy(root), 0, "never during a build");
        std::fs::remove_file(root.join(BUILDING)).unwrap();
        // counted once, and again after a clean-up or a build
        let all = bytes(root);
        file("node_modules/a/one-more.js");
        assert_eq!(bytes(root), all);
        std::fs::remove_file(root.join("node_modules/a/one-more.js")).unwrap();
        assert_eq!(tidy(root), 60);
        assert_eq!(bytes(root), all - 60);
        std::thread::sleep(Duration::from_millis(20));
        std::fs::write(root.join("mate.json"), "12345678901").unwrap();
        assert!(bytes(root) > all - 60, "a build makes the number old");
        for p in made {
            assert!(!root.join(p).exists(), "{p}");
        }
        for p in [
            "mate.apk",
            "node_modules/a/build/index.js",
            "android/app/src/Main.kt",
        ] {
            assert!(root.join(p).is_file(), "{p}");
        }
    }
}
