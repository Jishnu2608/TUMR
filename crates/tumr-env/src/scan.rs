//! Orchestrates a full environment scan (ENV-006).

use std::path::PathBuf;
use std::time::Instant;

use crate::context::ScanContext;
use crate::model::EnvReport;
use crate::recipe::{child_env, IsolationDirs, Selection};

/// Runs every probe. Independent probes run in parallel; total time is bounded by the
/// per-tool timeouts. Read-only: nothing is installed or changed (except creating the managed
/// isolation folders used as the tools' home/temp).
#[must_use]
pub fn scan(ctx: &ScanContext) -> EnvReport {
    let started = Instant::now();
    if ctx.run_checks {
        let _ = IsolationDirs::under(&ctx.managed_root).create();
    }
    // Functional checks run with the isolated environment, never polluting the user's profile.
    let env = child_env(ctx, &Selection::default());

    // OPT-106: the folders first (that is quick), then every check at the same time; at most four
    // tools run at once (`runner::run`)
    let roots = crate::android::roots(ctx);
    let sdk_folders: Vec<PathBuf> = roots.iter().map(|(r, _)| r.clone()).collect();
    let studio_home = crate::tools::studio_home(ctx);
    let probe = |name: &str, begun: Instant| {
        let ms = u64::try_from(begun.elapsed().as_millis()).unwrap_or(u64::MAX);
        (name.to_string(), ms)
    };
    let (sdks, tools, conflicts, jdks, host) = std::thread::scope(|s| {
        let sdks = s.spawn(|| {
            let t = Instant::now();
            (
                crate::android::detect(ctx, &roots, &env),
                probe("android sdk", t),
            )
        });
        let tools = s.spawn(|| {
            let t = Instant::now();
            (
                crate::tools::detect(ctx, &sdk_folders, &env),
                probe("tools", t),
            )
        });
        let conflicts = s.spawn(|| {
            let t = Instant::now();
            (crate::conflicts::detect(ctx), probe("conflicts", t))
        });
        let jdks = s.spawn(|| {
            let t = Instant::now();
            (
                crate::jdk::detect(ctx, studio_home.as_deref()),
                probe("jdk", t),
            )
        });
        let t = Instant::now();
        let accel = crate::android::accel_check(ctx, &roots, &env);
        let host = (crate::host::probe(ctx, accel), probe("host", t));
        (
            sdks.join().unwrap_or_default(),
            tools.join().unwrap_or_default(),
            conflicts.join().unwrap_or_default(),
            jdks.join().unwrap_or_default(),
            host,
        )
    });
    let probes = vec![sdks.1, tools.1, conflicts.1, jdks.1, host.1];
    let (sdks, tools, conflicts, jdks, host) = (sdks.0, tools.0, conflicts.0, jdks.0, host.0);

    let mut report = EnvReport {
        tumr: env!("CARGO_PKG_VERSION").into(),
        scanned_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        duration_ms: 0,
        probes,
        host,
        jdks,
        android_sdks: sdks,
        tools,
        conflicts,
        readiness: Vec::new(),
        capabilities: crate::capabilities::Capabilities::default(),
    };
    report.readiness = crate::readiness::evaluate(&report);
    report.capabilities =
        crate::capabilities::evaluate(&report.host, &crate::capabilities::Probed::system());
    report.duration_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
    report
}

/// Convenience for callers: scan the real machine with this managed root.
#[must_use]
pub fn scan_system(managed_root: PathBuf) -> EnvReport {
    scan(&ScanContext::from_system(managed_root))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real scan of this machine: structure and plausibility only (machines differ).
    #[test]
    fn real_scan_completes_quickly_and_is_serialisable() {
        let root = std::env::temp_dir().join(format!("tumr-scan-{}", std::process::id()));
        let report = scan_system(root.clone());
        assert!(report.host.windows_build > 10_000);
        assert_eq!(report.readiness.len(), 5);
        assert!(
            report.duration_ms < 60_000,
            "scan took {} ms",
            report.duration_ms
        );
        let json = serde_json::to_string(&report).unwrap();
        let back: EnvReport = serde_json::from_str(&json).unwrap();
        assert_eq!(back, report);
        eprintln!(
            "scan: {} ms, jdks {}, sdks {}, tools {:?}, conflicts {}",
            report.duration_ms,
            report.jdks.len(),
            report.android_sdks.len(),
            report
                .tools
                .iter()
                .map(|t| format!("{} {:?}", t.name, t.version))
                .collect::<Vec<_>>(),
            report.conflicts.len()
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
