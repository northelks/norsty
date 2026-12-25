//! Alpaca, the only broker and data source of Norsty.
//!
//! - [`orders`]: the order path: hard limits, the halt, idempotent ids, reconciliation. Every
//!   order goes through it.
//! - [`Http`]: signed requests, under every client here.
//! - [`Client`]: the client of the downloads, paced and retried; [`download`]: what the local
//!   store asks through it.
//! - [`Trading`]: the account and its orders; only the order path with its guards sends one.
//! - [`Live`]: what the screens show now; [`stream`]: trades and minute bars as they happen.
//!
//! ```
//! use norsty_alpaca::orders::limits::Limits;
//!
//! let limits = Limits { allowed_symbols: vec!["AAPL".to_owned()], ..Limits::default() };
//! // 3 shares at $200, a position of $600 after it, a quiet day, no order in the last minute.
//! assert!(limits.check("AAPL", 3.0, 200.0, 600.0, 0.0, 0, false).is_ok());
//! assert!(limits.check("MSFT", 3.0, 200.0, 600.0, 0.0, 0, false).is_err());
//! ```

mod client;
pub mod download;
mod http;
mod live;
pub mod orders;
pub mod stream;
mod trading;

pub use client::{Access, Client};
pub use http::{Http, tls};
pub use live::Live;
pub use trading::{Account, Trading};

/// What went wrong talking to Alpaca.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("{status}: {message}")]
    Http { status: u16, message: String },
    #[error("network: {0}")]
    Network(String),
    #[error("unexpected answer: {0}")]
    Shape(String),
}
