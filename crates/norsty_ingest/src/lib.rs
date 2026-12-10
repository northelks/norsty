//! The data download: everything a user's
//! Alpaca login can bring into the local store, resumable, paced and under the tray's
//! control.
//!
//! - [`runner`]: one run: calendar and assets once a day, the backfill planned once and
//!   worked through in waves, and the daily update whenever due.
//! - [`bars`]: raw 5m stock bars with their sessions and raw daily bars; [`news`]: the news
//!   archive with full text, cleaned; [`corp`]: splits and dividends; [`meta`]: the calendar,
//!   assets and the universe.
//! - [`control`], [`jobs`]: the status and control files shared with the API, the job list
//!   and watermarks in SQLite; [`source`]: the trait the broker crate's download implements;
//!   [`client`]: the source's REST API (its [`client::Endpoint`]
//!   from the broker crate) with pacing, retries and pages;
//!   [`write`]: atomic Parquet upserts; [`report`]: the run report.

#![expect(
    clippy::disallowed_methods,
    reason = "the download runs on the wall clock: it fetches what exists now, never as of a past moment"
)]

pub mod bars;
pub mod client;
pub mod control;
pub mod corp;
pub mod jobs;
pub mod layout;
pub mod meta;
pub mod news;
pub mod report;
pub mod runner;
pub mod source;
pub mod web;
pub mod write;

#[derive(Debug, thiserror::Error)]
pub enum IngestError {
    #[error("store: {0}")]
    Store(#[from] norsty_data::StoreError),
    #[error("jobs: {0}")]
    Jobs(#[from] rusqlite::Error),
    #[error("stopped")]
    Stopped,
    #[error("{0}")]
    Other(String),
}

/// One run of the download, as the Terminal or a person starts it: `None` when another
/// process holds the lock. With `with_parent` the run stops when the process that started it
/// exits (the Terminal, plan 11.13).
pub fn run(
    settings: &norsty_core::config::Settings,
    endpoint: client::Endpoint,
    backfill: bool,
    with_parent: bool,
) -> Result<Option<String>, IngestError> {
    let layout = layout::Layout::new(&settings.data);
    let mut control = control::Control::new(&layout.meta());
    if with_parent {
        control.stop_with_parent();
    }
    let control = std::sync::Arc::new(control);
    if !control.acquire() {
        return Ok(None);
    }
    let client = client::DataClient::new(endpoint, Some(control.clone()))?;
    let db = jobs::JobDb::open(&layout.meta().join("ingest.db"))?;
    let mut r = runner::Runner::new(layout, control.clone(), client, db);
    let state = r.run(backfill);
    control.release();
    Ok(Some(state))
}
