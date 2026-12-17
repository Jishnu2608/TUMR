//! DEVP-02: device sizes the user defines. "Fast" sizes are shown on the standard phone's
//! emulator with another screen size and density (`wm size` + `wm density`, as compact and
//! large are, SNAP-003): a switch takes seconds and needs no emulator of its own. They are
//! remembered by name in TUMR's folder (`custom-sizes.json`) and kept apart from the six fixed
//! sizes of the catalogue; their id is `custom-<name>`.
//!
//! "Exact" sizes (the middle way, owner 2026-12-17) use one shared emulator, `custom`: before
//! each start TUMR writes the size into its hardware definition and boots it without a
//! snapshot (a snapshot fits one screen only). The window then has the exact shape; a switch
//! between exact sizes restarts that emulator (about 1.5 minutes); about 1 GB of disk once.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Android shows nothing useful below this many pixels on the short side, and the emulator's
/// screen cannot go past what its window can show.
pub const MIN_PX: u32 = 320;
pub const MAX_PX: u32 = 3840;
/// `wm density` values Android's own sizes use (ldpi 120 … xxxhdpi 640).
pub const MIN_DPI: u32 = 120;
pub const MAX_DPI: u32 = 640;
/// Long side ÷ short side: taller than this is no phone or tablet Android lays out for.
pub const MAX_ASPECT: f64 = 3.0;
/// The id prefix that keeps custom sizes apart from the catalogue's.
pub const PREFIX: &str = "custom-";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CustomSize {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub density: u32,
    /// Only for the label; the emulator shows pixels and density.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diagonal_in: Option<f64>,
    /// `false` (default): fast, on the standard emulator; `true`: exact, the shared `custom`
    /// emulator with this screen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exact: bool,
}

/// The shared emulator of exact sizes (`tumr_custom_api<n>`).
pub const EXACT_AVD: &str = "custom";

impl CustomSize {
    #[must_use]
    pub fn id(&self) -> String {
        format!("{PREFIX}{}", self.name)
    }

    /// DEVP-01's label, for the same aligned column: `6.0" · 1080×2340 · 400 dpi`.
    #[must_use]
    pub fn size_label(&self) -> String {
        let diag = self
            .diagonal_in
            .map_or(String::new(), |d| format!("{d}\" · "));
        let exact = if self.exact { " · exact" } else { "" };
        format!(
            "{diag}{}×{} · {} dpi{exact}",
            self.width, self.height, self.density
        )
    }

    /// The hardware definition of the shared exact emulator with this screen.
    #[must_use]
    pub fn exact_profile(&self) -> tumr_device::catalog::Profile {
        let ram = tumr_device::catalog::find("standard").map_or(4096, |p| p.ram_mb);
        tumr_device::catalog::Profile {
            id: EXACT_AVD,
            class: "Your size (exact)",
            diagonal_in: self.diagonal_in.unwrap_or(0.0),
            width: self.width,
            height: self.height,
            density: self.density,
            ram_mb: ram,
            data_gb: 4,
            default: false,
            fold: None,
        }
    }

    /// The `adb shell` command that shows this size: fast sizes set it on the standard
    /// emulator; an exact size's emulator already has it, so any override is cleared.
    /// tumr-guard: allow — emulator only; `apply_display` refuses phones (USB-702)
    #[must_use]
    pub fn display_command(&self) -> String {
        if self.exact {
            // tumr-guard: allow — emulator only; `apply_display` refuses phones
            return "wm size reset; wm density reset".into();
        }
        // tumr-guard: allow — emulator only; `apply_display` refuses phones
        format!(
            "wm size {}x{}; wm density {}",
            self.width, self.height, self.density
        )
    }

    /// The limits; the error names the value and the allowed range.
    ///
    /// # Errors
    /// A value outside Android's or the emulator's limits, or a name that is not allowed.
    pub fn check(&self) -> Result<(), String> {
        let n = &self.name;
        if n.is_empty()
            || n.len() > 24
            || !n
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            || n.starts_with('-')
        {
            return Err(format!(
                "name '{n}': use 1 to 24 characters a-z, 0-9 and -, for example nba-test"
            ));
        }
        for (what, v) in [("width", self.width), ("height", self.height)] {
            if !(MIN_PX..=MAX_PX).contains(&v) {
                return Err(format!("{what} {v} px: allowed {MIN_PX} to {MAX_PX} px"));
            }
        }
        if !(MIN_DPI..=MAX_DPI).contains(&self.density) {
            return Err(format!(
                "density {} dpi: allowed {MIN_DPI} to {MAX_DPI} dpi",
                self.density
            ));
        }
        let (long, short) = (self.width.max(self.height), self.width.min(self.height));
        let aspect = f64::from(long) / f64::from(short);
        if aspect > MAX_ASPECT {
            return Err(format!(
                "{}×{} is {aspect:.1} times as long as it is wide: at most {MAX_ASPECT:.0} times",
                self.width, self.height
            ));
        }
        if let Some(d) = self.diagonal_in {
            if !(2.0..=20.0).contains(&d) {
                return Err(format!("diagonal {d}\": allowed 2 to 20 inches"));
            }
        }
        Ok(())
    }
}

fn file(data_root: &Path) -> PathBuf {
    data_root.join("custom-sizes.json")
}

/// All custom sizes, in the order they were added.
#[must_use]
pub fn load(data_root: &Path) -> Vec<CustomSize> {
    std::fs::read_to_string(file(data_root))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default()
}

/// Written to a temporary file and renamed, so a half-written list never stays behind.
fn save(data_root: &Path, list: &[CustomSize]) -> Result<(), String> {
    let f = file(data_root);
    let tmp = f.with_extension("json.part");
    let text = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, &f))
        .map_err(|e| format!("{}: {e}", f.display()))
}

/// The custom size with this id (`custom-<name>`).
#[must_use]
pub fn find(data_root: &Path, id: &str) -> Option<CustomSize> {
    let name = id.strip_prefix(PREFIX)?;
    load(data_root).into_iter().find(|s| s.name == name)
}

/// Adds a size, or replaces the one with the same name.
///
/// # Errors
/// The size is outside the limits, or the list cannot be written.
pub fn add(data_root: &Path, s: CustomSize) -> Result<CustomSize, String> {
    s.check()?;
    let mut list = load(data_root);
    list.retain(|x| x.name != s.name);
    list.push(s.clone());
    save(data_root, &list)?;
    Ok(s)
}

/// Removes a size by name; `Ok(false)` when there was none.
///
/// # Errors
/// The list cannot be written.
pub fn remove(data_root: &Path, name: &str) -> Result<bool, String> {
    let mut list = load(data_root);
    let before = list.len();
    list.retain(|x| x.name != name);
    if list.len() == before {
        return Ok(false);
    }
    save(data_root, &list)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(name: &str, w: u32, h: u32, d: u32) -> CustomSize {
        CustomSize {
            name: name.into(),
            width: w,
            height: h,
            density: d,
            diagonal_in: None,
            exact: false,
        }
    }

    #[test]
    fn limits_are_checked_with_a_clear_message() {
        assert!(size("nba-test", 1080, 2340, 400).check().is_ok());
        assert!(size("NBA", 1080, 2340, 400)
            .check()
            .unwrap_err()
            .contains("a-z"));
        assert!(size("tiny", 200, 400, 160)
            .check()
            .unwrap_err()
            .contains("320"));
        assert!(size("dpi", 1080, 2340, 900)
            .check()
            .unwrap_err()
            .contains("640"));
        assert!(size("stick", 400, 2000, 200)
            .check()
            .unwrap_err()
            .contains("at most 3"));
        assert!(size("tablet-ish", 1600, 2560, 280).check().is_ok());
    }

    #[test]
    fn sizes_are_remembered_replaced_and_removed() {
        let dir = std::env::temp_dir().join(format!("tumr-sizes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        add(&dir, size("a", 1080, 2340, 400)).unwrap();
        add(&dir, size("b", 720, 1600, 320)).unwrap();
        add(&dir, size("a", 1080, 2400, 420)).unwrap(); // same name: replaced
        let l = load(&dir);
        assert_eq!(l.len(), 2);
        assert_eq!(find(&dir, "custom-a").unwrap().height, 2400);
        assert_eq!(find(&dir, "a"), None, "only with the prefix");
        assert!(add(&dir, size("bad", 100, 100, 100)).is_err());
        assert!(remove(&dir, "b").unwrap());
        assert!(!remove(&dir, "b").unwrap());
        assert_eq!(load(&dir).len(), 1);
        assert!(!dir.join("custom-sizes.json.part").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn label_and_command() {
        let mut s = size("x", 1080, 2340, 400);
        assert_eq!(s.size_label(), "1080×2340 · 400 dpi");
        s.diagonal_in = Some(6.0);
        assert_eq!(s.size_label(), "6\" · 1080×2340 · 400 dpi");
        // tumr-guard: allow — the expected emulator command
        assert_eq!(s.display_command(), "wm size 1080x2340; wm density 400");
        assert_eq!(s.id(), "custom-x");
        s.exact = true;
        assert_eq!(s.size_label(), "6\" · 1080×2340 · 400 dpi · exact");
        // tumr-guard: allow — the expected emulator command
        assert_eq!(s.display_command(), "wm size reset; wm density reset");
        let p = s.exact_profile();
        assert_eq!(
            (p.id, p.width, p.height, p.density),
            ("custom", 1080, 2340, 400)
        );
    }
}
