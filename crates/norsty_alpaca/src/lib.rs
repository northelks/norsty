//! Alpaca, the only broker and data source of Norsty.
//!
//! - [`market`]: the read-only client (market data, the asset list, the balance), rate
//!   limited, with retries.
//! - [`download`]: the bulk download's endpoint (`norsty_ingest` names no broker).
//! - [`trading`]: the Trading API as the order path's `Broker` and the [`contract`] beyond
//!   it (paper and live: one client, two base URLs); only the order path with its guards
//!   holds one.
//! - [`mock`]: the mocked Alpaca API every test and drill runs against; [`conformance`]: the
//!   suite of checks and fault drills over the client on the mock.
//! - [`stream`]: the market data stream.
//!
//! Orders never reach a real account from tests: they use [`mock::MockAlpaca`].

pub mod conformance;
pub mod contract;
pub mod download;
pub mod market;
pub mod mock;
pub mod stream;
pub mod trading;

/// The read-only client under its old name.
pub use market as alpaca;

/// What went wrong talking to a broker.
#[derive(Debug, thiserror::Error)]
pub enum BrokerError {
    #[error("{0} is not configured (no keys)")]
    NotConfigured(&'static str),
    #[error("{status}: {message}")]
    Http { status: u16, message: String },
    #[error("network: {0}")]
    Network(String),
    #[error("refused: {0}")]
    Refused(String),
}
