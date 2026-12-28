//! OPT-141: a memory limit for TUMR's own builds that fits the PC (DEC-057).
//!
//! Projects ask Gradle and Kotlin for 2 GB (React Native) to 8 GB each (Flutter's template). On a
//! PC below 28 GB TUMR's builds get a smaller limit through `GRADLE_OPTS`, which wins over the
//! project's file; the file itself is never changed. The limit depends on the PC and the project
//! only, never on the memory that is free: another limit makes Gradle start one more Java program.
//! When a build runs out of it, the project gets its own value back, for good
//! ([`own_value_instead`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use tumr_device::pc::Pc;

use crate::{AdapterContext, Event, Phase, Sink};

const GRADLE: &str = "org.gradle.jvmargs";
const KOTLIN: &str = "kotlin.daemon.jvmargs";
/// Classes need far less than Flutter's 4 GB; a limit below this one breaks large builds.
const CLASSES_MB: u64 = 1024;

/// The heap for Gradle and for Kotlin on this PC, in MB; `None`: what the project says.
fn limit_mb(pc: Pc) -> Option<u64> {
    match pc.memory >> 30 {
        0 if pc.memory == 0 => None, // not known
        0..12 => Some(1024),
        12..20 => Some(1536),
        20..28 => Some(2048),
        _ => None,
    }
}

/// `2048m`, `8G`, `1048576k` in MB.
fn mb(v: &str) -> Option<u64> {
    let v = v.trim();
    let digits = v.trim_end_matches(|c: char| c.is_ascii_alphabetic());
    let n: u64 = digits.parse().ok()?;
    Some(match v[digits.len()..].to_ascii_lowercase().as_str() {
        "g" => n << 10,
        "m" => n,
        "k" => n >> 10,
        "" => n >> 20,
        _ => return None,
    })
}

/// The heap a line of JVM options asks for, in MB.
fn heap_of(args: &str) -> Option<u64> {
    args.split_whitespace()
        .filter_map(|a| a.strip_prefix("-Xmx"))
        .next_back()
        .and_then(mb)
}

/// The same options with a heap of at most `limit`; `None` when they ask for no more than that.
fn smaller(args: &str, limit: u64) -> Option<String> {
    if heap_of(args)? <= limit || args.contains(['"', '%']) {
        return None; // quotes and % do not survive the batch file
    }
    let part = |a: &str| {
        if a.starts_with("-Xmx") {
            return format!("-Xmx{limit}m");
        }
        if a.strip_prefix("-Xms")
            .and_then(mb)
            .is_some_and(|v| v > limit)
        {
            return format!("-Xms{limit}m");
        }
        match a.strip_prefix("-XX:MaxMetaspaceSize=").and_then(mb) {
            Some(v) if v > CLASSES_MB => format!("-XX:MaxMetaspaceSize={CLASSES_MB}m"),
            _ => a.to_string(),
        }
    };
    Some(
        args.split_whitespace()
            .map(part)
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// A value of a `gradle.properties` text (`key=value` or `key: value`, the last one counts).
fn property(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.trim().split_once(['=', ':']))
        .filter(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().to_string())
        .next_back()
}

/// What Gradle would take: the user's own file wins over the project's.
fn asked(env: &HashMap<String, String>, gradle_root: &Path, key: &str) -> Option<String> {
    let user = env
        .get("GRADLE_USER_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("GRADLE_USER_HOME").map(PathBuf::from))
        .or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".gradle")));
    user.into_iter()
        .chain([gradle_root.to_path_buf()])
        .filter_map(|d| std::fs::read_to_string(d.join("gradle.properties")).ok())
        .find_map(|t| property(&t, key))
}

/// The options that replace the project's: (system property, value).
fn replaced(
    env: &HashMap<String, String>,
    gradle_root: &Path,
    limit: u64,
) -> Vec<(String, String)> {
    // the user's own GRADLE_OPTS say it already
    if env.get("GRADLE_OPTS").is_some_and(|o| o.contains(GRADLE)) {
        return Vec::new();
    }
    // Kotlin takes Gradle's options unless it has its own
    [
        (GRADLE, GRADLE.to_string()),
        (KOTLIN, format!("org.gradle.project.{KOTLIN}")),
    ]
    .into_iter()
    .filter_map(|(key, name)| Some((name, smaller(&asked(env, gradle_root, key)?, limit)?)))
    .collect()
}

/// The projects that run with their own value, one folder a line. The user may remove a line.
fn own_file(log_dir: &Path) -> PathBuf {
    log_dir
        .parent()
        .unwrap_or(log_dir)
        .join("full-memory-projects.txt")
}

/// One spelling for a folder, also through TUMR's short link to it.
fn key_of(gradle_root: &Path) -> String {
    let real = std::fs::canonicalize(gradle_root).unwrap_or_else(|_| gradle_root.into());
    real.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .to_lowercase()
}

fn has_own(log_dir: &Path, gradle_root: &Path) -> bool {
    let key = key_of(gradle_root);
    std::fs::read_to_string(own_file(log_dir))
        .is_ok_and(|t| t.lines().any(|l| l.trim().to_lowercase() == key))
}

#[allow(clippy::implicit_hasher)] // the type of every spec's environment
/// Puts the limit into a build's environment. `gradle_root`: the folder with `gradlew.bat`.
pub fn fit(env: &mut HashMap<String, String>, gradle_root: &Path, log_dir: &Path) {
    let Some(limit) = limit_mb(Pc::here()).filter(|_| !has_own(log_dir, gradle_root)) else {
        return;
    };
    let ours = replaced(env, gradle_root, limit)
        .iter()
        .map(|(k, v)| format!("\"-D{k}={v}\""))
        .collect::<Vec<_>>()
        .join(" ");
    if !ours.is_empty() {
        let opts = env.entry("GRADLE_OPTS".into()).or_default();
        *opts = format!("{ours} {opts}").trim_end().to_string();
    }
}

/// Java, Gradle or Kotlin says that its memory was used up.
#[must_use]
pub fn out_of_memory(log: &str) -> bool {
    [
        "java.lang.OutOfMemoryError",
        "Java heap space",
        "GC overhead limit exceeded",
        "JVM heap space is exhausted",
        "JVM garbage collector is thrashing",
        "Not enough memory to run compilation",
    ]
    .iter()
    .any(|w| log.contains(w))
        || no_reason(log)
}

/// Gradle's explanation ends at "A failure occurred while executing <class>": the error behind it
/// has no text. Found with TUMR Mate in 1 GB: Java's memory was used up while the APK was packed.
fn no_reason(log: &str) -> bool {
    log.split("* What went wrong:")
        .skip(1)
        .filter_map(|part| part.split("* Try:").next())
        .filter_map(|part| part.lines().rfind(|l| !l.trim().is_empty()))
        .any(|last| {
            last.trim_start()
                .starts_with("> A failure occurred while executing ")
        })
}

/// After a failed build: when TUMR's limit was the reason and the PC has room for the project's
/// own value now, that value counts for this project from now on. True: build once more.
#[must_use]
pub fn own_value_instead(ctx: &AdapterContext, gradle_root: &Path, log: &str, sink: &Sink) -> bool {
    if !out_of_memory(log) || has_own(&ctx.log_dir, gradle_root) {
        return false;
    }
    let limit = limit_mb(Pc::here());
    if limit.is_none_or(|l| replaced(&ctx.env, gradle_root, l).is_empty()) {
        return false; // the project's own value was not enough
    }
    let needs = asked(&ctx.env, gradle_root, GRADLE)
        .and_then(|a| heap_of(&a))
        .unwrap_or(0);
    // Java takes its heap bit by bit; 4 GB free are enough to begin with a very large one
    if tumr_device::pc::free_memory() >> 20 < needs.min(4096) {
        return false;
    }
    let file = own_file(&ctx.log_dir);
    let mut list = std::fs::read_to_string(&file).unwrap_or_default();
    list.push_str(&key_of(gradle_root));
    list.push('\n');
    if std::fs::write(&file, list).is_err() {
        return false;
    }
    sink(Event::Phase {
        phase: Phase::Building,
        message: format!(
            "this project needs more memory than TUMR gave its build; building again with the project's own value, from now on always (the list is in {})",
            file.display()
        ),
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLUTTER: &str = "-Xmx8G -XX:MaxMetaspaceSize=4G -XX:ReservedCodeCacheSize=512m -XX:+HeapDumpOnOutOfMemoryError";

    #[test]
    fn the_limit_fits_the_pc() {
        let l = |gb: u64| {
            limit_mb(Pc {
                cores: 8,
                memory: gb << 30,
            })
        };
        assert_eq!([l(7), l(15), l(23)], [Some(1024), Some(1536), Some(2048)]);
        assert_eq!([l(31), l(28), l(0)], [None; 3], "32 GB, and not known");
    }

    #[test]
    fn only_the_memory_of_the_options_changes() {
        assert_eq!(
            smaller(FLUTTER, 1536).unwrap(),
            "-Xmx1536m -XX:MaxMetaspaceSize=1024m -XX:ReservedCodeCacheSize=512m -XX:+HeapDumpOnOutOfMemoryError"
        );
        assert_eq!(
            smaller("-Xmx1g -Dfile.encoding=UTF-8", 1536),
            None,
            "asks for less"
        );
        assert_eq!(
            smaller("-Dfile.encoding=UTF-8", 1024),
            None,
            "Gradle's own 512 MB"
        );
        assert_eq!(smaller("-Xmx4g \"-Da=b c\"", 1024), None);
        assert_eq!(
            [mb("8G"), mb("2048m"), mb("1048576k"), mb("x")],
            [Some(8192), Some(2048), Some(1024), None]
        );
    }

    #[test]
    fn a_project_gets_the_limit_and_its_own_value_back() {
        let t = tumr_platform::test_dirs::fresh("heap");
        let (project, logs) = (t.join("android"), t.join("data/logs"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(
            project.join("gradle.properties"),
            format!("# -Xmx\norg.gradle.jvmargs={FLUTTER}\nkotlin.daemon.jvmargs=-Xmx3g\n"),
        )
        .unwrap();
        let home = t.display().to_string();
        let mut env = HashMap::from([("GRADLE_USER_HOME".to_string(), home)]);
        let got = replaced(&env, &project, 1024);
        assert_eq!(got[0].0, "org.gradle.jvmargs");
        assert_eq!(
            got[1],
            (
                "org.gradle.project.kotlin.daemon.jvmargs".into(),
                "-Xmx1024m".into()
            )
        );
        env.insert("GRADLE_OPTS".into(), "-Dorg.gradle.jvmargs=-Xmx3g".into());
        assert!(replaced(&env, &project, 1024).is_empty(), "the user's own");
        assert!(!has_own(&logs, &project));
        std::fs::write(own_file(&logs), format!("{}\n", key_of(&project))).unwrap();
        assert!(has_own(&logs, &project));
    }

    #[test]
    fn used_up_memory_is_told_from_other_failures() {
        let wrong = "* What went wrong:\nExecution failed for task ':app:packageDebug'.\n> A failure occurred while executing com.android.Splitter\n";
        assert!(out_of_memory(&format!(
            "{wrong}\n* Try:\n> Run with --stacktrace"
        )));
        assert!(!out_of_memory(&format!(
            "{wrong}   > 3 issues were found when checking AAR metadata\n\n* Try:\n"
        )));
        assert!(
            out_of_memory("> Java heap space")
                && !out_of_memory("e: Main.kt:3:5 Unresolved reference")
        );
    }
}
