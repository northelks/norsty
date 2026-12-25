//! The typed contract between the core and its two clients, the Terminal and Claude over
//! MCP: [`methods`] pairs every method of `norsty serve` with its question and its answer,
//! [`feed::Event`] is every message it sends by itself, [`ErrorKind`] every kind of failure.
//! The field names on the wire are in `docs/design/api.md`; the Rust names are full words.
//!
//! ```
//! use norsty_proto::methods::{DataBars, Method};
//!
//! assert_eq!(DataBars::NAME, "data.bars");
//! ```

pub mod agents;
pub mod control;
pub mod data;
pub mod error;
pub mod feed;
pub mod functions;
pub mod methods;
pub mod paper;
pub mod params;
pub mod research;
pub mod strategies;
pub mod tools;

pub use error::{Error, ErrorKind};
