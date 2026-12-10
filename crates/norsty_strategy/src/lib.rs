//! The strategy driver.
//!
//! A strategy implements [`Strategy`] (a DSL program does, through `norsty_dsl`): the [`Driver`] keeps its P&F chart
//! bar by bar and calls it on every closed bar, on every new column and on every chapter-3
//! event, each at the bar it became known. A strategy answers with a target position; how
//! that target becomes orders (backtest, emulator, Alpaca paper) is decided outside.
//!
//! An LLM function a strategy calls (`norsty_lfn`) is pinned and cached: a run on history
//! replays its answers from the cache and never asks about a bar it has not reached.
//! Programs are written by agents in the DSL; they run only through the driver.

pub mod driver;

pub use driver::{ChartSpec, Ctx, Decision, Driver, Step, Strategy, Trace, run};
