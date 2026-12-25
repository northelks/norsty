//! What a market is, with no files, no network and no keys: every other crate may use it.
//!
//! - [`time`]: epoch seconds and New York time (`jiff` for zones and DST).
//! - [`bars`]: columnar OHLCV bars.
//! - [`clock`]: the one source of "now": the wall clock, or one moved by hand.
//! - [`sessions`]: the exchange's days, holidays and hours.
//! - [`signals`]: momentum and volatility on a series of closes.
//! - [`mod@ticker`]: what a ticker looks like.
//!
//! ```
//! use norsty_market::signals;
//!
//! let closes: Vec<f64> = (1..=300).map(f64::from).collect();
//! // The return over 231 days, the newest 21 left out.
//! let score = signals::momentum(&closes, 231, 21);
//! assert!(score.is_some_and(|score| score > 0.0));
//! ```

pub mod bars;
pub mod clock;
pub mod sessions;
pub mod signals;
pub mod ticker;
pub mod time;

pub use bars::{Bar, Bars, Tf};
pub use clock::{Clock, SimClock, SystemClock};
pub use ticker::ticker;

/// History from this New York day on is held out: research and the agents that suggest
/// strategies never see it, so a finished idea has a period left to be checked on.
pub const HELD_OUT_FROM: &str = "2024-01-01";
