//! The local market data store under `data/`, and the downloads that fill it.
//!
//! - [`store`]: what the charts and the backtests read: bars of any width, splits,
//!   dividends, the most traded stocks of each month;
//! - [`layout`], [`daily`], [`bars`], [`meta`]: the files and who writes them ([`pq`] is
//!   Parquet itself);
//! - [`news`]: the news of the stocks asked about, cleaned of markup and invisible characters;
//! - [`ingest`]: the two downloads of the whole market;
//! - [`quality`]: `norsty data doctor`; [`demo`]: the made-up market.
//!
//! ```no_run
//! use norsty_data::Store;
//!
//! let store = Store::open("data");
//! println!("{:?}", store.splits("NVDA"));
//! ```

pub mod bars;
pub mod calendar;
mod clean;
pub mod daily;
pub mod demo;
pub mod ingest;
pub mod layout;
pub mod meta;
mod minutes;
pub mod news;
pub mod pq;
pub mod quality;
pub mod store;

pub use layout::Layout;
pub use store::{Adjust, SessionSel, Store, StoreError};
