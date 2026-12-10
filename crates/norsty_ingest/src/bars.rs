//! Stock bars: raw 5m with the extended sessions, and raw daily bars.
//!
//! Intraday history is 5-minute bars since 2026-12-07 (plan P7.1b: 1m for a thousand
//! symbols over ten years is a billion rows; 5m is enough for intraday P&F). Files are one
//! per symbol and year (`bars/tf=5/year=YYYY/SYMBOL.parquet`); the store reads 1m trees
//! too where they exist. Each bar has
//! a `session` column: `pre` (04:00 to the open), `rth` (the regular session) or `post`
//! (the close plus four hours), from the trading calendar, so short days end at 17:00.
//! Prices are raw; splits and dividends live in their own tables.

use std::path::PathBuf;

use jiff::ToSpan;
use jiff::civil::Date;

use crate::IngestError;
use crate::client::DataClient;
use crate::jobs::JobDb;
use crate::layout::{Calendar, Layout, d, history_start, ny, ny_midnight, sip_end, utc_iso};
use crate::write::{
    compact, daily_lock, daily_recent_folded, daily_upsert, merge_write, raw_frame, write,
};

const DAILY_BATCH: usize = 100;
const TAIL_BATCH: usize = 100;
const TAIL_DAYS: usize = 5;
/// The width of the downloaded intraday bars, in minutes.
pub const INTRADAY: u32 = 5;

/// A bar as the source gives it (plan 6.11: the source's own shape stays in its crate).
pub type Raw = crate::source::BarRow;

/// Bars in `[start, end)` by New York days, all pages (the SIP history).
pub fn fetch(
    client: &DataClient,
    symbols: &[String],
    timeframe: &str,
    start: Date,
    end: Date,
) -> Result<Vec<Raw>, IngestError> {
    fetch_feed(client, symbols, timeframe, start, end, "sip")
}

/// Bars of one feed (`sip`, `iex`) in `[start, end)`, every page, from the source.
pub fn fetch_feed(
    client: &DataClient,
    symbols: &[String],
    timeframe: &str,
    start: Date,
    end: Date,
    feed: &str,
) -> Result<Vec<Raw>, IngestError> {
    let tf = match timeframe {
        "1Day" | "1d" => "1d",
        "1Min" | "1m" => "1m",
        other => other,
    };
    client
        .bars_source()
        .bar_rows(
            client,
            symbols,
            tf,
            &utc_iso(ny_midnight(start)),
            &utc_iso(sip_end(ny_midnight(end))),
            feed,
        )
        .map_err(crate::client::from_fetch)
}

/// The session of each bar (`pre` from 04:00 to 09:30, `rth` to the close, `post` to the
/// close plus four hours) by the calendar; bars outside, and on days the calendar does not
/// have, are dropped. Returns (row, NY year, session), sorted by symbol and time.
fn tag_sessions(bars: &[Raw], cal: &Calendar) -> Vec<(usize, i16, String)> {
    let tz = ny();
    let four = jiff::civil::time(4, 0, 0, 0);
    let open = jiff::civil::time(9, 30, 0, 0);
    let mut out: Vec<(usize, i64, i16, String)> = bars
        .iter()
        .enumerate()
        .filter_map(|(i, b)| {
            let t = crate::write::parse_ts(&b.t)?;
            let loc =
                jiff::Timestamp::from_second(t).ok()?.to_zoned_datetime(tz.clone()).datetime();
            let close = cal.close_time(loc.date())?;
            let end = loc.date().to_datetime(close).checked_add(4.hours()).ok()?;
            if loc.time() < four || loc >= end {
                return None;
            }
            let s = if loc.time() < open {
                "pre"
            } else if loc.time() < close {
                "rth"
            } else {
                "post"
            };
            Some((i, t, loc.date().year(), s.to_string()))
        })
        .collect();
    out.sort_by(|a, b| bars[a.0].symbol.cmp(&bars[b.0].symbol).then(a.1.cmp(&b.1)));
    out.into_iter().map(|(i, _, y, s)| (i, y, s)).collect()
}

/// Merges tagged rows into the per-symbol, per-year files.
fn write_minutes(
    layout: &Layout,
    bars: &[Raw],
    tagged: &[(usize, i16, String)],
) -> Result<usize, IngestError> {
    write_intraday(layout, bars, tagged, 1)
}

/// Merges tagged rows of `minutes` bars into their per-symbol, per-year files.
fn write_intraday(
    layout: &Layout,
    bars: &[Raw],
    tagged: &[(usize, i16, String)],
    minutes: u32,
) -> Result<usize, IngestError> {
    let mut groups: std::collections::BTreeMap<(&str, i16), (Vec<usize>, Vec<String>)> =
        std::collections::BTreeMap::new();
    for (i, y, s) in tagged {
        let g = groups.entry((bars[*i].symbol.as_str(), *y)).or_default();
        g.0.push(*i);
        g.1.push(s.clone());
    }
    let mut total = 0;
    for ((sym, year), (idx, ses)) in groups {
        let part = compact(bars, &idx, false, Some(ses));
        merge_write(&part, &layout.intraday(sym, year, minutes), &["ts"], &[], true)?;
        total += idx.len();
    }
    Ok(total)
}

pub fn minutes_of(layout: &Layout, cal: &Calendar, bars: &[Raw]) -> Result<usize, IngestError> {
    if bars.is_empty() {
        return Ok(0);
    }
    write_minutes(layout, bars, &tag_sessions(bars, cal))
}

/// Bars of `minutes` (5, 15, 60) into their own tree, with the same sessions.
pub fn intraday_of(
    layout: &Layout,
    cal: &Calendar,
    bars: &[Raw],
    minutes: u32,
) -> Result<usize, IngestError> {
    if bars.is_empty() {
        return Ok(0);
    }
    write_intraday(layout, bars, &tag_sessions(bars, cal), minutes)
}

// 1m history ---------------------------------------------------------------------------

/// Jobs by symbol (most traded first), newest year first.
pub fn plan_minutes(db: &JobDb, symbols: &[String], cutoff: Date) -> usize {
    let first = history_start().year();
    db.plan(
        "m1",
        symbols
            .iter()
            .flat_map(|s| (first..=cutoff.year()).rev().map(move |y| (s.clone(), y.to_string()))),
    )
}

pub fn minute_job(
    client: &DataClient,
    layout: &Layout,
    cal: &Calendar,
    symbol: &str,
    year: i16,
    cutoff: Date,
) -> Result<usize, IngestError> {
    let start = d(year, 1, 1).max(history_start());
    let end = d(year + 1, 1, 1).min(cutoff.checked_add(1.day()).unwrap_or(cutoff));
    if start >= end {
        return Ok(0);
    }
    intraday_of(layout, cal, &fetch(client, &[symbol.to_string()], "5Min", start, end)?, INTRADAY)
}

/// New trading days for many symbols at once.
pub fn minute_tail(
    client: &DataClient,
    layout: &Layout,
    cal: &Calendar,
    symbols: &[String],
    days: &[Date],
    progress: &dyn Fn(i64, i64),
) -> Result<usize, IngestError> {
    let windows: Vec<&[Date]> = days.chunks(TAIL_DAYS).collect();
    let batches: Vec<&[String]> = symbols.chunks(TAIL_BATCH).collect();
    let steps = (windows.len() * batches.len()) as i64;
    let (mut total, mut step) = (0, 0);
    for w in &windows {
        for b in &batches {
            let end = w[w.len() - 1].checked_add(1.day()).unwrap_or(w[w.len() - 1]);
            total += intraday_of(layout, cal, &fetch(client, b, "5Min", w[0], end)?, INTRADAY)?;
            step += 1;
            progress(step, steps);
        }
    }
    Ok(total)
}

// daily --------------------------------------------------------------------------------

pub fn daily_parts(layout: &Layout) -> PathBuf {
    layout.daily().with_file_name("_parts")
}

pub fn plan_daily(db: &JobDb, symbols: &[String]) -> usize {
    db.plan(
        "d1",
        symbols.chunks(DAILY_BATCH).enumerate().map(|(i, b)| (format!("b{i:04}"), b.join(","))),
    )
}

/// The daily history of delisted symbols, once (items `x…`, beside the `b…` batches).
pub fn plan_delisted(db: &JobDb, symbols: &[String]) -> usize {
    db.plan(
        "d1",
        symbols.chunks(DAILY_BATCH).enumerate().map(|(i, b)| (format!("x{i:04}"), b.join(","))),
    )
}

pub fn daily_job(
    client: &DataClient,
    layout: &Layout,
    item: &str,
    symbols: &str,
    cutoff: Date,
) -> Result<usize, IngestError> {
    let syms: Vec<String> = symbols.split(',').map(String::from).collect();
    let raw = fetch(
        client,
        &syms,
        "1Day",
        history_start(),
        cutoff.checked_add(1.day()).unwrap_or(cutoff),
    )?;
    write(&daily_parts(layout).join(format!("{item}.parquet")), &raw_frame(&raw), false)
}

/// Joins the batch files into `daily.parquet` once every batch is in.
pub fn daily_combine(layout: &Layout) -> Result<usize, IngestError> {
    let parts = daily_parts(layout);
    let mut files: Vec<PathBuf> = std::fs::read_dir(&parts)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "parquet"))
        .collect();
    if files.is_empty() {
        return Ok(0);
    }
    files.sort();
    let guard = daily_lock(&layout.daily())?;
    // The Terminal's recent bars go last: a batch that has the same bar wins over them.
    let recent = norsty_data::daily::recent_of(&layout.daily());
    if recent.is_file() {
        files.push(recent);
    }
    // One row per (symbol, ts): the first file that has it wins.
    let mut all = norsty_data::pq::read_many(&files, None, &[])?;
    all = all.take(&(0..all.len()).rev().collect::<Vec<_>>());
    let n = write(&layout.daily(), &all.dedup_last(&["symbol", "ts"], &[]), false)?;
    daily_recent_folded(&layout.daily())?;
    drop(guard);
    if let Err(e) = std::fs::remove_dir_all(&parts) {
        tracing::warn!(error = %e, dir = %parts.display(), "daily batches not removed");
    }
    Ok(n)
}

/// Everything the old daily file had, plus the universe.
pub fn daily_symbols(layout: &Layout, universe: &[String]) -> Result<Vec<String>, IngestError> {
    let mut s: std::collections::BTreeSet<String> = universe.iter().cloned().collect();
    norsty_data::daily::scan(&layout.daily(), Some(&["symbol"]), &[], |f| {
        s.extend(f.strs("symbol").into_iter().flatten());
        Ok(())
    })?;
    Ok(s.into_iter().collect())
}

/// Re-fetches `[start, end]` for every symbol and upserts into `daily.parquet`, folding in
/// the Terminal's recent bars (the fetched ones win).
pub fn daily_tail(
    client: &DataClient,
    layout: &Layout,
    symbols: &[String],
    start: Date,
    end: Date,
) -> Result<usize, IngestError> {
    let mut raw = Vec::new();
    for b in symbols.chunks(DAILY_BATCH) {
        raw.extend(fetch(client, b, "1Day", start, end.checked_add(1.day()).unwrap_or(end))?);
    }
    daily_upsert(&layout.daily(), &raw_frame(&raw))?;
    Ok(raw.len())
}

// IEX -----------------------------------------------------------------------------------

/// The IEX history of `symbols` (what the free plan's live feed sees) into the IEX tree of
/// `layout` (`Layout::with_feed("iex")`): daily bars from `since`, and with `minutes` the
/// minute bars of the years from `since` on. A strategy with `Uses: … the IEX feed`
/// backtests on these. Returns (daily bars, minute bars).
pub fn iex_history(
    client: &DataClient,
    layout: &Layout,
    cal: &Calendar,
    symbols: &[String],
    since: Date,
    minutes: bool,
) -> Result<(usize, usize), IngestError> {
    let today = crate::layout::ny_day(jiff::Timestamp::now());
    let end = today.checked_add(1.day()).unwrap_or(today);
    let mut raw = Vec::new();
    for b in symbols.chunks(DAILY_BATCH) {
        raw.extend(fetch_feed(client, b, "1Day", since, end, "iex")?);
    }
    // Under the daily lock, as every other writer of the daily file.
    daily_upsert(&layout.daily(), &raw_frame(&raw))?;
    let mut mins = 0;
    if minutes {
        for sym in symbols {
            for y in since.year()..=today.year() {
                let a = d(y, 1, 1).max(since);
                let z = d(y + 1, 1, 1).min(end);
                if a < z {
                    mins += minutes_of(
                        layout,
                        cal,
                        &fetch_feed(client, std::slice::from_ref(sym), "1Min", a, z, "iex")?,
                    )?;
                }
            }
        }
    }
    Ok((raw.len(), mins))
}
