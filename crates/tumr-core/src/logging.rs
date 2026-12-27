//! Logging for the Runtime Core.
//!
//! - Always writes to `logs/core.log.<date>` (daily rotation, 14 files kept).
//! - In foreground mode also writes to stderr.
//! - Level from `TUMR_LOG` (e.g. `debug`, `tumr_core=trace`), default `info`.

use std::io;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;
use tracing_subscriber::{fmt, EnvFilter, Layer};

use crate::paths::CorePaths;

/// Environment variable with the log filter.
pub const LOG_ENV: &str = "TUMR_LOG";

/// Number of daily log files kept.
pub const KEEP_LOG_FILES: usize = 14;

/// OPT-123: the logs of Gradle, Metro, Flutter and web servers carry the run in their name, so each
/// run leaves its own. They go after as many days as the Core keeps its own; those of the last run
/// stay, and so does everything TUMR overwrites (emulators, updates). Returns how many went.
#[must_use]
pub fn prune_tool_logs(dir: &std::path::Path, now: std::time::SystemTime) -> usize {
    let run_of = |name: &str| {
        let at = name.find("-run-").or_else(|| name.find("-build-"))?;
        let name = name.strip_suffix(".log")?;
        Some(name[at..].to_string())
    };
    let mut logs: Vec<(std::path::PathBuf, String, std::time::SystemTime)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let run = run_of(e.file_name().to_str()?)?;
            Some((e.path(), run, e.metadata().ok()?.modified().ok()?))
        })
        .collect();
    logs.sort_by_key(|(_, _, at)| std::cmp::Reverse(*at));
    let last = logs.first().map(|(_, run, _)| run.clone());
    let days = std::time::Duration::from_secs(KEEP_LOG_FILES as u64 * 86_400);
    logs.iter()
        .filter(|(_, run, at)| {
            Some(run) != last.as_ref() && now.duration_since(*at).is_ok_and(|age| age > days)
        })
        .filter(|(path, ..)| std::fs::remove_file(path).is_ok())
        .count()
}

/// Keeps the background log writer alive; flushes on drop.
#[derive(Debug)]
pub struct LogGuard {
    _file: WorkerGuard,
}

/// Installs the global logger. Call once per process.
/// `default_filter` comes from `config.toml` (`[core] log`); `TUMR_LOG` overrides it.
pub fn init(paths: &CorePaths, foreground: bool, default_filter: &str) -> io::Result<LogGuard> {
    paths.ensure_dirs()?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("core")
        .filename_suffix("log")
        .max_log_files(KEEP_LOG_FILES)
        .build(paths.logs_dir())
        .map_err(io::Error::other)?;
    let (file_writer, guard) = tracing_appender::non_blocking(appender);

    let filter = || {
        EnvFilter::try_from_env(LOG_ENV)
            .or_else(|_| EnvFilter::try_new(default_filter))
            .unwrap_or_else(|_| EnvFilter::new("info"))
    };
    let file_layer = fmt::layer()
        .with_writer(file_writer)
        .with_ansi(false)
        .with_filter(filter());
    let stderr_layer =
        foreground.then(|| fmt::layer().with_writer(io::stderr).with_filter(filter()));

    tracing_subscriber::registry()
        .with(file_layer)
        .with(stderr_layer)
        .try_init()
        .map_err(io::Error::other)?;
    Ok(LogGuard { _file: guard })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_logs_go_after_two_weeks_but_not_those_of_the_last_run() {
        let tmp = crate::test_support::TempRoot::new("tool-logs");
        let dir = tmp.path().join("logs");
        std::fs::create_dir_all(&dir).unwrap();
        let now = std::time::SystemTime::now();
        let make = |name: &str, days: u64| {
            let p = dir.join(name);
            std::fs::write(&p, "x").unwrap();
            let f = std::fs::OpenOptions::new().write(true).open(&p).unwrap();
            f.set_modified(now - std::time::Duration::from_secs(days * 86_400))
                .unwrap();
        };
        for (name, days) in [
            ("gradle-run-s-aaa-0.log", 30),
            ("gradle-build-bbb.log", 30),
            ("metro-run-s-ccc-0.log", 20),
            ("gradle-warm-run-s-ccc-0.log", 21),
            ("emulator-tumr_standard_api36.log", 90),
            ("update.log", 90),
            ("no-icon.init.gradle", 90),
        ] {
            make(name, days);
        }
        assert_eq!(prune_tool_logs(&dir, now), 2, "the last run is ccc");
        make("web-run-s-ddd-0.log", 3);
        assert_eq!(prune_tool_logs(&dir, now), 2, "now it is ddd");
        assert_eq!(prune_tool_logs(&dir, now), 0);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
    }
}
