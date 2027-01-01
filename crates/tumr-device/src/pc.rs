//! OPT-140, OPT-142: what the PC can carry decides how much TUMR does at once.

use std::time::{Duration, Instant};

/// The PC, as far as TUMR's behaviour depends on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pc {
    pub cores: usize,
    pub memory: u64,
}

impl Pc {
    /// This PC. `TUMR_PRETEND_PC=<cores>:<GB>` makes it a smaller one, for tests.
    #[must_use]
    pub fn here() -> Self {
        let real = Self {
            cores: std::thread::available_parallelism().map_or(4, std::num::NonZero::get),
            memory: tumr_platform::system::memory().map_or(0, |m| m.total_bytes),
        };
        std::env::var("TUMR_PRETEND_PC")
            .ok()
            .and_then(|v| Self::parse(&v))
            .unwrap_or(real)
    }

    fn parse(v: &str) -> Option<Self> {
        let (cores, gb) = v.split_once(':')?;
        Some(Self {
            cores: cores.parse().ok()?,
            memory: gb.parse::<u64>().ok()? << 30,
        })
    }

    /// OPT-140: emulator start and build one after the other. Windows reports a little less than
    /// what is built in, so 16 GB count and 24 GB do not.
    #[must_use]
    pub fn small(self) -> bool {
        self.cores <= 4 || (self.memory > 0 && self.memory < 20 << 30)
    }

    /// OPT-142: an emulator does not fit beside Windows; a phone comes first.
    #[must_use]
    pub fn better_with_a_phone(self) -> bool {
        self.memory > 0 && self.memory < 12 << 30
    }
}

/// Free memory in bytes; 0: not known. `TUMR_PRETEND_FREE=<MB>` pretends less, for tests.
#[must_use]
pub fn free_memory() -> u64 {
    let real = tumr_platform::system::memory().map_or(0, |m| m.available_bytes);
    std::env::var("TUMR_PRETEND_FREE")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(real, |mb| real.min(mb << 20))
}

/// How long nobody has touched the PC. `TUMR_PRETEND_USER=1`: somebody is there, for tests.
#[must_use]
pub fn untouched() -> std::time::Duration {
    if std::env::var_os("TUMR_PRETEND_USER").is_some() {
        return std::time::Duration::ZERO;
    }
    tumr_platform::system::idle_for()
}

/// On battery now. `TUMR_PRETEND_BATTERY=1` pretends it, for tests.
#[must_use]
pub fn on_battery() -> bool {
    std::env::var_os("TUMR_PRETEND_BATTERY").is_some() || tumr_platform::system::on_battery()
}

/// OPT-144: battery mode is on now (the Core's watcher says so).
static SAVING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// OPT-144: TUMR saves the battery: nothing starts that nobody asked for.
#[must_use]
pub fn saving() -> bool {
    SAVING.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_saving(on: bool) {
    SAVING.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// TB-140: a clock for limits on the emulator's answers. While other programs use the PC it runs
/// slower, down to a quarter: a build or a scan makes a good Android late, and a late one must not
/// be taken for a broken one. What the emulator itself uses does not count.
#[derive(Debug, Default)]
pub struct Fair {
    last: Option<Sample>,
    passed: Duration,
}

#[derive(Debug, Clone, Copy)]
struct Sample {
    at: Instant,
    idle: Duration,
    all: Duration,
    own: Duration,
}

impl Fair {
    /// How fast the clock runs between two looks. With half of the PC free an emulator (at most four
    /// processors, seldom all of them) has what it needs. When nothing is free and others work too, all
    /// of them wait in turn: the emulator still gets its share, but each of its steps comes late.
    fn speed(a: Sample, b: Sample) -> f64 {
        let all = b.all.saturating_sub(a.all).as_secs_f64();
        if all <= 0.0 {
            return 1.0;
        }
        let idle = b.idle.saturating_sub(a.idle).as_secs_f64() / all;
        let own = b.own.saturating_sub(a.own).as_secs_f64() / all;
        let others = (1.0 - idle - own).clamp(0.0, 1.0);
        let queue = if idle < 0.1 && others > 0.25 {
            0.4
        } else {
            1.0
        };
        ((1.0 - others) * 2.0 * queue).clamp(0.25, 1.0)
    }

    /// Looks at the PC again; `pid`: the emulator. Returns the fair time since the first look.
    pub fn tick(&mut self, pid: Option<u32>) -> Duration {
        let (idle, all) = tumr_platform::process::pc_times().unwrap_or_default();
        let now = Sample {
            at: Instant::now(),
            idle,
            all,
            own: pid.map_or(Duration::ZERO, |p| {
                tumr_platform::process::tree_cpu_time(p, &[])
            }),
        };
        if let Some(before) = self.last {
            let speed = Self::speed(before, now);
            self.passed += now.at.duration_since(before.at).mul_f64(speed);
        }
        self.last = Some(now);
        self.passed
    }
}

/// TB-140: by how much a limit has to grow now: 1 on a quiet PC, up to 4 on a full one.
#[must_use]
pub fn slack(pid: Option<u32>) -> f64 {
    const LOOK: Duration = Duration::from_millis(700);
    let mut clock = Fair::default();
    let _ = clock.tick(pid);
    let begun = Instant::now();
    std::thread::sleep(LOOK);
    let fair = clock.tick(pid).as_secs_f64();
    (begun.elapsed().as_secs_f64() / fair.max(0.01)).clamp(1.0, 4.0)
}

/// From this [`slack`] on the PC counts as busy.
pub const BUSY: f64 = 1.5;

#[cfg(test)]
mod tests {
    use super::*;

    /// TB-140
    #[test]
    fn the_clock_runs_slower_while_others_work() {
        let start = Instant::now();
        let s = |secs: u64, idle: u64, own: u64| Sample {
            at: start + Duration::from_secs(secs),
            idle: Duration::from_secs(idle),
            all: Duration::from_secs(secs * 8),
            own: Duration::from_secs(own),
        };
        let speed = |idle, own| Fair::speed(s(0, 0, 0), s(10, idle, own));
        let is = |a: f64, b: f64| (a - b).abs() < 0.01;
        assert!(is(speed(80, 0), 1.0), "nothing runs");
        assert!(is(speed(40, 40), 1.0), "only the emulator runs");
        assert!(is(speed(20, 0), 0.5), "a build uses six of eight");
        assert!(speed(0, 27) < 0.6, "all compete, the emulator gets a third");
        assert!(is(speed(0, 4), 0.25), "the PC is full");
        assert!((1.0..=4.0).contains(&slack(None)));
    }

    const GB: u64 = 1 << 30;

    #[test]
    fn small_pcs() {
        let pc = |cores, gb| Pc {
            cores,
            memory: gb * GB,
        };
        assert!(
            pc(4, 32).small() && pc(8, 16).small() && !pc(8, 31).small() && !pc(12, 23).small()
        );
        assert!(pc(4, 8).better_with_a_phone() && !pc(8, 15).better_with_a_phone());
        assert!(
            !pc(8, 0).small() && !pc(8, 0).better_with_a_phone(),
            "not known"
        );
        assert_eq!(Pc::parse("4:8"), Some(pc(4, 8)));
        assert_eq!(Pc::parse("many"), None);
    }
}
