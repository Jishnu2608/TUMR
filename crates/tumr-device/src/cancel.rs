//! TB-112: ends long waits for a device when a person cancels a start. Such a wait (TUMR Mate
//! opening a project, an install) may take minutes and held the start until its own limit.

use std::sync::atomic::{AtomicU64, Ordering};

static ROUND: AtomicU64 = AtomicU64::new(0);

/// The moment a wait began. Only what waits already is ended by [`all`], nothing later.
#[derive(Debug, Clone, Copy)]
pub struct Since(u64);

#[must_use]
pub fn since_now() -> Since {
    Since(ROUND.load(Ordering::SeqCst))
}

impl Since {
    #[must_use]
    pub fn cancelled(self) -> bool {
        ROUND.load(Ordering::SeqCst) != self.0
    }
}

/// Ends the waits of this moment.
pub fn all() {
    ROUND.fetch_add(1, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_what_waits_already_is_ended() {
        let before = super::since_now();
        super::all();
        assert!(before.cancelled());
    }
}
