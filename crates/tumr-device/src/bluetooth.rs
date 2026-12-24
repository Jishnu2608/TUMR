//! TB-73: Android's Bluetooth service on an emulator can crash at every start of itself, mostly in
//! a loaded quick-start state. Android starts it again each time, about every 30 s, and
//! `system_server` is busy with that all the time: apps then need 5 to 20 s to draw. Switching
//! Bluetooth off and on ends it. Only for TUMR's own emulators, never for a phone.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::adb;

/// So many new Bluetooth processes within [`WITHIN`] are a loop; one crash alone is none.
const RESTARTS: usize = 3;
const WITHIN: Duration = Duration::from_secs(180);

/// Counts how often the Bluetooth service was started again.
#[derive(Debug, Default)]
pub struct Watch {
    pid: Option<u32>,
    restarts: VecDeque<Instant>,
}

impl Watch {
    /// Takes the service's process ID now (`None`: not running, or no answer); true when it is in
    /// a loop. The count then starts again.
    pub fn see(&mut self, pid: Option<u32>, now: Instant) -> bool {
        let Some(pid) = pid else {
            return false; // between two starts, or switched off
        };
        if self.pid.replace(pid).is_some_and(|old| old != pid) {
            self.restarts.push_back(now);
        }
        while self
            .restarts
            .front()
            .is_some_and(|t| now.duration_since(*t) > WITHIN)
        {
            self.restarts.pop_front();
        }
        let looping = self.restarts.len() >= RESTARTS;
        if looping {
            self.restarts.clear();
        }
        looping
    }
}

/// The process ID of the Bluetooth service (Google's images and plain Android name it differently).
#[must_use]
pub fn pid(port: u16, serial: &str) -> Option<u32> {
    let cmd = "pidof com.google.android.bluetooth com.android.bluetooth";
    let out = adb::shell_bytes(port, serial, cmd, Duration::from_secs(5)).ok()?;
    String::from_utf8_lossy(&out)
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// Switches Bluetooth off, and on again when `on`. `cmd bluetooth_manager` is there since
/// Android 13, `svc bluetooth` before it.
pub fn switch_off(port: u16, serial: &str, on: bool) {
    if !serial.starts_with("emulator-") {
        return;
    }
    let set = |what: &str| {
        // tumr-guard: allow, emulators only: any other serial returned above
        let cmd = format!("cmd bluetooth_manager {what} || svc bluetooth {what}");
        let _ = adb::shell_bytes(port, serial, &cmd, Duration::from_secs(15));
    };
    set("disable");
    if on {
        std::thread::sleep(Duration::from_secs(8));
        set("enable");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(start: Instant, s: u64) -> Instant {
        start + Duration::from_secs(s)
    }

    #[test]
    fn a_service_that_keeps_restarting_is_a_loop() {
        let (mut w, t) = (Watch::default(), Instant::now());
        // the emulator of 2026-12-24: a new process about every 30 s, none in between
        assert!(!w.see(Some(10), t));
        assert!(!w.see(None, at(t, 28)));
        assert!(!w.see(Some(11), at(t, 32)));
        assert!(!w.see(Some(11), at(t, 40)));
        assert!(!w.see(Some(12), at(t, 64)));
        assert!(w.see(Some(13), at(t, 96)));
        // counted anew after the repair
        assert!(!w.see(Some(14), at(t, 110)));
    }

    #[test]
    fn single_restarts_and_a_service_that_is_off_are_none() {
        let (mut w, t) = (Watch::default(), Instant::now());
        for i in 0..6 {
            assert!(!w.see(Some(i), at(t, u64::from(i) * 100)), "{i}");
        }
        let mut off = Watch::default();
        for i in 0..20 {
            assert!(!off.see(None, at(t, i)));
        }
    }
}
