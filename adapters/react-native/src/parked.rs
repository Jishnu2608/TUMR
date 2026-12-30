//! MATE-119: the dev server of a project that a person closed in TUMR Mate stays ready for a while.
//! Starting Metro and making the code are most of a second start, and somebody who goes back to
//! Mate's list often opens the same project again. One server at most, and any other start ends it.

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use tumr_adapter::AdapterContext;

use crate::{end_metro, metro_ready, Metro};

const KEEP: Duration = Duration::from_secs(10 * 60);
/// Metro of a middle-sized project uses about half a gigabyte.
const FREE_TO_KEEP: u64 = 4 << 30;

struct Parked {
    ctx: AdapterContext,
    metro: Metro,
    /// When it was parked, and which parking this is.
    since: Instant,
    turn: u64,
    /// Metro reads the project's settings only at its start.
    settings: Vec<Option<SystemTime>>,
}

static PARKED: Mutex<(u64, Option<Parked>)> = Mutex::new((0, None));

fn lock() -> std::sync::MutexGuard<'static, (u64, Option<Parked>)> {
    PARKED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The files that Metro and Expo read once.
const SETTINGS: &[&str] = &[
    "package.json",
    "package-lock.json",
    "yarn.lock",
    "pnpm-lock.yaml",
    "bun.lock",
    "app.json",
    "app.config.js",
    "app.config.ts",
    "babel.config.js",
    "babel.config.json",
    ".babelrc",
    "metro.config.js",
    "metro.config.ts",
    "tsconfig.json",
    ".env",
    ".env.local",
    ".env.development",
    ".env.development.local",
];

pub(crate) fn settings(project: &Path) -> Vec<Option<SystemTime>> {
    let time = |f: &&str| std::fs::metadata(project.join(f)).ok()?.modified().ok();
    SETTINGS.iter().map(time).collect()
}

fn memory_left() -> bool {
    tumr_platform::system::memory().is_ok_and(|m| m.available_bytes >= FREE_TO_KEEP)
}

/// Keeps the server of a project that was closed on the device; `settings`: as at its start.
pub(crate) fn park(ctx: &AdapterContext, metro: Metro, settings: Vec<Option<SystemTime>>) {
    if !memory_left() || !ctx.supervisor.is_running(&metro.name) {
        end_metro(ctx, &metro);
        return;
    }
    let mut p = lock();
    if let Some(old) = p.1.take() {
        end_metro(&old.ctx, &old.metro);
    }
    p.0 += 1;
    let turn = p.0;
    p.1 = Some(Parked {
        ctx: ctx.clone(),
        metro,
        since: Instant::now(),
        turn,
        settings,
    });
    drop(p);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(10));
        let mut p = lock();
        match &p.1 {
            Some(now) if now.turn == turn => {
                if now.since.elapsed() < KEEP && memory_left() {
                    continue;
                }
                if let Some(old) = p.1.take() {
                    end_metro(&old.ctx, &old.metro);
                }
                return;
            }
            _ => return, // in use again, or another one's turn
        }
    });
}

/// The server kept for this project, when it still answers and nothing it read has changed. One that
/// is kept for anything else ends here.
pub(crate) fn take(ctx: &AdapterContext) -> Option<Metro> {
    let old = lock().1.take()?;
    let same = old.ctx.project == ctx.project
        && old.settings == settings(&ctx.project)
        && old.ctx.supervisor.is_running(&old.metro.name)
        && metro_ready(old.metro.port);
    if same {
        if old.ctx.device.serial != ctx.device.serial {
            // it may be the same phone over its other connection, which holds the port there
            let p = format!("tcp:{}", old.metro.port);
            let _ = crate::adb(&old.ctx, &["reverse", "--remove", &p]);
        }
        return Some(old.metro);
    }
    end_metro(&old.ctx, &old.metro);
    None
}

/// Another project starts, of any kind: the memory is for that one.
pub fn end_unless(project: &Path) {
    let other = lock().1.as_ref().is_some_and(|p| p.ctx.project != project);
    if other {
        end();
    }
}

/// Ends the server that is kept, if any.
pub fn end() {
    let old = lock().1.take();
    if let Some(old) = old {
        end_metro(&old.ctx, &old.metro);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_changed_setting_is_seen() {
        let dir = std::env::temp_dir().join(format!("tumr-parked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        let before = super::settings(&dir);
        std::fs::write(dir.join("App.js"), "").unwrap();
        assert_eq!(super::settings(&dir), before, "the code is no setting");
        std::fs::write(dir.join("metro.config.js"), "").unwrap();
        assert_ne!(super::settings(&dir), before);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
