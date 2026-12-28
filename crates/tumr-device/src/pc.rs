//! OPT-140, OPT-142: what the PC can carry decides how much TUMR does at once.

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

#[cfg(test)]
mod tests {
    use super::*;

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
