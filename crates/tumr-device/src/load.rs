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

/// Two lines `cpu …` of `/proc/stat`: the share of its processors that Android did not use between them.
fn idle_share(out: &str) -> Option<f64> {
    let times = |l: &str| -> Option<(f64, f64)> {
        let v: Vec<f64> = l
            .strip_prefix("cpu ")?
            .split_whitespace()
            .filter_map(|x| x.parse().ok())
            .collect();
        // user nice system idle iowait …
        (v.len() > 4).then(|| (v[3] + v[4], v.iter().sum()))
    };
    let mut lines = out.lines().filter_map(times);
    let (a, b) = (lines.next()?, lines.next()?);
    let all = b.1 - a.1;
    (all > 0.0).then(|| ((b.0 - a.0) / all).clamp(0.0, 1.0))
}

/// TB-145: waits, at most `limit`, until Android rests: for two looks in a row it leaves most of its
/// processors idle. The mean of `/proc/loadavg` tells only of the last minute. `go_on`: asked before
/// each look; false ends the wait.
#[must_use = "whether it rests"]
pub fn rests(port: u16, serial: &str, limit: Duration, go_on: &dyn Fn() -> bool) -> bool {
    const RESTS: f64 = 0.7;
    let begun = Instant::now();
    let mut calm = 0;
    loop {
        let cmd = "grep '^cpu ' /proc/stat; sleep 1.5; grep '^cpu ' /proc/stat";
        let idle = adb::shell_bytes(port, serial, cmd, Duration::from_secs(10))
            .ok()
            .and_then(|o| idle_share(&String::from_utf8_lossy(&o)));
        tracing::debug!(serial, idle, "Android's processors at rest");
        calm = if idle.is_some_and(|i| i >= RESTS) {
            calm + 1
        } else {
            0
        };
        if calm >= 2 {
            return true;
        }
        if begun.elapsed() > limit || !go_on() {
            return false;
        }
    }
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

    /// TB-145
    #[test]
    fn how_much_of_android_rests() {
        let two = "cpu  100 0 100 800 0 0 0\ncpu  110 0 120 860 10 0 0\n";
        assert!((idle_share(two).unwrap() - 0.7).abs() < 0.01);
        assert_eq!(idle_share("cpu  1 2 3 4 5\n"), None, "one look");
        assert_eq!(idle_share(""), None);
    }

    #[test]
    fn a_phone_is_not_waited_for() {
        assert!(wait_calm(1, "PHONE123", LONGEST, || true));
        assert!(!wait_calm(1, "PHONE123", LONGEST, || false));
    }
}
