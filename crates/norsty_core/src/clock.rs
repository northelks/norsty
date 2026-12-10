//! The one source of "now". Every service takes a `&dyn Clock` (or an `Arc`), never
//! `SystemTime::now()` directly: the time machine and the system simulation swap in a
//! [`SimClock`] and the whole terminal lives at another moment.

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

/// A clock that moves only when told: set, advanced, or run at a speed from a start.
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

    pub fn advance(&self, secs: i64) {
        self.advance_ms(secs * 1000);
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

/// The time machine's clock: the wall clock until it is sent to a past moment, then
/// that moment running forward at `speed` (0 when paused) from when it was set.
#[derive(Debug, Default)]
pub struct TravelClock {
    state: std::sync::RwLock<Travel>,
}

/// Where the time machine stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Travel {
    /// `None`: live (the wall clock).
    pub at_ms: Option<i64>,
    /// The wall time `at_ms` was set at.
    pub wall_ms: i64,
    /// Simulated seconds per wall second (1 = real time).
    pub speed: f64,
    pub paused: bool,
}

impl TravelClock {
    pub fn new() -> Self {
        Self::default()
    }

    fn wall() -> i64 {
        SystemClock.now_ms()
    }

    /// Goes to `at_ms` (a past moment; the future is refused by the caller), running at
    /// `speed`, paused or not.
    pub fn go(&self, at_ms: i64, speed: f64, paused: bool) {
        *self.state.write().expect("clock lock") =
            Travel { at_ms: Some(at_ms), wall_ms: Self::wall(), speed: speed.max(0.0), paused };
    }

    /// Pauses or resumes, and changes the speed, keeping the current moment.
    pub fn set_run(&self, speed: Option<f64>, paused: Option<bool>) {
        let now = self.now_ms();
        let mut st = self.state.write().expect("clock lock");
        if st.at_ms.is_none() {
            return;
        }
        st.at_ms = Some(now);
        st.wall_ms = Self::wall();
        if let Some(s) = speed {
            st.speed = s.max(0.0);
        }
        if let Some(p) = paused {
            st.paused = p;
        }
    }

    /// Back to the wall clock.
    pub fn live(&self) {
        *self.state.write().expect("clock lock") = Travel::default();
    }
}

impl Clock for TravelClock {
    fn now_ms(&self) -> i64 {
        let st = *self.state.read().expect("clock lock");
        let wall = Self::wall();
        match st.at_ms {
            None => wall,
            Some(at) if st.paused => at,
            Some(at) => {
                let ran = ((wall - st.wall_ms) as f64 * st.speed) as i64;
                // Never past the real now: the machine replays the past, it does not guess.
                (at + ran).min(wall)
            }
        }
    }

    fn simulated(&self) -> bool {
        self.state.read().expect("clock lock").at_ms.is_some()
    }
}

/// A shared clock handle.
pub type SharedClock = Arc<dyn Clock>;

/// The wall clock as a shared handle.
pub fn system() -> SharedClock {
    Arc::new(SystemClock)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn travel_clock_runs_pauses_and_returns() {
        let c = TravelClock::new();
        assert!(!c.simulated());
        let past = SystemClock.now_ms() - 86_400_000;
        c.go(past, 0.0, true);
        assert!(c.simulated());
        assert_eq!(c.now_ms(), past);
        c.set_run(Some(1000.0), Some(false));
        std::thread::sleep(std::time::Duration::from_millis(20));
        let moved = c.now_ms() - past;
        assert!(moved >= 15_000, "1000x for 20 ms is at least 15 s, got {moved}");
        c.go(past, 1e12, false);
        std::thread::sleep(std::time::Duration::from_millis(5));
        assert!(c.now_ms() <= SystemClock.now_ms(), "never past the real now");
        c.live();
        assert!(!c.simulated());
    }

    #[test]
    fn sim_clock_moves_when_told() {
        let c = SimClock::at(1_000);
        let shared: SharedClock = Arc::new(c.clone());
        c.advance(60);
        assert_eq!(shared.now(), 1_060);
        assert!(shared.simulated());
        assert!(SystemClock.now() > 1_700_000_000);
    }
}
