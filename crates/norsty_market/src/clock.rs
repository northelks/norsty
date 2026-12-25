//! The one source of "now". Every service takes a `&dyn Clock` (or an `Arc`), never
//! `SystemTime::now()` directly: a [`SimClock`] puts it at another moment.

use std::sync::{
    Arc,
    atomic::{AtomicI64, Ordering},
};

use crate::time::Ts;

/// What time it is.
pub trait Clock: Send + Sync + std::fmt::Debug {
    /// Now, in epoch milliseconds.
    fn now_ms(&self) -> i64;

    /// Now, in epoch seconds.
    fn now(&self) -> Ts {
        self.now_ms().div_euclid(1000)
    }

    /// Whether this clock is not the wall clock.
    fn simulated(&self) -> bool {
        false
    }
}

/// The wall clock.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    #[expect(clippy::disallowed_methods, reason = "the one place the wall clock is read")]
    fn now_ms(&self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }
}

/// A clock that moves only when told.
#[derive(Debug, Clone)]
pub struct SimClock {
    ms: Arc<AtomicI64>,
}

impl SimClock {
    pub fn at(t: Ts) -> Self {
        Self { ms: Arc::new(AtomicI64::new(t * 1000)) }
    }

    pub fn set(&self, t: Ts) {
        self.ms.store(t * 1000, Ordering::SeqCst);
    }

    pub fn advance_ms(&self, d: i64) {
        self.ms.fetch_add(d, Ordering::SeqCst);
    }
}

impl Clock for SimClock {
    fn now_ms(&self) -> i64 {
        self.ms.load(Ordering::SeqCst)
    }

    fn simulated(&self) -> bool {
        true
    }
}

/// A shared clock handle.
pub type SharedClock = Arc<dyn Clock>;

/// The wall clock as a shared handle.
pub fn system() -> SharedClock {
    Arc::new(SystemClock)
}

/// Now on the wall clock, in epoch milliseconds.
#[must_use]
pub fn wall_ms() -> i64 {
    SystemClock.now_ms()
}

/// Now on the wall clock, in epoch seconds.
#[must_use]
pub fn wall() -> Ts {
    SystemClock.now()
}
