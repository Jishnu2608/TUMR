//! TB-66: a cue for a waiting agent request when no TUMR window is in front: a Windows
//! notification and a flashing taskbar button. The approval card itself is drawn by the page, but
//! the web view slows the timers of a covered or minimised page, so the check runs here.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::Manager as _;
use tauri_plugin_notification::NotificationExt as _;
use tumr_api::client::Client;
use tumr_api::methods;
use tumr_core::launcher::CoreTarget;

const EVERY: Duration = Duration::from_millis(1500);

/// Whether a request needs a cue now: one per request, and none while a TUMR window is in front.
/// One still unanswered when the user turns to another window gets its cue then. `quiet` (the
/// preview window announces for both) leaves the requests open, so this window takes over when
/// the preview closes. Requests that are gone are forgotten.
fn cue(ids: &[String], told: &mut HashSet<String>, front: bool, quiet: bool) -> bool {
    told.retain(|id| ids.contains(id));
    if quiet || front {
        return false;
    }
    let mut fresh = false;
    for id in ids {
        fresh |= told.insert(id.clone());
    }
    fresh
}

fn preview_file(root: &Path) -> PathBuf {
    root.join("run").join("preview.pid")
}

/// The process of the preview window, if one other than this process runs.
pub fn other_preview(root: &Path) -> Option<u32> {
    let pid = std::fs::read_to_string(preview_file(root))
        .ok()?
        .trim()
        .parse::<u32>()
        .ok()
        .filter(|pid| *pid != std::process::id())?;
    is_ours(pid).then_some(pid)
}

fn is_ours(pid: u32) -> bool {
    tumr_platform::process::list_processes().is_ok_and(|all| {
        all.iter()
            .any(|p| p.pid == pid && p.exe_name.eq_ignore_ascii_case("tumr-desktop.exe"))
    })
}

/// The waiting requests, or `None` when the Core does not answer. Never starts the Core.
async fn pending(target: &CoreTarget, slot: &mut Option<Client>) -> Option<Vec<String>> {
    if slot.is_none() {
        *slot = target.connect().await.ok().flatten();
    }
    let answer = slot
        .as_mut()?
        .call_raw(methods::APPROVALS_LIST, serde_json::json!({}))
        .await;
    let Ok(v) = answer else {
        *slot = None;
        return None;
    };
    Some(
        v["pending"]
            .as_array()?
            .iter()
            .filter_map(|a| a["id"].as_str().map(str::to_string))
            .collect(),
    )
}

/// Watches for requests as long as the app runs.
pub async fn watch(app: tauri::AppHandle, target: CoreTarget, is_preview: bool) {
    let mut told = HashSet::new();
    let mut client: Option<Client> = None;
    loop {
        tokio::time::sleep(EVERY).await;
        let Some(ids) = pending(&target, &mut client).await else {
            continue;
        };
        if ids.is_empty() {
            told.clear();
            continue;
        }
        let quiet = !is_preview && other_preview(target.paths.root()).is_some();
        let front = tumr_platform::window::foreground_pid().is_some_and(is_ours);
        if cue(&ids, &mut told, front, quiet) {
            announce(&app);
        }
    }
}

/// The text is fixed: what the agent asks for is read on the card, not in a notification.
fn announce(app: &tauri::AppHandle) {
    for w in app.webview_windows().values() {
        let _ = w.request_user_attention(Some(tauri::UserAttentionType::Critical));
    }
    let _ = app
        .notification()
        .builder()
        .title("Your coding agent is waiting for your answer")
        .body("Open the TUMR window to allow or deny its request. It waits 2 minutes.")
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_request_gets_one_cue_when_no_window_is_in_front() {
        let l = |v: &[&str]| v.iter().map(ToString::to_string).collect::<Vec<_>>();
        let mut told = HashSet::new();
        assert!(cue(&l(&["1"]), &mut told, false, false));
        assert!(!cue(&l(&["1"]), &mut told, false, false), "only once");
        assert!(cue(&l(&["1", "2"]), &mut told, false, false), "a second");
        assert!(!cue(&l(&["3"]), &mut told, true, false), "in front");
        assert!(cue(&l(&["3"]), &mut told, false, false), "left unanswered");
        // the preview window announces for both; this window takes over when it closes
        assert!(!cue(&l(&["4"]), &mut told, false, true));
        assert!(cue(&l(&["4"]), &mut told, false, false));
    }

    #[test]
    fn the_text_names_the_real_waiting_time() {
        assert_eq!(tumr_core::agent_api::APPROVAL_TIMEOUT.as_secs(), 120);
    }
}
