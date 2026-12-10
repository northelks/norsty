//! Deterministic simulation: Lab's engine (plan L4).
//!
//! The runtime's clock, feed and models are swappable worlds, seeded, so the same agent
//! code runs on history, on synthetic series with faults and on a recorded journal, and the
//! same seed gives the same run to the bit.
//!
//! - [`market`]: synthetic markets: bars that build a given token string exactly, random
//!   walks, markets drawn from token n-gram odds, and a column made a box longer or shorter.
//! - [`world`]: [`world::SimWorld`], bars by symbol on a virtual clock, with dropped-stream
//!   windows.
//! - [`model`]: [`model::Seeded`], a model with seeded latency, failures and bad answers.
//! - [`sim`]: [`sim::simulate`] runs agents on a paused tokio clock and returns the journal.
//! - [`scenario`]: synthetic P&F cases as unit tests of a strategy.
//! - [`experiment`]: knockouts of a block and the perturbation test.
//!
//! History (the old backtest) is one world among them: `norsty_backtest::run` over stored
//! bars; the emulator is another (`norsty_backtest::emu`).

pub mod experiment;
pub mod market;
pub mod model;
pub mod scenario;
pub mod sim;
pub mod world;
