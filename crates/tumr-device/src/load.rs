//! OPT-127: how busy Android is. Right after its start an emulator's processors are full for one to
//! several minutes (Android's and Google's own postponed work); an app then needs many times as
//! long for its first picture. What TUMR can do later waits until that is over.

use std::time::{Duration, Instant};

use crate::adb;

/// The processes that want a processor (`/proc/loadavg`, one minute's mean) and the processors.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Load {
    pub mean: f32,
    pub cores: f32,
}

impl Load {
    /// Measured on four processors: 28 to 34 while apps needed 32 s to appear, 6.5 when calm.
    #[must_use]
    pub fn busy(self) -> bool {
        self.mean > self.cores * 2.5
    }
}

fn parse(out: &str) -> Option<Load> {
    let mut lines = out.lines();
    let mean = lines.next()?.split_whitespace().next()?.parse().ok()?;
    let cores: f32 = lines.next()?.trim().parse().ok()?;
    (cores > 0.0).then_some(Load { mean, cores })
}

/// One cheap question; `None` without an answer.
#[must_use]
pub fn now(port: u16, serial: &str) -> Option<Load> {
    let cmd = "cat /proc/loadavg; nproc";
    let out = adb::shell_bytes(port, serial, cmd, Duration::from_secs(5)).ok()?;
    parse(&String::from_utf8_lossy(&out))
}

/// The longest wait for a calm Android.
pub const LONGEST: Duration = Duration::from_secs(120);

/// Waits until TUMR's emulator is calm, at most `limit`; a phone is never waited for, and neither
/// is an emulator that does not answer. `go_on`: asked again and again; false ends the wait.
/// Returns whether the work is still wanted.
pub fn wait_calm(port: u16, serial: &str, limit: Duration, go_on: impl Fn() -> bool) -> bool {
    let begun = Instant::now();
    while serial.starts_with("emulator-") && begun.elapsed() < limit {
        if !go_on() {
            return false;
        }
        if !now(port, serial).is_some_and(Load::busy) {
            break;
        }
        std::thread::sleep(Duration::from_secs(3));
    }
    go_on()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_android_is_told_from_a_calm_one() {
        let l = |t: &str| parse(t).unwrap();
        assert!(l("28.10 12.1 5.0 9/2100 8123\n4\n").busy());
        assert!(!l("6.53 9.1 7.0 2/2100 8123\n4\n").busy());
        assert!(l("6.53 9.1 7.0 2/2100 8123\n2\n").busy(), "two processors");
        assert_eq!(parse(""), None);
        assert_eq!(parse("sh: not found\n"), None);
    }

    #[test]
    fn a_phone_is_not_waited_for() {
        assert!(wait_calm(1, "PHONE123", LONGEST, || true));
        assert!(!wait_calm(1, "PHONE123", LONGEST, || false));
    }
}
