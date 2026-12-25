//! Downloaded bars into the store's files. Prices are raw; splits and dividends live in
//! their own tables.
//!
//! An intraday file holds one symbol and year. Its prices and VWAP are integers in units of
//! 1/10,000 and its volume is an integer. Every bar has a `session`, by the trading calendar:
//! `pre` (04:00 to the open), `rth` (the regular session) or `post` (four hours after the
//! close, so short days end at 17:00).

use std::collections::BTreeMap;

use jiff::{ToSpan, civil::time};
use norsty_alpaca::download::BarRow;
use norsty_market::time::zoned;

use crate::{
    calendar::Calendar,
    daily,
    layout::{DAILY, Layout, year_of},
    pq::{self, Col, Frame, Result},
};

/// Units of a stored intraday price in a dollar.
pub(crate) const PRICE_SCALE: f64 = 10_000.0;

fn column<T>(bars: &[&BarRow], of: impl Fn(&BarRow) -> T) -> Vec<Option<T>> {
    bars.iter().map(|b| Some(of(b))).collect()
}

/// Bars as rows of the daily files.
pub fn daily_frame(bars: &[&BarRow]) -> Frame {
    Frame::new()
        .with("symbol", Col::Str(column(bars, |b| b.symbol.clone())))
        .with("ts", Col::Ts(column(bars, |b| b.time)))
        .with("o", Col::F64(column(bars, |b| b.open)))
        .with("h", Col::F64(column(bars, |b| b.high)))
        .with("l", Col::F64(column(bars, |b| b.low)))
        .with("c", Col::F64(column(bars, |b| b.close)))
        .with("v", Col::F64(column(bars, |b| b.volume)))
        .with("n", Col::I64(bars.iter().map(|b| b.trades).collect()))
        .with("vw", Col::F64(bars.iter().map(|b| b.vwap).collect()))
}

const fn whole(x: f64) -> i64 {
    x.round_ties_even() as i64
}

/// Bars of one symbol and year as rows of its intraday file.
fn intraday_frame(bars: &[(&BarRow, &'static str)]) -> Frame {
    let (rows, sessions): (Vec<&BarRow>, Vec<&str>) = bars.iter().copied().unzip();
    let price = |of: fn(&BarRow) -> f64| Col::I64(column(&rows, |b| whole(of(b) * PRICE_SCALE)));
    let vwap = rows.iter().map(|b| b.vwap.map(|x| whole(x * PRICE_SCALE)));
    Frame::new()
        .with("ts", Col::Ts(column(&rows, |b| b.time)))
        .with("o", price(|b| b.open))
        .with("h", price(|b| b.high))
        .with("l", price(|b| b.low))
        .with("c", price(|b| b.close))
        .with("v", Col::I64(column(&rows, |b| whole(b.volume))))
        .with("n", Col::I64(column(&rows, |b| b.trades.unwrap_or(0))))
        .with("vw", Col::I64(vwap.collect()))
        .with("session", Col::Str(sessions.iter().map(|s| Some((*s).to_owned())).collect()))
}

/// The session of a bar; `None` outside the extended hours and on days off.
fn session(bar: &BarRow, calendar: &Calendar) -> Option<&'static str> {
    let at = zoned(bar.time).datetime();
    let close = calendar.close(at.date())?;
    let end = at.date().to_datetime(close).checked_add(4.hours()).ok()?;
    if at.time() < time(4, 0, 0, 0) || at >= end {
        None
    } else if at.time() < time(9, 30, 0, 0) {
        Some("pre")
    } else if at.time() < close {
        Some("rth")
    } else {
        Some("post")
    }
}

/// Stores bars of `minutes`, over the ones of the same symbol and time; how many were kept.
pub fn store(layout: &Layout, calendar: &Calendar, minutes: u32, bars: &[BarRow]) -> Result<usize> {
    if minutes == DAILY {
        daily::upsert(layout, &daily_frame(&bars.iter().collect::<Vec<_>>()))?;
        return Ok(bars.len());
    }
    let mut files: BTreeMap<(&str, i16), Vec<(&BarRow, &'static str)>> = BTreeMap::new();
    for bar in bars {
        if let Some(session) = session(bar, calendar) {
            files.entry((&bar.symbol, year_of(bar.time))).or_default().push((bar, session));
        }
    }
    for ((symbol, year), rows) in &files {
        pq::upsert(&layout.intraday(minutes, symbol, *year), &intraday_frame(rows), &["ts"])?;
    }
    Ok(files.values().map(Vec::len).sum())
}
