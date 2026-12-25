//! `norsty data doctor`: checks in code over the stored daily bars of the last trading days.
//!
//! - missing days: a trading day with no bars at all, or none of a stock that has bars on at
//!   least 90 % of the days;
//! - bad bars: a price of zero or less, a high below the low, a close outside the range;
//! - unrecorded splits: a jump overnight within 2 % of a split's ratio, with no split
//!   recorded within three days (stocks above $1);
//! - outliers: a day's move above 50 % and above 12 robust sigmas (above $5);
//! - no volume: a daily bar of a stock that trades, with none;
//! - lag: the newest daily bar behind the last closed trading day.

use std::collections::{BTreeMap, HashMap, HashSet};

use jiff::civil::Date;
use norsty_market::time::{Ts, ny_date, ny_midnight, zoned};
use serde::Serialize;

use crate::{
    Store,
    daily::{self, Rows},
    pq::median,
    store::Result,
};

const RATIOS: [f64; 15] =
    [2.0, 3.0, 4.0, 5.0, 8.0, 10.0, 20.0, 0.5, 1.0 / 3.0, 0.25, 0.2, 0.125, 0.1, 0.05, 0.02];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    Warn,
}

/// One finding; no symbol when it is about the whole market.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub level: Level,
    pub kind: &'static str,
    pub symbol: String,
    pub date: Option<Date>,
    pub detail: String,
}

/// What a check found, errors first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub last_closed: Date,
    pub symbols: usize,
    pub issues: Vec<Issue>,
}

#[derive(Debug, Clone, Copy)]
struct Bar {
    day: Date,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
    volume: f64,
}

/// The checks of one symbol's bars, oldest first, over the trading days `span`.
fn symbol_issues(symbol: &str, bars: &[Bar], span: &[Date], splits: &[(Date, f64)]) -> Vec<Issue> {
    let mut out = Vec::new();
    let mut add = |level, kind, day, detail: String| {
        out.push(Issue { level, kind, symbol: symbol.to_owned(), date: Some(day), detail });
    };
    let (Some(first), Some(last), Some(start)) = (bars.first(), bars.last(), span.first()) else {
        return out;
    };
    let have: HashSet<Date> = bars.iter().map(|b| b.day).collect();
    let days: Vec<Date> = span.iter().copied().filter(|d| *d >= first.day).collect();
    let missing: Vec<Date> = days.iter().copied().filter(|d| !have.contains(d)).collect();
    if days.len() >= 20 && missing.len() * 10 <= days.len() {
        for day in missing.into_iter().filter(|d| *d <= last.day) {
            add(Level::Warn, "missing_bar", day, "no daily bar".to_owned());
        }
    }
    for bar in bars.iter().filter(|b| b.volume <= 0.0 && b.day >= *start) {
        add(Level::Warn, "zero_volume", bar.day, "a daily bar with no volume".to_owned());
    }
    let mut moves = Vec::new();
    for pair in bars.windows(2) {
        let [before, bar] = [pair[0], pair[1]];
        let Bar { open: o, high: h, low: l, close: c, .. } = bar;
        if o.min(h).min(l).min(c) <= 0.0 || h < l || c < l - 1e-9 || c > h + 1e-9 {
            add(Level::Error, "bad_bar", bar.day, format!("o {o} h {h} l {l} c {c}"));
        } else if before.close > 0.0 {
            moves.push((c / before.close).ln());
        }
    }
    if moves.len() < 20 {
        return out;
    }
    let middle = median(&mut moves.clone()).unwrap_or_default();
    let mut away: Vec<f64> = moves.iter().map(|m| (m - middle).abs()).collect();
    let usual = median(&mut away).filter(|m| *m > 0.0).unwrap_or(1e-4);
    for pair in bars.windows(2) {
        let (before, bar) = (pair[0].close, pair[1]);
        let split_near = splits.iter().any(|(d, _)| (bar.day - *d).get_days().abs() <= 3);
        if before < 1.0 || bar.open <= 0.0 || bar.close <= 0.0 || bar.day < *start || split_near {
            continue;
        }
        let gap = bar.open / before;
        let day = (bar.close / before).ln();
        if let Some(ratio) = RATIOS.iter().find(|r| (gap * **r - 1.0).abs() < 0.02) {
            let split = if *ratio < 1.0 {
                format!("1:{:.0}", 1.0 / ratio)
            } else {
                format!("{ratio:.0}:1")
            };
            let detail = format!("open/close {gap:.3}, looks like a {split} split");
            add(Level::Warn, "unrecorded_split", bar.day, detail);
        } else if before >= 5.0
            && day.abs() > 1.5f64.ln()
            && (day - middle).abs() > 12.0 * 1.4826 * usual
        {
            let change = (bar.close / before - 1.0) * 100.0;
            let detail = format!("close {before} → {} ({change:+.0}%)", bar.close);
            add(Level::Warn, "outlier", bar.day, detail);
        }
    }
    out
}

/// Runs the checks at `now` over the last `days` trading days.
pub fn check(store: &Store, days: usize, now: Ts) -> Result<Report> {
    let today = zoned(now);
    let closed = if today.hour() >= 20 {
        today.date()
    } else {
        today.date().yesterday().unwrap_or(today.date())
    };
    let calendar = store.calendar()?;
    let mut span: Vec<Date> = calendar.until(closed).rev().take(days).collect();
    span.reverse();
    let last_closed = span.last().copied().unwrap_or(closed);
    let mut issues = Vec::new();
    let mut whole = |level, kind, date, detail: String| {
        issues.push(Issue { level, kind, symbol: String::new(), date, detail });
    };
    let Some(first) = span.first() else {
        whole(Level::Error, "lag", None, "no trading calendar".to_owned());
        return Ok(Report { last_closed, symbols: 0, issues });
    };

    // A week before the first day, for the moves of the first one.
    let from = ny_midnight(first.saturating_sub(jiff::Span::new().days(7)));
    let rows = Rows { from: Some(from), ..Rows::default() };
    let years = daily::scan(store.layout(), &rows, &["o", "h", "l", "c", "v"], |f| {
        let names = f.texts("symbol");
        let [o, h, l, c, v] = ["o", "h", "l", "c", "v"].map(|name| f.f64s(name));
        let mut out: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
        for (i, (symbol, time)) in names.iter().zip(f.i64s("ts")).enumerate() {
            let (Some(symbol), Some(time)) = (symbol, time) else { continue };
            let value = |column: &[Option<f64>]| column[i].unwrap_or(0.0);
            let bar = Bar {
                day: ny_date(time),
                open: value(&o),
                high: value(&h),
                low: value(&l),
                close: value(&c),
                volume: value(&v),
            };
            match out.get_mut(symbol) {
                Some(bars) => bars.push(bar),
                None => {
                    out.insert(symbol.to_owned(), vec![bar]);
                }
            }
        }
        out
    })?;
    let mut symbols: BTreeMap<String, Vec<Bar>> = BTreeMap::new();
    for (symbol, bars) in years.into_iter().flatten() {
        symbols.entry(symbol).or_default().extend(bars);
    }
    let traded: HashMap<Date, usize> =
        symbols.values().flatten().fold(HashMap::new(), |mut days, bar| {
            *days.entry(bar.day).or_default() += 1;
            days
        });
    let newest = traded.keys().max().copied();
    if newest.is_none_or(|day| day < last_closed) {
        let behind = span.iter().filter(|d| newest.is_none_or(|n| **d > n)).count();
        let through = newest.map_or_else(|| "never".to_owned(), |d| d.to_string());
        let detail = format!("daily bars through {through}, last closed day {last_closed}");
        whole(if behind > 1 { Level::Error } else { Level::Warn }, "lag", None, detail);
    }
    span.retain(|d| newest.is_some_and(|n| *d <= n));
    for day in span.iter().filter(|d| !traded.contains_key(d)) {
        whole(Level::Error, "missing_day", Some(*day), "no bars for any symbol".to_owned());
    }
    for (symbol, bars) in &symbols {
        issues.extend(symbol_issues(symbol, bars, &span, &store.splits(symbol)?));
    }
    issues.sort_by_key(|i| (i.level, i.kind, i.date));
    Ok(Report { last_closed, symbols: symbols.len(), issues })
}
