//! MCP-005: what an agent should know to use the runtime well. Sent as the MCP server's
//! `instructions` and written as a Claude Code skill / a section of `AGENTS.md` (Codex) by
//! `tumr agent setup`.

/// Short form, sent in the MCP `initialize` result.
pub const INSTRUCTIONS: &str = "\
Toolchain Universal Mobile Runtime runs the user's Android app (Kotlin/Java, Flutter, React Native/Expo) or web app (in the device's Chrome) on an \
emulator or a USB phone and reports what happens. run_tests runs its unit tests. Loop: edit code → saved files reload by themselves \
(wait_for_app waits for a long build) → runtime_status → new problems: get_diagnostic <fp> → fix → \
again. screenshot / ui_tree show the screen; tap/swipe/type_text take device pixels. list_devices \
shows emulators and phones (opaque ids, never serials); a phone is used only after select_device or \
run_project with `device`. On a phone, only the human can: accept the USB-debugging prompt, \
authenticate (fingerprint/face), answer permission prompts, change settings or unlock — ask them; \
screenshot works only while the app is in front (a web app: its own tab in Chrome). Problems with origin environment are not app \
code: tell the user. run_project failing with `tools_missing` means the Android tools are not \
installed yet: ask the user to run TUMR's setup once (the desktop app, or `tumr install <folder>` in \
a terminal, where they accept the licences); you cannot do it for them. \
select_device, run_project and run_tests (new folders), clear_app_data and uninstall_app \
wait for the user's approval; never work around a refusal with `tumr` shell commands.";

/// TMW-06: added when TUMR Mate is at hand.
pub const MATE: &str = "\
 TUMR Mate is an Android app that opens projects without installing them: check_project says what of \
a project will not work there, run_project with route `preview` opens it. The loop stays the same: \
save, runtime_status, fix. `needs_choice` is the user's decision: ask them.";

/// LOOP-09: comes first for Codex, whose stop hook cannot reach the runtime. (Grok Build gets the
/// same step from its rule file, which it always loads.)
pub const FINISH_FIRST: &str = "\
Required last step of every task that changed the app's code: call `wait_for_app` before you end \
your turn, also after a one-line change. `done: true`: finish. `done: false`: the task is not \
finished, do what `next` says and call it again. ";

/// Long form: `SKILL.md` for Claude Code and the `AGENTS.md` section for Codex.
#[must_use]
pub fn skill_markdown(with_frontmatter: bool) -> String {
    let front = if with_frontmatter {
        "---\nname: tumr-runtime\ndescription: Run and check the user's Android app (Kotlin/Java, Flutter, React Native/Expo) or web app (in the device's Chrome) on an emulator or a USB phone through the Toolchain Universal Mobile Runtime `tumr` MCP tools — status after edits, problems with file:line, device logs, screenshots, taps, reloads, permissions. Use when changing mobile app code or when the user asks to run, test or fix the app.\n---\n\n"
    } else {
        ""
    };
    format!(
        "{front}# Toolchain Universal Mobile Runtime (`tumr` MCP tools)

The user's app runs on an Android emulator or a USB phone managed by Toolchain Universal Mobile
Runtime. Its MCP server (`tumr`) lets you see and drive it.

## The loop
1. `runtime_status` — what runs, and only what changed since your last call (problem counts,
   up to 3 new problems with `fp`, a hint). Small; call it after every edit.
2. Edit code and save. Saved files are applied by themselves: Flutter hot reload, React Native
   Fast Refresh, a web app's own hot reload (Vite, Next.js, ...) or a page reload in the
   device's Chrome, and for Kotlin/Java an incremental Gradle rebuild and reinstall (under 40 s, a
   cold Gradle build several minutes). `wait_for_app` waits for that build and then lists the
   open problems; while it says `busy`, call it again. Call it before you end your turn: with
   `done: false` in the answer the task is not finished, so do what `next` says. `reload` `restart` restarts the app's
   state, `full` forces a rebuild.
   When you finish your task, the runtime checks the app again (it waits for the build first)
   and hands you any build error, crash or runtime error that is still open: fix it in the code
   and save, also when it is in a file you did not change (the user wants the app left working). This repeats until the app has no problems; it also stops and tells the user when you
   end a turn without changing a file, when the same problem comes back five times in a row, or when
   the same problems keep taking turns. If a problem cannot be fixed in the code, say
   why in one line.
3. `runtime_status` again. New problems → `get_diagnostic` with the `fp` (message, `file:line`,
   stack, the device and run it happened on) → fix → repeat.
4. Check the result: `screenshot` (scaled image; it says the device size) or `ui_tree` (texts,
   ids, bounds and centres in device pixels). Then `tap`, `swipe`, `type_text`, `press_key`.
5. `run_tests` runs the project's unit tests on the PC (no device needed) and lists each failed one
   with `file:line`. Use it after changing logic that has tests, and when the user asks for tests.

## Emulator or phone
- `list_devices` shows emulators and USB phones with an opaque `device` id (`d-…`); phone serials
  are never shown. `device_info`, `device_capabilities` (what hardware the phone has and whether
  it is on) and `build_status` (the build / install / launch steps and where one failed) read
  them.
- A phone is never used by itself: `select_device` (the user approves) or `run_project` with
  `device`. An emulator can be rotated, folded and given test fingerprints (`rotate`, `fold`,
  `fingerprint`); a phone cannot — those need the human holding it.
- On a phone **only the human** can: accept \"Allow USB debugging?\" (a device that shows
  `unauthorized`), authenticate with a fingerprint or face, answer the app's permission prompts,
  unlock the screen, plug the cable back in, or change a setting (Wi-Fi, Bluetooth, NFC, camera /
  microphone access). TUMR never grants permissions or changes settings. When a step needs one
  of these, say exactly what the user must do on the phone and wait; do not promise it.
- `screenshot` and `ui_tree` on a phone work only while the user's app is in front (privacy).
  If they are refused, ask the user to open the app.
- `app_permissions` explains permission problems (denied, permanently denied, not declared,
  restricted by the Android version, hardware missing or off, granted but failing) with a fix;
  `app_perf` gives memory / CPU / start-up time (a snapshot, not a profiler).

## Logs
- `get_logs`: the app's own log lines and tool output (`source`: `logcat`, `tool`, `tumr`).
- `device_logs`: the whole device's log, read live while a session runs; `package`, `grep`,
  `minutes`. `level` is the lowest level shown: `W` returns warnings **and** errors. Some phones
  keep only seconds of log (the result says so in a `note`). Keep `limit` small.

## TUMR Mate
Only when `run_project` has the argument `route`: TUMR Mate is an Android app that opens projects
without installing them.
- `check_project` says what of the project will not work there, before anything is built.
- `run_project` with `route: \"preview\"` opens it. The loop above stays the same: saved changes show,
  `runtime_status` names the open project, problems come with `file:line`.
- Status `needs_choice`: tell the user the listed reasons and ask. After their yes to `limits`, call
  again with `accept_limits: true` (they confirm it once). `route: \"app\"` installs the project as
  its own app on their device: only after their yes too.

## Rules
- Problems have an `origin`: `app` = the project's own code (fix it); `environment` = toolchain,
  device or network (do not change app code for it — tell the user what is wrong).
- `run_project` failing with `tools_missing`: the Android tools are not installed yet. Ask the user
  to run TUMR's setup once (the desktop app, or `tumr install <folder>` in a terminal, where they
  accept the licences); you cannot install them yourself.
- These wait for the user's approval in the TUMR window or `tumr approvals`: `run_project` and
  `run_tests` (a folder not granted yet), `switch_device`, `select_device`, and every `clear_app_data` /
  `uninstall_app` (they delete data, so the user is asked each time). If refused, accept it and
  tell the user; do not run `tumr` shell commands to get around it. There is no shell tool.
- Everything you read is sanitised (tokens, keys, e-mails, user names, places and nearby device
  addresses masked).
"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_are_present_and_short_enough() {
        assert!(INSTRUCTIONS.len() < 1500);
        let s = skill_markdown(true);
        assert!(s.starts_with("---\nname: tumr-runtime\n"));
        assert!(s.contains("runtime_status") && s.contains("get_diagnostic"));
        // USB-603: phones, and what only the human can do there
        for want in [
            "list_devices",
            "select_device",
            "only the human",
            "USB debugging",
            "permission prompts",
            "W` returns warnings",
        ] {
            assert!(s.contains(want), "{want}");
        }
        assert!(INSTRUCTIONS.contains("only the human can"));
        assert!(!skill_markdown(false).starts_with("---"));
    }
}
