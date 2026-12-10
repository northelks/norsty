//! The order path (M4.1): everything between "a strategy or a person wants this order" and
//! the broker, with the guards that must hold before any order leaves the machine.
//!
//! - [`limits`]: hard limits outside the language (order value, position, daily loss,
//!   orders a minute, allowed symbols), per named account.
//! - [`path::OrderPath`]: the halt (a file, so `norsty halt` works with nothing else running),
//!   the typed confirmation of a live version, the clock check, idempotent client order ids
//!   ([`ids`]), entries sent with their stop at the broker (bracket or OTO), trailing by
//!   replacing the stop, reconciliation on start, and the journal of every step.
//! - [`broker::Broker`]: what the path needs from a broker; Alpaca's implementation, the
//!   mocked API and the fault drills live in `norsty_alpaca` (plan 13.9). Tests never reach
//!   a real paper or live account.
//! - [`invariants`]: checks over the journal and the broker's state (no two orders for one
//!   intent, every position has a stop at the broker, no order after a halt).

pub mod accounts;
pub mod broker;
pub mod ids;
pub mod invariants;
pub mod journal;
pub mod limits;
pub mod path;

pub use broker::{
    Broker, BrokerOrder, OrderClass, OrderRequest, OrderType, Position, Side, TimeInForce,
};
pub use limits::Limits;
pub use path::{AccountConf, OrderPath, Placed, Refusal, Venue};

/// Whether this build may open positions on a live account (plan 7.0, 2026-11-29: Alpaca is
/// emu and paper only for now). Off unless built with the `live` feature, which no binary
/// enables; only the mocked-API tests turn it on. Closing orders, the halt, cancels and stop
/// moves stay open, so a live position can always be got out of.
pub const LIVE_UNLOCKED: bool = cfg!(feature = "live");
