//! HW-02: which GPU mode the emulator starts with.
//!
//! Order: the mode asked for (`--gpu`, `gpu` parameter) → `[device] gpu` in `config.toml` → the
//! mode of the last successful start with the same emulator version → `host` (DEC-006). The
//! last successful mode is kept in `<home>/emulator-gpu.json`, so a PC that needs software
//! rendering (a graphics driver that draws black screens, EXPO-004) keeps it without repeating
//! `--gpu` on every run.

use std::path::Path;

use serde::{Deserialize, Serialize};
use tumr_api::rpc::{codes, RpcError};

use crate::api_server::ApiState;

/// File in the home folder with the last mode that started and drew the launcher.
pub const REMEMBERED_FILE: &str = "emulator-gpu.json";

/// The default when nothing else says otherwise (DEC-006).
pub const DEFAULT_MODE: &str = "host";

/// HW-01: the software mode TUMR falls back to (documented upstream as the alternative when the
/// computer cannot use hardware graphics).
pub const SOFTWARE_MODE: &str = "swiftshader";

/// Problem text when TUMR switched to software rendering on its own.
pub const FALLBACK_NOTE: &str = "The emulator could not draw with this PC's graphics card, so TUMR switched it to software graphics (`swiftshader`). Everything works, but the preview is slower. Later runs keep this mode; `tumr run --gpu host` tries the graphics card again (for example after a graphics driver update).";

/// HW-01: the mode to fall back to after the graphics card failed to draw, if TUMR may choose it.
/// Only a mode TUMR picked itself (the default or the remembered one) is replaced: a mode the user
/// asked for or set in `config.toml` stays, and a software mode has nothing to fall back to.
#[must_use]
pub fn fallback(choice: &Choice) -> Option<&'static str> {
    let ours = matches!(choice.source, Source::Default | Source::Remembered);
    let software = choice.mode != DEFAULT_MODE;
    (ours && !software).then_some(SOFTWARE_MODE)
}

/// TB-141: the same after the first time; the next start tries the graphics card again.
pub const FALLBACK_ONCE_NOTE: &str = "The emulator could not draw with this PC's graphics card this time, so TUMR started it with software graphics (`swiftshader`). Everything works, but the preview is slower. The next start tries the graphics card again.";

/// So many starts in a row must fail with the graphics card before software graphics stay.
const STRIKES: u32 = 2;

/// Where a mode came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The request (`--gpu`, `gpu` parameter).
    Requested,
    /// `[device] gpu` in `config.toml`.
    Settings,
    /// The last successful start with this emulator version.
    Remembered,
    /// Nothing set: `host`.
    Default,
    /// HW-01: switched to software rendering because the graphics card did not draw.
    Fallback,
}

/// The chosen mode and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Choice {
    pub mode: String,
    pub source: Source,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Remembered {
    emulator: String,
    gpu: String,
    /// TB-141: starts in a row at which the graphics card did not draw.
    #[serde(default, skip_serializing_if = "is_zero")]
    strikes: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde asks for a reference
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// What to remember after the graphics card did not draw once more.
fn struck(before: Option<&Remembered>, emulator: &str) -> Remembered {
    let strikes = before
        .filter(|r| r.emulator == emulator)
        .map_or(0, |r| r.strikes)
        + 1;
    let gpu = if strikes >= STRIKES {
        SOFTWARE_MODE
    } else {
        DEFAULT_MODE
    };
    Remembered {
        emulator: emulator.to_string(),
        gpu: gpu.to_string(),
        strikes,
    }
}

/// The emulator mode for a name (HW-12: older names map to their current meaning).
///
/// # Errors
/// `INVALID_PARAMS` naming the valid modes.
pub fn validate(mode: &str) -> Result<&'static str, RpcError> {
    tumr_device::emulator::canonical_gpu_mode(mode).ok_or_else(|| {
        RpcError::new(
            codes::INVALID_PARAMS,
            format!(
                "unknown GPU mode '{mode}'; choose host (graphics card) or swiftshader (software)"
            ),
        )
    })
}

/// The pure decision (see the module docs); `settings` is `[device] gpu`, `remembered` is the
/// stored `(emulator version, mode)`, `emulator` the installed emulator version.
///
/// # Errors
/// An unknown requested mode. Unknown modes in the settings or the file are ignored (logged).
pub fn decide(
    requested: Option<&str>,
    settings: &str,
    remembered: Option<(&str, &str)>,
    emulator: Option<&str>,
    basic_display: bool,
) -> Result<Choice, RpcError> {
    let choice = |mode: &str, source| Choice {
        mode: mode.to_string(),
        source,
    };
    if let Some(m) = requested.map(str::trim).filter(|m| !m.is_empty()) {
        return Ok(choice(validate(m)?, Source::Requested));
    }
    let settings = settings.trim();
    if !settings.is_empty() {
        if let Ok(m) = validate(settings) {
            return Ok(choice(m, Source::Settings));
        }
        tracing::warn!(gpu = %settings, "ignoring unknown [device] gpu in config.toml");
    }
    // HW-07: without a graphics driver the card cannot draw: software graphics from the start
    if basic_display {
        return Ok(choice(SOFTWARE_MODE, Source::Fallback));
    }
    if let (Some((version, mode)), Some(current)) = (remembered, emulator) {
        if let (true, Ok(m)) = (version == current, validate(mode)) {
            return Ok(choice(m, Source::Remembered));
        }
    }
    Ok(choice(DEFAULT_MODE, Source::Default))
}

fn read_remembered(home: &Path) -> Option<Remembered> {
    let text = std::fs::read_to_string(home.join(REMEMBERED_FILE)).ok()?;
    serde_json::from_str(&text).ok()
}

fn emulator_version(state: &ApiState) -> Option<String> {
    tumr_device::emulator::emulator_version(&state.toolchains.join("android-sdk").join("emulator"))
}

/// The mode for the next emulator start.
///
/// # Errors
/// An unknown requested mode.
pub fn choose(state: &ApiState, requested: Option<&str>) -> Result<Choice, RpcError> {
    let settings = tumr_storage::config::Config::load_in(&state.data_root)
        .map(|c| c.device.gpu)
        .unwrap_or_default();
    let remembered = read_remembered(&state.data_root);
    decide(
        requested,
        &settings,
        remembered
            .as_ref()
            .map(|r| (r.emulator.as_str(), r.gpu.as_str())),
        emulator_version(state).as_deref(),
        tumr_env::capabilities::basic_display_only(&tumr_env::capabilities::system_gpus()),
    )
}

/// HW-06: the emulator's graphics mode for the capability profile: the running emulator's mode
/// and why, else the mode the next start would use.
#[must_use]
pub fn graphics(state: &ApiState) -> tumr_env::capabilities::EmulatorGraphics {
    let name = |s: Source| {
        serde_json::to_value(s)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
    };
    let running = state
        .gpu_choice
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
        .filter(|(avd, c)| {
            crate::device_api::running(state)
                .iter()
                .any(|r| &r.avd == avd && r.gpu == c.mode)
        });
    let choice = match running {
        Some((_, c)) => Some(c),
        None => choose(state, None).ok(),
    };
    tumr_env::capabilities::EmulatorGraphics {
        mode: choice.as_ref().map(|c| c.mode.clone()),
        source: choice.and_then(|c| name(c.source)),
    }
}

/// HW-01: tells the user (Problems, Device) that TUMR switched to software graphics. TB-141: they stay
/// only after the second such start in a row, for one may be the PC's bad moment.
pub fn note_fallback(state: &ApiState) {
    let note = emulator_version(state).map_or(FALLBACK_NOTE, |emulator| {
        let r = struck(read_remembered(&state.data_root).as_ref(), &emulator);
        write_remembered(state, &r);
        if r.strikes < STRIKES {
            FALLBACK_ONCE_NOTE
        } else {
            FALLBACK_NOTE
        }
    });
    state
        .diag
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .problem(tumr_diagnostics::from_message(
            "render",
            note,
            tumr_diagnostics::Category::Device,
        ));
}

/// Records a mode that started and passed the render check (best effort).
pub fn remember(state: &ApiState, mode: &str) {
    let Some(emulator) = emulator_version(state) else {
        return;
    };
    let r = Remembered {
        emulator,
        gpu: mode.to_string(),
        strikes: 0,
    };
    write_remembered(state, &r);
}

fn write_remembered(state: &ApiState, r: &Remembered) {
    if read_remembered(&state.data_root).as_ref() == Some(r) {
        return;
    }
    let path = state.data_root.join(REMEMBERED_FILE);
    match serde_json::to_vec_pretty(r) {
        Ok(bytes) => {
            if let Err(e) = std::fs::write(&path, bytes) {
                tracing::warn!(error = %e, "could not remember the GPU mode");
            }
        }
        Err(e) => tracing::warn!(error = %e, "could not remember the GPU mode"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_wins_then_settings_then_memory_then_host() {
        let mem = Some(("37.2.13", "swiftshader"));
        let v = Some("37.2.13");
        let d = |r, s| decide(r, s, mem, v, false).unwrap();
        assert_eq!(d(Some("angle_indirect"), "host").mode, "swiftshader");
        assert_eq!(d(Some("angle_indirect"), "host").source, Source::Requested);
        assert_eq!(d(None, "host").source, Source::Settings);
        assert_eq!(d(None, "").mode, "swiftshader");
        assert_eq!(d(None, "").source, Source::Remembered);
        let none = decide(None, "", None, v, false).unwrap();
        assert_eq!((none.mode.as_str(), none.source), ("host", Source::Default));
    }

    /// TB-141: one bad moment does not make every later start slow.
    #[test]
    fn software_graphics_stay_after_the_second_time() {
        let one = struck(None, "37");
        assert_eq!((one.gpu.as_str(), one.strikes), ("host", 1));
        let two = struck(Some(&one), "37");
        assert_eq!((two.gpu.as_str(), two.strikes), ("swiftshader", 2));
        assert_eq!(struck(Some(&two), "38").gpu, "host", "a new emulator");
        let old: Remembered =
            serde_json::from_str(r#"{"emulator":"37","gpu":"swiftshader"}"#).unwrap();
        assert_eq!(old.strikes, 0, "a file from before");
    }

    #[test]
    fn only_modes_tumr_picked_fall_back_to_software() {
        let c = |mode: &str, source| Choice {
            mode: mode.into(),
            source,
        };
        assert_eq!(fallback(&c("host", Source::Default)), Some(SOFTWARE_MODE));
        assert_eq!(
            fallback(&c("host", Source::Remembered)),
            Some(SOFTWARE_MODE)
        );
        assert_eq!(
            fallback(&c("host", Source::Requested)),
            None,
            "the user asked for host"
        );
        assert_eq!(
            fallback(&c("host", Source::Settings)),
            None,
            "config.toml says host"
        );
        assert_eq!(fallback(&c(SOFTWARE_MODE, Source::Remembered)), None);
        assert_eq!(fallback(&c("angle_indirect", Source::Default)), None);
        assert_eq!(fallback(&c(SOFTWARE_MODE, Source::Fallback)), None);
    }

    #[test]
    fn basic_display_starts_in_software_unless_asked() {
        let c = decide(None, "", Some(("37.2.13", "host")), Some("37.2.13"), true).unwrap();
        assert_eq!(
            (c.mode.as_str(), c.source),
            (SOFTWARE_MODE, Source::Fallback)
        );
        let c = decide(Some("host"), "", None, None, true).unwrap();
        assert_eq!(c.source, Source::Requested, "the user's choice still wins");
        let c = decide(None, "angle_indirect", None, None, true).unwrap();
        assert_eq!(c.source, Source::Settings);
    }

    #[test]
    fn older_mode_names_still_work() {
        let c = decide(Some("swiftshader_indirect"), "", None, None, false).unwrap();
        assert_eq!(c.mode, "swiftshader");
        let c = decide(None, "angle_indirect", None, None, false).unwrap();
        assert_eq!(
            (c.mode.as_str(), c.source),
            ("swiftshader", Source::Settings)
        );
        let c = decide(
            None,
            "",
            Some(("37.2.13", "swiftshader_indirect")),
            Some("37.2.13"),
            false,
        )
        .unwrap();
        assert_eq!(
            (c.mode.as_str(), c.source),
            ("swiftshader", Source::Remembered)
        );
    }

    #[test]
    fn memory_of_another_emulator_version_is_not_used() {
        let c = decide(
            None,
            "",
            Some(("36.5.11", "swiftshader")),
            Some("37.2.13"),
            false,
        )
        .unwrap();
        assert_eq!(c.source, Source::Default);
        let c = decide(None, "", Some(("37.2.13", "swiftshader")), None, false).unwrap();
        assert_eq!(c.source, Source::Default, "no emulator installed");
    }

    #[test]
    fn unknown_modes() {
        let e = decide(Some("vulkan"), "", None, None, false).unwrap_err();
        assert!(e.message.contains("swiftshader"), "{}", e.message);
        // a typo in the settings or a damaged file falls through instead of blocking every run
        assert_eq!(
            decide(None, "fast", None, None, false).unwrap().source,
            Source::Default
        );
        let c = decide(None, "", Some(("1", "bogus")), Some("1"), false).unwrap();
        assert_eq!(c.source, Source::Default);
        assert_eq!(
            decide(Some("  "), "", None, None, false).unwrap().source,
            Source::Default
        );
    }
}
