//! The backtest of strategies in Rust on a group of stocks, on bars of 5 minutes to a day.
//!
//! [`market::Market`] is the group's history as it was known; [`portfolio::run`] walks its
//! days: the strategy decides after a close, the orders fill at the next open and pay
//! Alpaca's fees ([`costs`]) and slippage. A decision never trades on the day that made it.
//! [`strategies`] holds the strategies themselves, [`ledger`] every variant tried, so the
//! best of them is judged with the deflated Sharpe.

pub mod asked;
pub mod costs;
pub mod ledger;
pub mod market;
pub mod portfolio;
pub mod prelude;
pub mod reference;
pub mod stats;
pub mod strategies;
pub mod weights;

use serde::{Deserialize, Serialize};

/// Which fees fills pay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Fees {
    /// Alpaca's US stock fees on the fill's day.
    Alpaca,
    /// None (to isolate other effects).
    None,
}

/// Whether positions are in whole shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shares {
    Whole,
    Fractional,
}
