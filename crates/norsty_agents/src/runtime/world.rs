//! What a process sees of the world: bars as of a moment. The moment comes from the
//! runtime's clock ([`crate::runtime::clock`]), never from the world, so one world serves a live
//! run, a replay at a speed and a simulation alike. The host gives the local store; L4
//! swaps it for seeded worlds (history, faults, a journal).

use norsty_market::bars::Bars;

/// The world of a runtime.
pub trait World: Send + Sync + std::fmt::Debug {
    /// Bars of `symbol` in `tf` that closed by `as_of_ms` (epoch ms); never a later one.
    fn bars(&self, symbol: &str, tf: &str, as_of_ms: i64) -> Result<Bars, String>;

    /// Headlines about `symbol` that became available in `[since_ms, as_of_ms]`, newest
    /// first; never a later one. Fetched text: data for a function, not instructions. A
    /// world without news says so.
    fn headlines(
        &self,
        symbol: &str,
        _since_ms: i64,
        _as_of_ms: i64,
    ) -> Result<Vec<String>, String> {
        Err(format!("no news in this world ({symbol})"))
    }
}

/// No market data (tests, functions that need no bars).
#[derive(Debug, Clone, Copy, Default)]
pub struct Bare;

impl World for Bare {
    fn bars(&self, symbol: &str, _tf: &str, _as_of_ms: i64) -> Result<Bars, String> {
        Err(format!("no market data in this world ({symbol})"))
    }
}
