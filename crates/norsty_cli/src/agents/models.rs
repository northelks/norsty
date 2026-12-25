//! The models behind the LLM functions: Claude through the `claude` CLI on the user's
//! subscription, with the answers cached.

use std::sync::Arc;

use norsty_agents::lfn::cache::{Cache, Mode};
use norsty_agents::lfn::model::ClaudeCli;
use norsty_agents::lfn::{ModelClass, Runner};

/// The Smart class.
pub const SMART: &str = "claude-opus-5-5";
/// The Fast class.
pub const FAST: &str = "claude-haiku-5-5";

/// The runner of the CLI and MCP: the cache and log in `data/state.db`.
pub fn runner(mode: Mode) -> anyhow::Result<Runner> {
    runner_at(&crate::api::config::Settings::load().data, mode)
}

/// The runner over the store at `data`, with the user's words to each function.
pub fn runner_at(data: &std::path::Path, mode: Mode) -> anyhow::Result<Runner> {
    Ok(runner_with(Cache::open(data)?, mode)?
        .with_instructions(crate::api::detail::instructions(data)))
}

/// The same models over another cache (a run's journal for a replay).
pub fn runner_with(cache: Cache, mode: Mode) -> anyhow::Result<Runner> {
    let data = crate::api::config::Settings::load().data;
    Ok(Runner::new(cache, mode)
        .with_model(ModelClass::Smart, Arc::new(ClaudeCli::new(SMART)))
        .with_model(ModelClass::Fast, Arc::new(ClaudeCli::new(FAST)))
        .with_log(&data)?)
}
