//! The core's services as a library (plan stage A2): one method of [`Api`] per answer the
//! Terminal and Claude ask for, each returning a type of `norsty_proto`. The `norsty` CLI
//! is a thin shell over it (arguments in, a call, JSON out), and `norsty serve` (A3) and MCP
//! (A4) call the same methods. Errors are `anyhow` here; `serve` maps them to
//! `norsty_proto::ErrorKind` at its edge.

pub mod account;
pub mod agents;
pub mod bars;
pub mod breadth;
pub mod control;
pub mod data;
pub mod events;
pub mod gates;
pub mod memory;
pub mod paths;
pub mod programs;
pub mod research;
pub mod shape_map;
pub mod shapes;
pub mod tools;
pub mod writing;

use std::path::Path;

use norsty_core::config::Settings;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// The services over one store, with the settings (keys, hosts) they need.
#[derive(Debug, Clone)]
pub struct Api {
    settings: Settings,
}

impl Api {
    #[must_use]
    pub const fn new(settings: Settings) -> Self {
        Self { settings }
    }

    /// The settings of this process: the environment and `.env`.
    #[must_use]
    pub fn load() -> Self {
        Self::new(Settings::load())
    }

    /// The store's root (`NORSTY_DATA`).
    #[must_use]
    pub fn data(&self) -> &Path {
        &self.settings.data
    }

    #[must_use]
    pub const fn settings(&self) -> &Settings {
        &self.settings
    }
}

/// A core type into the proto type of the same wire shape. The golden tests of
/// `norsty_proto` hold the shapes equal; a field that drifts fails here, not in a client.
fn convert<T: Serialize, U: DeserializeOwned>(value: &T) -> anyhow::Result<U> {
    Ok(serde_json::from_value(serde_json::to_value(value)?)?)
}

/// Now on the wall clock, epoch ms: the views show what is known now.
fn now_ms() -> i64 {
    norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock)
}

/// Now on the wall clock: the store's downloads and freshness are about the real day.
fn wall_now() -> jiff::Timestamp {
    jiff::Timestamp::from_millisecond(now_ms()).unwrap_or(jiff::Timestamp::UNIX_EPOCH)
}
