//! The runtime's one clock (plan R1). Every process reads time and sleeps through it, so the
//! same agent code runs live, replayed at a speed, or as fast as the work allows.
//!
//! - [`Pace::Live`]: the wall clock, one to one.
//! - [`Pace::Speed`]: a past moment running forward `x` times faster than the wall. While a
//!   model call is in flight the clock holds ([`RunClock::hold`]): a slow answer must not
//!   let the market run past it, or a replay would show the agent a later bar than the one
//!   it asked about.
//! - [`Pace::Fast`]: virtual time on tokio's paused clock: a sleep of a day takes no time,
//!   and time moves only when every task waits on a timer. The runtime must be built with
//!   `start_paused`. A live model call is refused at this pace (`Ctx::llm`): while it waits
//!   on the network the paused clock would jump ahead, so only cached answers and simulated
//!   models run here.

use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

/// How the runtime's time moves.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    Live,
    /// Virtual seconds per wall second.
    Speed(f64),
    Fast,
}

impl Pace {
    /// `live`, `fast`, or a speed such as `10x` or `100`.
    pub fn parse(text: &str) -> Result<Self, String> {
        match text {
            "live" => Ok(Self::Live),
            "fast" | "max" => Ok(Self::Fast),
            other => {
                let x: f64 = other.trim_end_matches('x').parse().map_err(|_| {
                    format!("a pace is live, fast or a speed such as 10x, not {other}")
                })?;
                if x > 0.0 && x.is_finite() {
                    Ok(Self::Speed(x))
                } else {
                    Err(format!("a speed must be above zero, not {other}"))
                }
            }
        }
    }
}

/// Holds on a [`Pace::Speed`] clock: how many are open, since when, and the wall time spent
/// held so far.
#[derive(Debug, Default)]
struct Holds {
    open: u32,
    since: Option<std::time::Instant>,
    total: Duration,
}

/// The clock of one runtime.
#[derive(Debug)]
pub struct RunClock {
    pace: Pace,
    /// Where virtual time starts (epoch ms); unused when live.
    start_ms: i64,
    /// The wall moment `start_ms` maps to (speed).
    wall_origin: std::time::Instant,
    /// tokio's moment `start_ms` maps to (fast, on the paused clock).
    tokio_origin: tokio::time::Instant,
    holds: Mutex<Holds>,
}

fn wall_ms() -> i64 {
    norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock)
}

fn ms(d: Duration) -> i64 {
    i64::try_from(d.as_millis()).unwrap_or(i64::MAX)
}

impl RunClock {
    fn with(pace: Pace, start_ms: i64) -> Self {
        Self {
            pace,
            start_ms,
            wall_origin: std::time::Instant::now(),
            tokio_origin: tokio::time::Instant::now(),
            holds: Mutex::new(Holds::default()),
        }
    }

    /// The wall clock.
    #[must_use]
    pub fn live() -> Self {
        Self::with(Pace::Live, 0)
    }

    /// `start_ms` running forward `speed` times faster than the wall.
    #[must_use]
    pub fn speed(start_ms: i64, speed: f64) -> Self {
        Self::with(Pace::Speed(speed), start_ms)
    }

    /// Virtual time from `start_ms` on tokio's paused clock; make it inside the runtime that
    /// runs the agents.
    #[must_use]
    pub fn fast(start_ms: i64) -> Self {
        Self::with(Pace::Fast, start_ms)
    }

    /// A clock of `pace` that starts at `start_ms` (ignored when live).
    #[must_use]
    pub fn of(pace: Pace, start_ms: i64) -> Self {
        Self::with(pace, start_ms)
    }

    #[must_use]
    pub const fn pace(&self) -> Pace {
        self.pace
    }

    /// Now, epoch milliseconds.
    #[must_use]
    pub fn now_ms(&self) -> i64 {
        match self.pace {
            Pace::Live => wall_ms(),
            Pace::Speed(x) => {
                let holds = self.holds.lock();
                let held = holds.total + holds.since.map_or(Duration::ZERO, |s| s.elapsed());
                let ran = self.wall_origin.elapsed().saturating_sub(held);
                self.start_ms + (ms(ran) as f64 * x) as i64
            }
            Pace::Fast => self.start_ms + ms(self.tokio_origin.elapsed()),
        }
    }

    /// How long to wait on tokio's clock for `virtual_ms` to pass.
    fn wait_for(&self, virtual_ms: i64) -> Duration {
        let virtual_ms = u64::try_from(virtual_ms.max(1)).unwrap_or(1);
        match self.pace {
            Pace::Live | Pace::Fast => Duration::from_millis(virtual_ms),
            Pace::Speed(x) => Duration::from_secs_f64(virtual_ms as f64 / 1000.0 / x)
                .max(Duration::from_millis(1)),
        }
    }

    /// Sleeps until the clock reads `at_ms` (at once when it already does). A hold during the
    /// sleep stretches it, so the wake-up is never early in virtual time.
    pub async fn sleep_until(&self, at_ms: i64) {
        loop {
            let left = at_ms - self.now_ms();
            if left <= 0 {
                return;
            }
            tokio::time::sleep(self.wait_for(left)).await;
        }
    }

    /// Sleeps for `duration` of the clock's time.
    pub async fn sleep(&self, duration: Duration) {
        let at = self.now_ms().saturating_add(ms(duration));
        self.sleep_until(at).await;
    }

    /// Stops a [`Pace::Speed`] clock until the guard drops (holds nest); no effect at the
    /// other paces.
    #[must_use]
    pub fn hold(&self) -> Hold<'_> {
        if matches!(self.pace, Pace::Speed(_)) {
            let mut holds = self.holds.lock();
            if holds.open == 0 {
                holds.since = Some(std::time::Instant::now());
            }
            holds.open += 1;
        }
        Hold { clock: self }
    }
}

impl norsty_core::clock::Clock for RunClock {
    fn now_ms(&self) -> i64 {
        Self::now_ms(self)
    }

    fn simulated(&self) -> bool {
        self.pace != Pace::Live
    }
}

/// An open hold on a clock; the clock runs again when the last one drops.
#[derive(Debug)]
pub struct Hold<'a> {
    clock: &'a RunClock,
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        if !matches!(self.clock.pace, Pace::Speed(_)) {
            return;
        }
        let mut holds = self.clock.holds.lock();
        holds.open = holds.open.saturating_sub(1);
        if holds.open == 0
            && let Some(since) = holds.since.take()
        {
            holds.total += since.elapsed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pace_parses() {
        assert_eq!(Pace::parse("live"), Ok(Pace::Live));
        assert_eq!(Pace::parse("fast"), Ok(Pace::Fast));
        assert_eq!(Pace::parse("10x"), Ok(Pace::Speed(10.0)));
        assert_eq!(Pace::parse("100"), Ok(Pace::Speed(100.0)));
        assert!(Pace::parse("0x").is_err() && Pace::parse("soon").is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn fast_time_jumps_to_the_wake_up() {
        let clock = RunClock::fast(1_000_000);
        let wall = std::time::Instant::now();
        clock.sleep(Duration::from_secs(86_400)).await;
        assert_eq!(clock.now_ms(), 1_000_000 + 86_400_000);
        clock.sleep_until(1_000_000).await;
        assert_eq!(clock.now_ms(), 1_000_000 + 86_400_000, "a past moment wakes at once");
        assert!(wall.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn fast_sleepers_wake_in_the_order_of_their_moments() {
        let clock = std::sync::Arc::new(RunClock::fast(0));
        let woke = std::sync::Arc::new(Mutex::new(Vec::new()));
        let mut tasks = Vec::new();
        for at in [5_000, 1_000, 3_000] {
            let (clock, woke) = (clock.clone(), woke.clone());
            tasks.push(tokio::spawn(async move {
                clock.sleep_until(at).await;
                woke.lock().push((at, clock.now_ms()));
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }
        assert_eq!(*woke.lock(), vec![(1_000, 1_000), (3_000, 3_000), (5_000, 5_000)]);
    }

    #[tokio::test]
    async fn a_speed_clock_runs_faster_and_stands_still_while_held() {
        let clock = RunClock::speed(0, 1000.0);
        tokio::time::sleep(Duration::from_millis(20)).await;
        let ran = clock.now_ms();
        assert!(ran >= 15_000, "1000x for 20 ms is at least 15 s, got {ran}");
        let held_at = {
            let _hold = clock.hold();
            let at = clock.now_ms();
            tokio::time::sleep(Duration::from_millis(30)).await;
            let after = clock.now_ms();
            assert!(after - at < 5_000, "held, the clock moved {} ms", after - at);
            after
        };
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(clock.now_ms() - held_at >= 15_000, "it runs again after the hold");
    }

    #[tokio::test]
    async fn a_speed_sleep_takes_its_share_of_wall_time() {
        let clock = RunClock::speed(0, 1000.0);
        let wall = std::time::Instant::now();
        clock.sleep(Duration::from_secs(60)).await;
        assert!(clock.now_ms() >= 60_000);
        assert!(wall.elapsed() < Duration::from_secs(1), "a minute at 1000x is 60 ms");
    }
}
