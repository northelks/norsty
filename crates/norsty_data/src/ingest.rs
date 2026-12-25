//! The two downloads of `norsty ingest`. Both fetch what the files lack and end; stopped
//! halfway, they go on from there the next time.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::{ToSpan, civil::Date};
use norsty_alpaca::Client;
use norsty_market::time::ny_date;

use crate::{
    bars,
    calendar::Calendar,
    daily::{self, Rows},
    layout::{DAILY, Layout},
    meta, pq,
    store::StoreError,
};

/// Alpaca's history starts here.
pub const HISTORY_START: Date = Date::constant(2016, 1, 1);
/// The width of the intraday bars of [`minutes`].
pub const INTRADAY: u32 = 5;
/// Symbols in one request.
const BATCH: usize = 100;
/// Whole histories written to the files at once: a stop loses at most this many.
const HISTORIES: usize = 1000;
/// The last days are asked again: late trades and corrections.
const AGAIN: i64 = 7;
/// Years of one symbol, or a few days of a hundred, written to the files at once.
const PIECES: usize = 8;

/// Tells the user what is being done.
pub type Say<'a> = &'a dyn Fn(&str);

fn days_before(day: Date, days: i64) -> Date {
    day.saturating_sub(days.days())
}

fn next(day: Date) -> Date {
    day.saturating_add(1.day())
}

/// The daily bars, splits and dividends of the whole market up to the last closed day, with
/// the calendar and the asset list. Stocks that left the exchange are included.
pub fn daily(client: &Client, layout: &Layout, say: Say<'_>) -> Result<(), StoreError> {
    say("the trading calendar and the asset list");
    meta::refresh_calendar(client, layout)?;
    meta::refresh_assets(client, layout)?;
    let last = Calendar::load(layout)?
        .last_closed(norsty_market::clock::wall())
        .ok_or_else(|| StoreError::BadRequest("the calendar has no closed day".to_owned()))?;
    let stored = first_and_last(layout, None)?;
    let newest = stored.values().map(|(_, last)| *last).max();
    let since = newest.map_or(HISTORY_START, |day| days_before(day, AGAIN));

    say("splits and dividends");
    let actions = layout.meta("splits").exists() && layout.meta("dividends").exists();
    let start = if actions { days_before(since, 30) } else { HISTORY_START };
    meta::refresh_actions(client, layout, start)?;

    let (known, new): (Vec<_>, Vec<_>) =
        meta::assets(layout)?.into_iter().partition(|a| stored.contains_key(&a.row.symbol));
    let known: Vec<String> = known
        .into_iter()
        .filter(|a| a.active || a.inactive_since.is_some_and(|day| day >= since))
        .map(|a| a.row.symbol)
        .collect();
    let new: Vec<String> =
        new.into_iter().filter(meta::Asset::has_prices).map(|a| a.row.symbol).collect();
    if !known.is_empty() {
        say(&format!("daily bars of {} stocks since {since}", known.len()));
        fetch_daily(client, layout, &known, since, last)?;
    }
    for (i, some) in new.chunks(HISTORIES).enumerate() {
        say(&format!(
            "the daily history of {} of {} new stocks",
            i * HISTORIES + some.len(),
            new.len()
        ));
        fetch_daily(client, layout, some, HISTORY_START, last)?;
    }
    say(&format!("daily bars are complete up to {last}"));
    Ok(())
}

fn fetch_daily(
    client: &Client,
    layout: &Layout,
    symbols: &[String],
    from: Date,
    last: Date,
) -> Result<(), StoreError> {
    let batches: Vec<&[String]> = symbols.chunks(BATCH).collect();
    let mut rows = Vec::new();
    for batch in client.parallel(&batches, |some| client.bars(some, DAILY, from, next(last))) {
        rows.extend(batch?);
    }
    Ok(daily::upsert(layout, &bars::daily_frame(&rows.iter().collect::<Vec<_>>()))?)
}

/// The first and last stored day of each symbol's daily bars.
fn first_and_last(
    layout: &Layout,
    symbols: Option<&[String]>,
) -> Result<HashMap<String, (Date, Date)>, StoreError> {
    let years = daily::scan(layout, &Rows { symbols, ..Rows::default() }, &[], |f| {
        let mut out: HashMap<String, (i64, i64)> = HashMap::new();
        let names = f.texts("symbol");
        for (symbol, time) in names.iter().zip(f.i64s("ts")) {
            let (Some(symbol), Some(time)) = (symbol, time) else { continue };
            match out.get_mut(symbol) {
                Some(range) => *range = (range.0.min(time), range.1.max(time)),
                None => {
                    out.insert(symbol.to_owned(), (time, time));
                }
            }
        }
        out
    })?;
    let mut all: HashMap<String, (i64, i64)> = HashMap::new();
    for (symbol, (first, last)) in years.into_iter().flatten() {
        let range = all.entry(symbol).or_insert((first, last));
        *range = (range.0.min(first), range.1.max(last));
    }
    Ok(all.into_iter().map(|(s, (first, last))| (s, (ny_date(first), ny_date(last)))).collect())
}

/// A stretch of days, both included, that the files of some symbols lack.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Piece {
    symbols: Vec<String>,
    from: Date,
    to: Date,
}

/// The 5-minute bars of `symbols` from the year of `from` up to the last closed day, as far
/// as each has daily bars.
pub fn minutes(
    client: &Client,
    layout: &Layout,
    symbols: &[String],
    from: Date,
    say: Say<'_>,
) -> Result<(), StoreError> {
    let calendar = Calendar::load(layout)?;
    let last = calendar
        .last_closed(norsty_market::clock::wall())
        .ok_or_else(|| StoreError::BadRequest("the calendar has no closed day".to_owned()))?;
    let from = Date::constant(from.year(), 1, 1).max(HISTORY_START);
    let traded = first_and_last(layout, Some(symbols))?;
    let known: HashSet<&String> = traded.keys().collect();
    let missing: Vec<&str> =
        symbols.iter().filter(|s| !known.contains(s)).map(String::as_str).collect();
    if !missing.is_empty() {
        say(&format!("no daily bars, skipped: {}", missing.join(", ")));
    }

    let mut pieces = Vec::new();
    // The newest days of many symbols go in one request.
    let mut ends: BTreeMap<(Date, Date), Vec<String>> = BTreeMap::new();
    for symbol in symbols {
        let Some((first, end)) = traded.get(symbol) else { continue };
        // Still traded lately: up to the last closed day.
        let end = if *end >= days_before(last, AGAIN) { last } else { *end };
        for (from, to) in gaps(layout, symbol, from.max(*first), end)? {
            if from >= days_before(to, 31) {
                ends.entry((from, to)).or_default().push(symbol.clone());
            } else {
                pieces.push(Piece { symbols: vec![symbol.clone()], from, to });
            }
        }
    }
    for ((from, to), symbols) in ends {
        pieces.extend(symbols.chunks(BATCH).map(|some| Piece { symbols: some.to_vec(), from, to }));
    }

    let mut done = 0;
    for some in pieces.chunks(PIECES) {
        let fetched =
            client.parallel(some, |p| client.bars(&p.symbols, INTRADAY, p.from, next(p.to)));
        for rows in fetched {
            bars::store(layout, &calendar, INTRADAY, &rows?)?;
        }
        done += some.len();
        say(&format!("5-minute bars: {done} of {} pieces", pieces.len()));
    }
    say(&format!("5-minute bars of {} stocks are complete up to {last}", traded.len()));
    Ok(())
}

/// The days from `from` to `to` that the 5-minute files of `symbol` lack, year by year.
fn gaps(
    layout: &Layout,
    symbol: &str,
    from: Date,
    to: Date,
) -> Result<Vec<(Date, Date)>, StoreError> {
    let mut out = Vec::new();
    for year in from.year()..=to.year() {
        let start = Date::constant(year, 1, 1).max(from);
        let end = Date::constant(year, 12, 31).min(to);
        let path = layout.intraday(INTRADAY, symbol, year);
        let stored = if path.exists() { pq::ts_range(&path, "ts")? } else { None };
        let Some((first, last)) = stored.map(|(a, b)| (ny_date(a), ny_date(b))) else {
            out.push((start, end));
            continue;
        };
        // A few days off at either end of a year are holidays, or no trades.
        if first > start.saturating_add(AGAIN.days()) {
            out.push((start, first));
        }
        let slack = if end == to { 0 } else { AGAIN };
        if last < days_before(end, slack) {
            out.push((last, end));
        }
    }
    Ok(out)
}
