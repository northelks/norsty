//! The local market data store under `data/`, read only.
//!
//! - [`store`]: bars (daily, weekly, intraday built from 1m), splits, dividends, the
//!   universe and the calendar, functions over Parquet columns ([`pq`]).
//! - [`cache`]: daily bars of a symbol as an Arrow IPC file opened with `memmap2`, so a
//!   chart or a backtest starts without a query.

pub mod cache;
pub mod calendar;
pub mod daily;
pub mod demo;
pub mod news;
pub mod pq;
pub mod quality;
pub mod store;

pub use store::{Adjust, SessionSel, Store, StoreError};
