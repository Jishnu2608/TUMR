//! Lifecycle of the Runtime Core process.
//!
//! `run` takes the single-instance lock, opens the local API pipe, reports the start, waits
//! until a shutdown is requested (OS signal or `core.shutdown` over the API), then shuts
//! down cleanly. Sessions and the process supervisor join this loop in later tasks.

use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use crate::api_server::{self, ApiState};
use crate::auth::AuthStore;
use crate::instance::{InstanceLock, LockError};
use crate::paths::CorePaths;

/// Result of a Core run.
#[derive(Debug, PartialEq, Eq)]
pub enum RunOutcome {
    /// Ran and shut down cleanly.
    Stopped,
    /// Did not start because another Core is running.
    AlreadyRunning { pid: Option<u32> },
}

/// The toolchains folder from `config.toml` (`[storage] toolchains_dir`), created owner-only
/// when it is a separate folder (a new folder at a drive root would otherwise inherit
/// "Authenticated Users: Modify", letting other accounts replace tools the product runs).
fn toolchains_folder(home: &std::path::Path) -> std::path::PathBuf {
    let config = tumr_storage::config::Config::load_in(home).unwrap_or_default();
    let dir = match config.toolchains_root(home) {
        Ok(d) => d,
        Err(e) => {
            tracing::error!(error = %e, "invalid toolchains_dir; using the home folder");
            home.to_path_buf()
        }
    };
    if dir != home {
        match tumr_platform::secure_file::create_private_dir(&dir) {
            Ok(true) => {
                tracing::info!(path = %dir.display(), "toolchains folder created (owner-only)");
            }
            Ok(false) => {}
            Err(e) => {
                tracing::error!(error = %e, path = %dir.display(), "cannot create the toolchains folder");
            }
        }
    }
    if let Some(pkg) = tumr_platform::os::package_full_name() {
        let appdata = [
            tumr_platform::folders::local_app_data(),
            tumr_platform::folders::roaming_app_data(),
        ];
        if [home, dir.as_path()]
            .iter()
            .any(|p| appdata.iter().flatten().any(|a| p.starts_with(a)))
        {
            tracing::warn!(package = %pkg, "data folder is inside AppData while running in a packaged app: Windows redirects writes (CORE-007)");
        }
    }
    dir
}

/// STOR-001: audit entries and environment scans older than `[storage] retention_days` go at
/// start-up.
fn prune_old_records(db: &tumr_storage::Db, paths: &CorePaths) {
    // USB-401 / USB-D6: retained device logs: two runs per device, 7 days, the storage cap
    let cap = tumr_storage::config::Config::load_in(paths.root())
        .unwrap_or_default()
        .storage
        .device_logs_cap();
    let removed = crate::device_logs::prune(
        &crate::device_logs::root(paths.root()),
        &[],
        crate::device_logs::KEEP_RUNS,
        crate::device_logs::MAX_AGE,
        cap,
        std::time::SystemTime::now(),
    );
    if !removed.is_empty() {
        tracing::info!(
            files = removed.len(),
            "device logs: retention removed old runs at start"
        );
    }
    let tool_logs =
        crate::logging::prune_tool_logs(&paths.logs_dir(), std::time::SystemTime::now());
    if tool_logs > 0 {
        tracing::info!(files = tool_logs, "tool logs of old runs deleted");
    }
    let retention = tumr_storage::config::Config::load_in(paths.root())
        .unwrap_or_default()
        .storage
        .retention();
    match db.prune(retention, tumr_installer::now_unix()) {
        Ok((0, 0)) => {}
        Ok((audit, scans)) => {
            tracing::info!(
                audit,
                scans,
                days = retention,
                "pruned old audit entries and scans"
            );
        }
        Err(e) => tracing::warn!(error = %e, "pruning old records failed"),
    }
}

/// Runs the Core until `shutdown` completes.
#[allow(clippy::too_many_lines)] // one step after the other
pub async fn run<F>(paths: &CorePaths, shutdown: F) -> Result<RunOutcome, LockError>
where
    F: Future<Output = ()>,
{
    let lock = match InstanceLock::acquire(paths) {
        Ok(lock) => lock,
        Err(LockError::AlreadyRunning { pid }) => {
            tracing::warn!(?pid, "another Runtime Core is already running; exiting");
            return Ok(RunOutcome::AlreadyRunning { pid });
        }
        Err(e) => return Err(e),
    };

    // Fresh admin token for first-party clients (CLI, desktop), readable only by this user.
    // Written before the pipe exists, so any client that can connect can also find the token.
    let admin_token = crate::auth::generate_token()?;
    crate::auth::write_secret(&paths.admin_token_file(), admin_token.as_bytes())?;
    let auth = AuthStore::load(&paths.clients_file(), &admin_token)?;
    let db = tumr_storage::Db::open_in(paths.root()).map_err(|e| {
        tracing::error!(error = %e, "cannot open the database");
        let _ = std::fs::remove_file(paths.admin_token_file());
        std::io::Error::other(e.to_string())
    })?;
    tracing::info!(schema = db.schema_version().unwrap_or(0), path = %db.path().display(), "database ready");
    prune_old_records(&db, paths);

    // Open the API before announcing the start, so a squatted or broken pipe fails early.
    let pipe_name = paths.pipe_name()?;
    let first = tumr_platform::secure_pipe::create_user_only_server(&pipe_name, true).map_err(|e| {
        tracing::error!(error = %e, pipe = %pipe_name, "cannot open the API pipe (name in use by another program?)");
        let _ = std::fs::remove_file(paths.admin_token_file());
        e
    })?;
    let toolchains = toolchains_folder(paths.root());
    // RENAME-001: devices made before the rename keep their data under the new names
    let avd_home = tumr_env::recipe::IsolationDirs::under(&toolchains).avd_home;
    for name in tumr_device::avd::migrate_legacy(&avd_home) {
        tracing::info!(avd = %name, "renamed an emulator made before the rename");
    }
    let mut api_state = ApiState::with_toolchains(paths.root().to_path_buf(), toolchains, auth, db);
    // DEV-007: our own adb server port (configured one, or the next free; never 5037).
    let wanted = tumr_storage::config::Config::load_in(paths.root())
        .unwrap_or_default()
        .device
        .adb_port;
    api_state.adb_port = tumr_device::server::choose_port(wanted).unwrap_or_else(|e| {
        tracing::error!(error = %e, "no port for the adb server; using the default");
        tumr_device::server::DEFAULT_PORT
    });
    tracing::info!(port = api_state.adb_port, "adb server port (private)");
    let state = Arc::new(api_state);
    let _ = state.self_ref.set(Arc::downgrade(&state));
    crate::wifi_api::start(&state);
    crate::mate_space::start_idle_watch(&state);
    crate::mate_tap::start(&state);
    crate::load::start(&state);
    // Sessions whose emulators ended with the previous Core (step 2.6).
    crate::session_api::recover(&state);
    // DEC-022: the last run's problems and log lines, as the previous Core left them
    crate::diag_api::keep_across_restarts(&state);
    // INS-003: finish or roll back installs a crash interrupted, before any new one starts.
    match tumr_installer::txn::recover(
        &tumr_installer::layout::Layout::new(&state.toolchains),
        &state.db,
    ) {
        Ok(r) if r.completed.is_empty() && r.rolled_back.is_empty() => {}
        Ok(r) => {
            tracing::warn!(completed = ?r.completed, rolled_back = ?r.rolled_back, "recovered interrupted installs");
        }
        Err(e) => tracing::error!(error = %e, "install recovery failed"),
    }
    let (stop_tx, stop_rx) = tokio::sync::watch::channel(false);
    let server = tokio::spawn(api_server::serve(
        pipe_name.clone(),
        first,
        state.clone(),
        stop_rx,
    ));

    let started = Instant::now();
    tracing::info!(
        version = crate::VERSION,
        pid = std::process::id(),
        root = %paths.root().display(),
        pipe = %pipe_name,
        "Runtime Core started"
    );

    tokio::select! {
        () = shutdown => {}
        () = state.shutdown_requested.notified() => {}
    }

    tracing::info!(
        uptime_s = started.elapsed().as_secs(),
        "shutdown requested; stopping"
    );
    // TB-143: a start that is under way ends here instead of beginning again
    state.supervisor.close();
    let _ = stop_tx.send(true);
    let _ = server.await;
    // The active session ends with the Core; then its emulators and every supervised process.
    crate::session_api::settle_on_shutdown(&state);
    crate::device_api::stop_all(&state);
    state.supervisor.shutdown();
    // Stop our adb server (only ours: never the one on 5037).
    let tracker = state
        .adb
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .take();
    if let Some(t) = tracker {
        t.shutdown();
        tracing::info!(port = t.port(), "adb server stopped");
    }
    let _ = std::fs::remove_file(paths.admin_token_file());
    drop(lock);
    tracing::info!("Runtime Core stopped");
    Ok(RunOutcome::Stopped)
}

/// Completes when the process receives Ctrl+C / Ctrl+Break / console close.
pub async fn os_shutdown_signal() {
    #[cfg(windows)]
    {
        use tokio::signal::windows;
        let (Ok(mut c), Ok(mut brk), Ok(mut close)) = (
            windows::ctrl_c(),
            windows::ctrl_break(),
            windows::ctrl_close(),
        ) else {
            tracing::error!("cannot install console signal handlers; falling back to ctrl_c");
            let _ = tokio::signal::ctrl_c().await;
            return;
        };
        tokio::select! {
            _ = c.recv() => tracing::info!("Ctrl+C received"),
            _ = brk.recv() => tracing::info!("Ctrl+Break received"),
            _ = close.recv() => tracing::info!("console close received"),
        }
    }
    #[cfg(not(windows))]
    {
        let _ = tokio::signal::ctrl_c().await;
        tracing::info!("Ctrl+C received");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instance::read_pid;
    use crate::test_support::TempRoot;

    #[tokio::test]
    async fn run_stops_cleanly_and_removes_pid_file() {
        let tmp = TempRoot::new("run-stop");
        let paths = CorePaths::with_root(tmp.path());
        let outcome = run(&paths, async {}).await.unwrap();
        assert_eq!(outcome, RunOutcome::Stopped);
        assert_eq!(read_pid(&paths), None);
    }

    #[tokio::test]
    async fn second_run_reports_already_running() {
        let tmp = TempRoot::new("run-twice");
        let paths = CorePaths::with_root(tmp.path());
        let (tx, rx) = tokio::sync::oneshot::channel::<()>();
        let p1 = paths.clone();
        let first = tokio::spawn(async move {
            run(&p1, async {
                let _ = rx.await;
            })
            .await
        });
        // wait until the first instance holds the lock
        for _ in 0..100 {
            if read_pid(&paths).is_some() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
        let second = run(&paths, async {}).await.unwrap();
        assert_eq!(
            second,
            RunOutcome::AlreadyRunning {
                pid: Some(std::process::id())
            }
        );
        tx.send(()).unwrap();
        assert_eq!(first.await.unwrap().unwrap(), RunOutcome::Stopped);
    }
}
