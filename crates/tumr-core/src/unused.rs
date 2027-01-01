//! TB-124: an emulator that nobody uses is saved and ended after ten minutes (owner, 2026-12-29).
//!
//! Closing TUMR's window ends nothing on purpose: builds and agents go on. So this thread looks
//! whether anybody still uses an emulator: a phone window is open, something is built or tested, a
//! project file was saved, or somebody asked TUMR for more than its state. The project's folder
//! stays watched: the next save starts the emulator and the project again. Phones are never
//! touched.

use std::sync::atomic::Ordering;
use std::sync::PoisonError;
use std::time::{Duration, Instant};

use tumr_api::methods;

use crate::api_server::ApiState;

const UNUSED: Duration = Duration::from_secs(10 * 60);
const EVERY: Duration = Duration::from_secs(10);

/// `TUMR_PRETEND_UNUSED=<seconds>`: a shorter time, to test it.
fn limit() -> Duration {
    std::env::var("TUMR_PRETEND_UNUSED")
        .ok()
        .and_then(|v| v.parse().ok())
        .map_or(UNUSED, Duration::from_secs)
}

/// What windows, the VS Code extension and `tumr status` ask again and again by themselves. It
/// says nothing about whether somebody uses an emulator. Everything else counts as use.
fn only_looks(method: &str) -> bool {
    matches!(
        method,
        methods::PING
            | methods::INFO
            | methods::AUTH_LOGIN
            | methods::HOME_SUMMARY
            | methods::HOME_ICON
            | methods::APPROVALS_LIST
            | methods::SESSION_STATUS
            | methods::PROJECT_STATUS
            | methods::PREVIEW_STATUS
            | methods::DIAGNOSTICS_LIST
            | methods::LOGS_TAIL
            | methods::DEVICE_LIST
            | methods::DEVICE_LOGS
            | methods::DEVICE_PROFILES
            | methods::DEVICE_AUTH_STATE
            | methods::DEVICE_POSTURE
            | methods::MATE_STATUS
            | methods::MATE_RELEASE
            | methods::MATE_UPDATES
            | methods::MATE_LIST
            | methods::MATE_WIFI
            | methods::SETTINGS_RUN_ON
    )
}

/// A request came in.
pub fn asked(state: &ApiState, method: &str) {
    if !only_looks(method) {
        touch(state);
    }
}

fn touch(state: &ApiState) {
    *state
        .last_use
        .lock()
        .unwrap_or_else(PoisonError::into_inner) = Instant::now();
}

/// Something goes on that needs an emulator, or somebody watches one.
fn busy(state: &ApiState) -> bool {
    let works = state
        .operations
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .current
        .is_some();
    works
        || crate::load::tool_works(state)
        || state.session_busy.load(Ordering::SeqCst)
        || state.watch_busy.load(Ordering::SeqCst)
        || !state
            .booting
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_empty()
        || state.preview.get().is_some_and(|p| p.clients() > 0)
}

pub fn start(state: &ApiState) {
    let Some(weak) = state.self_ref.get().cloned() else {
        return;
    };
    let limit = limit();
    let _ = std::thread::Builder::new()
        .name("tumr-unused".into())
        .spawn(move || {
            let mut saves = 0;
            loop {
                std::thread::sleep(EVERY.min(limit));
                let Some(state) = weak.upgrade() else { return };
                let now = state.saves.load(Ordering::SeqCst);
                if now != saves || busy(&state) {
                    saves = now;
                    touch(&state);
                    continue;
                }
                let since = state
                    .last_use
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .elapsed();
                if since >= limit {
                    end(&state, since);
                }
            }
        });
}

fn end(state: &ApiState, since: Duration) {
    // held until the emulator is saved: a run that begins now waits for it instead of losing it
    let Ok(_turn) = state.run_turn.try_lock() else {
        return;
    };
    let names: Vec<String> = state
        .emulators
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .keys()
        .cloned()
        .collect();
    if names.is_empty() {
        return;
    }
    tracing::info!(emulators = ?names, minutes = since.as_secs() / 60, "nobody uses the emulator: saved and ended");
    let session = crate::session_api::current(state).filter(|s| s.state.is_active());
    if let Some(s) = session.filter(|s| !s.is_phone()) {
        let again = crate::run_api::to_run_again(state, &s.profile);
        let why = "nobody used the emulator for a while; the next save or run starts it again";
        if let Err(e) = crate::session_api::end(state, why) {
            tracing::warn!(error = %e.message, "ending the unused session");
        }
        if let Some(r) = again {
            crate::run_api::start_retry(state, r);
        }
    }
    for name in names {
        crate::device_api::stop_avd_background(state, &name);
    }
    touch(state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_is_no_use_but_everything_else_is() {
        for m in [
            methods::PROJECT_STATUS,
            methods::HOME_SUMMARY,
            methods::DIAGNOSTICS_LIST,
            methods::DEVICE_LIST,
        ] {
            assert!(only_looks(m), "{m}");
        }
        for m in [
            methods::PROJECT_RUN,
            methods::DEVICE_SCREENSHOT,
            methods::DEVICE_INPUT,
            methods::DEVICE_BOOT,
            methods::PREVIEW_OPEN,
            methods::RUNTIME_DIGEST,
            "a.method.of.later",
        ] {
            assert!(!only_looks(m), "{m}");
        }
    }
}
