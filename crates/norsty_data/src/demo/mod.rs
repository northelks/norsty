//! The demo market (M2): a made-up market in the store's own layout, so the first backtest
//! runs before any download and without an account. Nothing here is a real price: every
//! series is drawn from a seeded model and the store says so (`meta/demo.json`).
//!
//! The model: a market factor that switches between calm bull, choppy and bear regimes
//! (Markov, with their own drift and volatility), a factor per sector, each symbol's own
//! noise with volatility clustering (GARCH(1,1)), gaps at four report days a year, and
//! volume that rises with the size of the move. Exchange days follow the NYSE rules
//! (weekends, the fixed and floating holidays with their observed days, Good Friday,
//! early closes), so calendars, charts and the time rules see a market that behaves
//! like one. One split and quarterly dividends are there for the adjustments.
//!
//! Same seed, same market: `build(dir, &Spec::default())` twice gives the same files. Every
//! day draws from its own seeded stream, so a demo built later (it runs to the day before
//! the played one) keeps every earlier day as it was and only adds the new ones. The last
//! forty days also have 1-minute bars (with half an hour of pre-market and after-hours) that
//! open, close and reach the high and low of their daily bar.

mod draw;
mod files;
mod minutes;
mod series;
mod symbols;

use std::path::Path;

use jiff::civil::{Date, date};
use norsty_market::sessions::days;
use serde::Serialize;

use minutes::minute_bars;
use series::{World, series};
use symbols::SYMS;

/// What to make.
#[derive(Debug, Clone)]
pub struct Spec {
    pub seed: u64,
    pub start: Date,
    pub end: Date,
}

impl Default for Spec {
    /// From 2016 to the exchange day before the played one.
    fn default() -> Self {
        let play = play_day(norsty_market::clock::wall());
        Self { seed: 13, start: date(2016, 1, 4), end: day_before(play) }
    }
}

/// Where the play of the demo's day starts, New York time.
pub const PLAY_FROM: (i8, i8) = (11, 0);

/// The day the demo plays at `now`: the newest exchange day that had reached [`PLAY_FROM`],
/// so no order or bar of the demo is dated later than the clock on the wall.
pub fn play_day(now: i64) -> Date {
    let z = norsty_market::time::zoned(now);
    let today = z.date();
    let begun = (z.hour(), z.minute()) >= PLAY_FROM;
    let from = today.saturating_sub(jiff::Span::new().days(10));
    days(from, today).into_iter().rev().find(|d| *d < today || begun).unwrap_or(today)
}

/// The exchange day before `day`.
pub fn day_before(day: Date) -> Date {
    let from = day.saturating_sub(jiff::Span::new().days(10));
    let to = day.saturating_sub(jiff::Span::new().days(1));
    days(from, to).last().copied().unwrap_or(to)
}

/// The generator's version: a demo built by another one is built again.
pub const GENERATOR: u32 = 4;

/// The file of the session the demo plays as today (the feed on a demo store): 1-minute
/// bars of the exchange day after the demo's last, kept out of the bars so that day's
/// daily bar forms from its minutes as they are played.
pub const TODAY: &str = "meta/demo-today.parquet";

/// The demo's stocks (its ETFs left out): the names whose SEC data ships with it.
pub fn stocks() -> Vec<&'static str> {
    SYMS.iter().filter(|s| !s.etf).map(|s| s.t).collect()
}

/// The exchange day after `day`.
pub fn next_day(day: Date) -> Date {
    let from = day.saturating_add(jiff::Span::new().days(1));
    let to = day.saturating_add(jiff::Span::new().days(10));
    days(from, to).first().copied().unwrap_or(from)
}

/// How many of the last days get 1-minute bars.
pub const MINUTE_DAYS: usize = 40;

/// What was made.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub symbols: usize,
    pub days: usize,
    pub bars: usize,
    pub dividends: usize,
    pub splits: usize,
    pub seed: u64,
    pub start: String,
    pub end: String,
}

/// Makes the demo market in `dir` (a store: `bars/`, `meta/`), replacing what was there.
pub fn build(dir: &Path, spec: &Spec) -> Result<Summary, String> {
    let mut all = days(spec.start, spec.end);
    let closed = all.len();
    // The session played as today, drawn by the same model as one more day.
    let play = next_day(spec.end);
    all.push(play);
    let world = World::new(spec.seed, all);

    let (mut past, mut today) = (Vec::new(), Vec::new());
    let mut dividends = Vec::new();
    for symbol in &SYMS {
        let (days, paid) = series(symbol, &world);
        dividends.extend(paid);
        for (i, day) in days.into_iter().enumerate() {
            if i == closed {
                today.push(day);
            } else {
                past.push((i + MINUTE_DAYS >= closed, day));
            }
        }
    }
    past.sort_by_key(|(_, bar)| (bar.symbol, bar.day));
    let recent = past.iter().filter(|(minutes, _)| *minutes).map(|(_, bar)| bar);
    let minutes = minute_bars(recent, spec.seed);

    files::clear(dir)?;
    files::daily(dir, &past.iter().map(|(_, bar)| bar).collect::<Vec<_>>())?;
    files::minutes(dir, &minutes)?;
    files::today(dir, &minute_bars(&today, spec.seed))?;
    files::reference(dir, &mut dividends, &world.days)?;
    let summary = Summary {
        symbols: SYMS.len(),
        days: closed,
        bars: past.len() + minutes.len(),
        dividends: dividends.len(),
        splits: 1,
        seed: spec.seed,
        start: spec.start.to_string(),
        end: spec.end.to_string(),
    };
    let note = serde_json::json!({
        "what": "the Norsty demo market: made up by a seeded model, not real prices",
        "generator": GENERATOR,
        "summary": summary,
        "today": play.to_string(),
    });
    serde_json::to_vec_pretty(&note).map_err(|e| e.to_string()).and_then(|text| {
        std::fs::write(dir.join("meta/demo.json"), text).map_err(|e| e.to_string())
    })?;
    Ok(summary)
}

/// Whether `dir` holds the demo market.
pub fn is_demo(dir: &Path) -> bool {
    dir.join("meta/demo.json").exists()
}

/// The last day of the demo in `dir`, if it is one.
pub fn built_to(dir: &Path) -> Option<Date> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("meta/demo.json")).ok()?).ok()?;
    v["summary"]["end"].as_str()?.parse().ok()
}

/// Builds the demo in `dir` when it is missing or was made for another played day; the
/// state beside the bars (journals) is kept. `Some` when it was built.
pub fn ensure(dir: &Path) -> Result<Option<Summary>, String> {
    let spec = Spec::default();
    let same = std::fs::read(dir.join("meta/demo.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v["generator"].as_u64() == Some(u64::from(GENERATOR)));
    if same && built_to(dir).is_some_and(|e| e == spec.end) {
        return Ok(None);
    }
    build(dir, &spec).map(Some)
}
