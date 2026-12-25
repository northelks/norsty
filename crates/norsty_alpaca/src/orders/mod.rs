//! The order path: everything between "a strategy wants this order" and the broker, with the
//! guards that must hold before any order leaves the machine.
//!
//! - [`limits`]: hard limits outside the strategies (order value, position, daily loss,
//!   orders a minute, allowed symbols), per named account.
//! - [`path::OrderPath`]: the halt (a file, so `norsty halt` works with nothing else running),
//!   no order to a live account, idempotent client order ids ([`ids`]), purchases sent with
//!   their stop at the broker, reconciliation on start, and the journal of every step.
//! - [`broker::Broker`]: what the path needs from a broker; Alpaca's is [`crate::Trading`].

pub mod accounts;
pub mod broker;
pub mod ids;
pub mod journal;
pub mod limits;
pub mod path;

pub use broker::{Broker, BrokerOrder, OrderKind, OrderRequest, Position, Side};
pub use limits::Limits;
pub use path::{AccountConf, OrderPath, Placed, Refusal, Venue};
