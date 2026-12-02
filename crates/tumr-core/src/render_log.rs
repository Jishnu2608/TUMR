//! HW-09: the last render checks — emulator starts (with their GPU mode and screen check), app
//! drawing checks, automatic restarts and switches to software graphics — for `tumr doctor` and
//! bug reports. Kept in `<home>/render-checks.json` (last [`KEEP`]), so they survive a Core
//! restart or crash. No paths, user names or app content: only modes, results and TUMR's own
//! messages.

use std::path::Path;

use crate::api_server::ApiState;

/// Entries kept.
pub const KEEP: usize = 20;

/// File in the home folder.
pub const FILE: &str = "render-checks.json";

fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Reads the stored checks, oldest first (empty when none or unreadable).
#[must_use]
pub fn read(home: &Path) -> Vec<tumr_env::capabilities::RenderCheck> {
    std::fs::read_to_string(home.join(FILE))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Appends one check (best effort; a failed write only loses history).
pub fn record(state: &ApiState, what: &str, gpu: Option<&str>, ok: bool, detail: &str) {
    let _guard = state
        .render_log_lock
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut v = read(&state.data_root);
    v.push(tumr_env::capabilities::RenderCheck {
        at_unix: now_unix(),
        what: what.into(),
        gpu: gpu.map(str::to_string),
        ok,
        detail: detail.chars().take(300).collect(),
    });
    let skip = v.len().saturating_sub(KEEP);
    v.drain(..skip);
    match serde_json::to_vec_pretty(&v) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(state.data_root.join(FILE), bytes) {
                tracing::warn!(error = %e, "could not record the render check");
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not record the render check"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_last_twenty() {
        let tmp = crate::test_support::TempRoot::new("render-log");
        let auth =
            crate::auth::AuthStore::load(&tmp.path().join("clients.json"), "tumr_admin").unwrap();
        let db = tumr_storage::Db::open_in(tmp.path()).unwrap();
        let state = ApiState::new(tmp.path().to_path_buf(), auth, db);
        let dir = tmp.path().to_path_buf();
        for i in 0..25 {
            record(
                &state,
                "boot",
                Some("host"),
                i % 2 == 0,
                &format!("check {i}"),
            );
        }
        let v = read(&state.data_root);
        assert_eq!(v.len(), KEEP);
        assert_eq!(v[0].detail, "check 5");
        assert_eq!(v[KEEP - 1].detail, "check 24");
        assert_eq!(read(&dir.join("nowhere")).len(), 0);
    }
}
