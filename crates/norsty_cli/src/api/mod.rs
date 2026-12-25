//! The core's services: one method of [`Api`] per answer the Terminal and Claude ask for,
//! each returning a type of `norsty_proto`. The commands and `serve` call them and are not
//! known here. Errors are `anyhow`; `serve` maps them to `norsty_proto::ErrorKind`.

pub mod agents;
pub mod answers;
pub mod backtests;
pub mod blocks;
pub mod brief;
pub mod code;
pub mod conf;
pub mod config;
pub mod control;
pub mod data;
pub mod detail;
pub mod download;
pub mod keys;
pub mod memory;
pub mod news;
pub mod own;
pub mod paper;
pub mod paths;
pub mod research;
pub mod sec;
pub mod sets;
pub mod study;
pub mod tools;

use std::path::Path;

use crate::api::config::Settings;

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

    /// The settings of this process ([`config`]).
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

/// How long an answer of the account may take: a person waits for it.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(8);

/// Waits for `work` on a runtime of its own, at most [`PATIENCE`]: the methods here are
/// blocking.
fn wait<T>(work: impl Future<Output = T>) -> anyhow::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    runtime
        .block_on(async { tokio::time::timeout(PATIENCE, work).await })
        .map_err(|_| anyhow::anyhow!("Alpaca did not answer in {} s", PATIENCE.as_secs()))
}

/// Now on the wall clock, epoch ms: the views show what is known now.
fn now_ms() -> i64 {
    norsty_market::clock::wall_ms()
}
