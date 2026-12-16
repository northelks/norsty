//! The typed contract between the core and its two clients, the Terminal and Claude over
//! MCP (plan stage A1): every answer of `norsty data …`, every message of the feed, and
//! the error kinds. The field names on the wire are today's (`docs/design/api.md`); the Rust
//! names are full words. Golden files of today's answers (`tests/golden/`) are parsed into
//! these types and written back unchanged, so moving a producer onto them changes no shape.
//!
//! Payloads the core owns and that are still open (a trace step's pattern, a gate's details,
//! a fact's value, an eval report, the atlas report, Alpaca's account objects) stay
//! `serde_json::Value` until their producer moves into `norsty_api` (A2).

pub mod agents;
pub mod control;
pub mod data;
pub mod error;
pub mod feed;
pub mod gates;
pub mod paper;
pub mod params;
pub mod programs;
pub mod research;
pub mod tools;

pub use error::{Error, ErrorKind};
