//! DEV-002 / DEV-008: the device catalogue — one profile per screen-size class (master build §12).
//!
//! Profiles emulate **size, not brand**: generic names, stock Android (Google APIs image), no
//! manufacturer frames. Foldable geometry and hinge/posture values follow the generic foldable
//! definitions Google ships with the SDK (`sdklib` `devices.xml`: "7.6\" Fold-in with outer
//! display", "6.7\" Horizontal Fold-in"), which the emulator is tested with.

use serde::{Deserialize, Serialize};

/// Foldable posture (values match the emulator's `Posture.PostureValue` and
/// `hw.sensor.posture_list` indices).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Posture {
    Closed = 1,
    HalfOpened = 2,
    Opened = 3,
    Flipped = 4,
    Tent = 5,
}

impl Posture {
    #[must_use]
    pub fn index(self) -> u8 {
        self as u8
    }

    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "closed" | "folded" => Self::Closed,
            "half-opened" | "half-open" | "tabletop" => Self::HalfOpened,
            "opened" | "open" | "unfolded" => Self::Opened,
            "flipped" => Self::Flipped,
            "tent" => Self::Tent,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FoldKind {
    /// Opens like a book (vertical hinge); folded = narrow outer screen.
    Book,
    /// Clamshell (horizontal hinge).
    Flip,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Fold {
    pub kind: FoldKind,
    /// `hw.sensor.hinge.type`: 0 horizontal, 1 vertical.
    pub hinge_type: u8,
    /// `hw.sensor.hinge.areas` (x-y-width-height).
    pub hinge_area: &'static str,
    /// AUD-P1-42/43: the cover (outer) screen shown when closed: x, y, width, height inside the
    /// inner screen, **centred**. Closed, the Core sets Android's display to this size
    /// (`wm size`, so the app lays itself out for it) and Android draws it centred; the emulator
    /// shows the same rectangle (`hw.displayRegion.0.1`), so both agree to the pixel. An
    /// off-centre region (the SDK's 0,0) made the emulator show the left part of a centred
    /// picture.
    pub cover: Option<(u32, u32, u32, u32)>,
    /// Cover screen's size class in words (shown in the preview).
    pub cover_label: &'static str,
    pub postures: &'static [Posture],
    /// `hw.sensor.hinge_angles_posture_definitions` (one range per posture).
    pub posture_angles: &'static str,
    pub hinge_range: &'static str,
    pub hinge_default: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Profile {
    pub id: &'static str,
    pub class: &'static str,
    pub diagonal_in: f64,
    pub width: u32,
    pub height: u32,
    pub density: u32,
    pub ram_mb: u32,
    pub data_gb: u32,
    pub default: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fold: Option<Fold>,
}

impl Profile {
    /// DEVP-01: the size shown next to the name everywhere (Desktop, CLI, MCP), from this
    /// catalogue only: `6.3" · 1080×2400`, a foldable's open screen marked `(open)`.
    #[must_use]
    pub fn size_label(&self) -> String {
        // a book-style foldable's size is its open screen; a flip phone's is the usual one
        let open = if self.fold.as_ref().is_some_and(|f| f.kind == FoldKind::Book) {
            " (open)"
        } else {
            ""
        };
        format!(
            "{}\" · {}×{}{open}",
            self.diagonal_in, self.width, self.height
        )
    }
}

const BOOK: &[Posture] = &[Posture::Closed, Posture::HalfOpened, Posture::Opened];

/// The MVP catalogue (master build §12; DEC-006: ≥ 4 GB guest RAM).
pub const PROFILES: &[Profile] = &[
    Profile {
        id: "compact",
        class: "Compact phone",
        diagonal_in: 6.1,
        width: 1080,
        height: 2340,
        density: 420,
        ram_mb: 4096,
        data_gb: 6,
        default: false,
        fold: None,
    },
    Profile {
        id: "standard",
        class: "Standard phone",
        diagonal_in: 6.3,
        width: 1080,
        height: 2400,
        density: 420,
        ram_mb: 4096,
        data_gb: 6,
        default: true,
        fold: None,
    },
    Profile {
        id: "large",
        class: "Large phone",
        diagonal_in: 6.8,
        width: 1440,
        height: 3120,
        density: 500,
        ram_mb: 4096,
        data_gb: 6,
        default: false,
        fold: None,
    },
    Profile {
        id: "fold",
        class: "Book foldable",
        diagonal_in: 7.6,
        width: 1768,
        height: 2208,
        density: 420,
        ram_mb: 4096,
        data_gb: 6,
        default: false,
        fold: Some(Fold {
            kind: FoldKind::Book,
            hinge_type: 1,
            hinge_area: "884-0-1-2208",
            // the SDK's "7.6\" Fold-in with outer display" outer screen (884 × 2208, 1 : 2.5)
            cover: Some((442, 0, 884, 2208)),
            cover_label: "outer screen 6.2\"",
            postures: BOOK,
            posture_angles: "0-30, 30-150, 150-180",
            hinge_range: "0-180",
            hinge_default: 180,
        }),
    },
    Profile {
        id: "flip",
        class: "Flip foldable",
        diagonal_in: 6.7,
        width: 1080,
        height: 2636,
        density: 440,
        ram_mb: 4096,
        data_gb: 6,
        default: false,
        fold: Some(Fold {
            kind: FoldKind::Flip,
            hinge_type: 0,
            hinge_area: "0-1318-1080-1",
            // the SDK's flip has no outer screen; a 3.4" class cover screen (about 1 : 1.04),
            // as on current flip phones
            cover: Some((0, 756, 1080, 1124)),
            cover_label: "cover screen 3.4\"",
            postures: BOOK,
            posture_angles: "0-30, 30-150, 150-180",
            hinge_range: "0-180",
            hinge_default: 180,
        }),
    },
    Profile {
        id: "tablet",
        class: "Small tablet",
        diagonal_in: 11.0,
        width: 1600,
        height: 2560,
        density: 280,
        ram_mb: 4096,
        data_gb: 8,
        default: false,
        fold: None,
    },
];

#[must_use]
pub fn find(id: &str) -> Option<&'static Profile> {
    PROFILES.iter().find(|p| p.id == id)
}

/// The profile whose emulator shows `id` (SNAP-003). Compact and large phones have the standard
/// phone's shape (height ÷ width 2.17 vs 2.22) and no extra hardware, so they are drawn on the
/// standard phone's emulator with another screen size and density: switching takes about two
/// seconds and needs no emulator or snapshots of its own. The tablet (1.6) and the foldables
/// (hinge sensor, postures) keep their own emulator.
#[must_use]
pub fn host(id: &str) -> Option<&'static Profile> {
    match id {
        "compact" | "large" => find("standard"),
        other => find(other),
    }
}

/// How the host emulator's screen must be set for `id`: `Some(None)` = its own size (reset),
/// `Some(Some(p))` = `p`'s size and density, `None` = the profile has its own emulator.
#[must_use]
pub fn display_on_host(id: &str) -> Option<Option<&'static Profile>> {
    let host = host(id)?;
    if PROFILES
        .iter()
        .all(|p| p.id == host.id || host_id(p.id) != host.id)
    {
        return None; // nobody shares this emulator: leave its screen alone
    }
    Some(if id == host.id { None } else { find(id) })
}

fn host_id(id: &str) -> &'static str {
    host(id).map_or("", |p| p.id)
}

/// The `adb shell` command that shows `id` on its host emulator, if it shares one.
/// tumr-guard: allow — emulator profiles only; `apply_display` refuses phones (USB-702).
#[must_use]
pub fn display_command(id: &str) -> Option<String> {
    // tumr-guard: allow — emulator profiles only; `apply_display` refuses phones
    Some(match display_on_host(id)? {
        None => "wm size reset; wm density reset".to_string(),
        Some(p) => format!("wm size {}x{}; wm density {}", p.width, p.height, p.density),
    })
}

#[must_use]
pub fn default_profile() -> &'static Profile {
    PROFILES.iter().find(|p| p.default).unwrap_or(&PROFILES[0])
}

/// Catalogue rules (§12): unique ids, no duplicate resolution + density, exactly one default,
/// foldables declare postures that match their angle ranges.
#[must_use]
pub fn validate(profiles: &[Profile]) -> Vec<String> {
    let mut e = Vec::new();
    for (i, a) in profiles.iter().enumerate() {
        for b in &profiles[i + 1..] {
            if a.id == b.id {
                e.push(format!("duplicate id {}", a.id));
            }
            if (a.width, a.height, a.density) == (b.width, b.height, b.density) {
                e.push(format!(
                    "{} and {} have the same resolution and density",
                    a.id, b.id
                ));
            }
        }
        if let Some(f) = &a.fold {
            if let Some((x, y, w, h)) = f.cover {
                if x + w > a.width
                    || y + h > a.height
                    || 2 * x + w != a.width
                    || 2 * y + h != a.height
                {
                    e.push(format!(
                        "{}: the cover screen must be centred inside the screen",
                        a.id
                    ));
                }
            }
            if f.posture_angles.split(',').count() != f.postures.len() {
                e.push(format!("{}: one angle range per posture needed", a.id));
            }
        }
        if a.ram_mb < 4096 {
            e.push(format!("{}: guest RAM below 4 GB (DEC-006)", a.id));
        }
    }
    if profiles.iter().filter(|p| p.default).count() != 1 {
        e.push("exactly one default profile needed".into());
    }
    e
}

#[cfg(test)]
mod tests {

    /// DEVP-01: the labels the owner asked for, from this catalogue.
    #[test]
    fn size_labels_next_to_the_names() {
        let label = |id: &str| find(id).unwrap().size_label();
        assert_eq!(label("compact"), "6.1\" · 1080×2340");
        assert_eq!(label("standard"), "6.3\" · 1080×2400");
        assert_eq!(label("large"), "6.8\" · 1440×3120");
        assert_eq!(label("fold"), "7.6\" · 1768×2208 (open)");
        assert_eq!(label("flip"), "6.7\" · 1080×2636");
        assert_eq!(label("tablet"), "11\" · 1600×2560");
    }

    use super::*;

    #[test]
    fn catalogue_follows_the_rules() {
        assert_eq!(validate(PROFILES), Vec::<String>::new());
        assert_eq!(PROFILES.len(), 6);
        assert_eq!(default_profile().id, "standard");
        assert!(find("fold").unwrap().fold.as_ref().unwrap().cover.is_some());
        assert!(find("nope").is_none());
        let mut dup = PROFILES.to_vec();
        dup[1].width = 1080;
        dup[1].height = 2340; // same as compact
        dup[0].default = true;
        let errs = validate(&dup);
        assert!(
            errs.iter().any(|e| e.contains("same resolution")),
            "{errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.contains("exactly one default")),
            "{errs:?}"
        );
    }

    #[test]
    fn postures_map_to_emulator_values() {
        assert_eq!(Posture::Closed.index(), 1);
        assert_eq!(Posture::HalfOpened.index(), 2);
        assert_eq!(Posture::Opened.index(), 3);
        assert_eq!(Posture::parse("tabletop"), Some(Posture::HalfOpened));
        assert_eq!(Posture::parse("unfolded"), Some(Posture::Opened));
        assert_eq!(Posture::parse("sideways"), None);
    }

    #[test]
    fn compact_and_large_share_the_standard_phones_emulator() {
        let id = |x: &str| host(x).map(|p| p.id);
        assert_eq!(id("compact"), Some("standard"));
        assert_eq!(id("large"), Some("standard"));
        assert_eq!(id("standard"), Some("standard"));
        assert_eq!(id("tablet"), Some("tablet"));
        assert_eq!(id("fold"), Some("fold"));
        assert_eq!(id("nope"), None);
        // the shared emulator is set for each; the others are left alone
        assert_eq!(
            // tumr-guard: allow — test of the emulator display commands
            display_command("compact").as_deref(),
            Some("wm size 1080x2340; wm density 420")
        );
        assert_eq!(
            // tumr-guard: allow — test of the emulator display commands
            display_command("large").as_deref(),
            Some("wm size 1440x3120; wm density 500")
        );
        assert_eq!(
            // tumr-guard: allow — test of the emulator display commands
            display_command("standard").as_deref(),
            Some("wm size reset; wm density reset")
        );
        assert_eq!(display_command("tablet"), None);
        assert_eq!(display_command("flip"), None);
        // sharing only makes sense for the same shape and no extra hardware
        for shared in ["compact", "large"] {
            let p = find(shared).unwrap();
            let h = host(shared).unwrap();
            let ratio = |q: &Profile| f64::from(q.height) / f64::from(q.width);
            assert!((ratio(p) - ratio(h)).abs() < 0.1, "{shared}");
            assert!(p.fold.is_none() && h.fold.is_none());
        }
    }
}
