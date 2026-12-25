//! The demo's files, in the store's own layout.

use std::collections::BTreeMap;
use std::path::Path;

use jiff::civil::Date;
use norsty_market::sessions::early;
use norsty_market::time::ny_at;

use super::minutes::Minute;
use super::series::{Dividend, Drawn, SPLIT};
use super::symbols::SYMS;
use crate::pq::{self, Col, Frame};
use crate::{Layout, daily};

fn write(f: &Frame, p: &Path) -> Result<(), String> {
    pq::write(p, f).map_err(|e| e.to_string())
}

fn texts<'a>(v: impl Iterator<Item = &'a str>) -> Col {
    Col::Str(v.map(|s| Some(s.to_owned())).collect())
}

fn date_col(v: impl Iterator<Item = Date>) -> Col {
    Col::Date(v.map(|d| Some(pq::days(d))).collect())
}

/// Removes the bars and the reference tables of an earlier build.
pub(super) fn clear(dir: &Path) -> Result<(), String> {
    for part in ["bars", "meta"] {
        match std::fs::remove_dir_all(dir.join(part)) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{part}: {e}")),
        }
    }
    std::fs::create_dir_all(dir.join("meta")).map_err(|e| e.to_string())
}

/// The daily bars of every symbol, by symbol and day.
pub(super) fn daily(dir: &Path, bars: &[&Drawn]) -> Result<(), String> {
    let px = |k: usize| Col::F64(bars.iter().map(|b| Some(b.px[k])).collect());
    let frame = Frame::new()
        .with("symbol", texts(bars.iter().map(|b| b.symbol)))
        .with("ts", Col::Ts(bars.iter().map(|b| Some(ny_at(b.day, 0, 0))).collect()))
        .with("o", px(0))
        .with("h", px(1))
        .with("l", px(2))
        .with("c", px(3))
        .with("v", Col::F64(bars.iter().map(|b| Some(b.volume)).collect()))
        .with("n", Col::I64(bars.iter().map(|b| Some(b.trades)).collect()))
        .with("vw", Col::F64(bars.iter().map(|b| Some(b.vwap)).collect()));
    daily::upsert(&Layout::new(dir), &frame).map_err(|e| e.to_string())
}

/// `frame` with the columns of minute bars after its own.
fn minute_columns(frame: Frame, rows: &[&Minute]) -> Frame {
    let px = |k: usize| Col::I64(rows.iter().map(|m| Some(m.px[k])).collect());
    frame
        .with("ts", Col::Ts(rows.iter().map(|m| Some(m.ts)).collect()))
        .with("o", px(0))
        .with("h", px(1))
        .with("l", px(2))
        .with("c", px(3))
        .with("v", Col::I64(rows.iter().map(|m| Some(m.v)).collect()))
        .with("session", texts(rows.iter().map(|m| m.session)))
}

/// Minute bars: a file a symbol and year (of the time in UTC).
pub(super) fn minutes(dir: &Path, bars: &[Minute]) -> Result<(), String> {
    let mut files: BTreeMap<(i16, &str), Vec<&Minute>> = BTreeMap::new();
    for m in bars {
        let time = jiff::Timestamp::from_second(m.ts).map_err(|e| e.to_string())?;
        let year = time.to_zoned_datetime(jiff::tz::TimeZone::UTC).year();
        files.entry((year, m.symbol)).or_default().push(m);
    }
    for ((year, symbol), mut rows) in files {
        rows.sort_by_key(|m| m.ts);
        let folder = dir.join(format!("bars/tf=1/year={year}"));
        std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        write(&minute_columns(Frame::new(), &rows), &folder.join(format!("{symbol}.parquet")))?;
    }
    Ok(())
}

/// The session played as today: every symbol's minutes in one file.
pub(super) fn today(dir: &Path, bars: &[Minute]) -> Result<(), String> {
    let mut rows: Vec<&Minute> = bars.iter().collect();
    rows.sort_by_key(|m| (m.symbol, m.ts));
    let named = Frame::new().with("symbol", texts(rows.iter().map(|m| m.symbol)));
    write(&minute_columns(named, &rows), &dir.join(super::TODAY))
}

/// Dividends, the split, the exchange days and the symbols.
pub(super) fn reference(
    dir: &Path,
    dividends: &mut [Dividend],
    days: &[Date],
) -> Result<(), String> {
    dividends.sort_by_key(|d| (d.symbol, d.ex));
    let meta = dir.join("meta");
    write(
        &Frame::new()
            .with("symbol", texts(dividends.iter().map(|d| d.symbol)))
            .with("ex_date", date_col(dividends.iter().map(|d| d.ex)))
            .with("rate", Col::F64(dividends.iter().map(|d| Some(d.rate)).collect()))
            .with("special", Col::Bool(vec![Some(false); dividends.len()]))
            .with("payable_date", date_col(dividends.iter().map(|d| d.payable))),
        &meta.join("dividends.parquet"),
    )?;
    write(
        &Frame::new()
            .with("symbol", texts([SPLIT.0].into_iter()))
            .with("ex_date", date_col([SPLIT.1].into_iter()))
            .with("ratio", Col::F64(vec![Some(SPLIT.2)])),
        &meta.join("splits.parquet"),
    )?;
    let close = |d: &Date| if early(*d) { ("13:00", "17:00") } else { ("16:00", "20:00") };
    let dates: Vec<String> = days.iter().map(ToString::to_string).collect();
    write(
        &Frame::new()
            .with("date", texts(dates.iter().map(String::as_str)))
            .with("open", texts(days.iter().map(|_| "09:30")))
            .with("close", texts(days.iter().map(|d| close(d).0)))
            .with("session_open", texts(days.iter().map(|_| "04:00")))
            .with("session_close", texts(days.iter().map(|d| close(d).1))),
        &meta.join("calendar.parquet"),
    )?;
    let yes = || Col::Bool(vec![Some(true); SYMS.len()]);
    write(
        &Frame::new()
            .with("symbol", texts(SYMS.iter().map(|s| s.t)))
            .with("name", texts(SYMS.iter().map(|s| s.name)))
            .with("exchange", texts(SYMS.iter().map(|s| s.ex)))
            .with("tradable", yes())
            .with("fractionable", yes())
            .with("shortable", yes())
            .with("status", texts(SYMS.iter().map(|_| "active")))
            .with("first_seen", date_col(SYMS.iter().filter_map(|_| days.first().copied())))
            .with("inactive_since", Col::Date(vec![None; SYMS.len()])),
        &meta.join("assets.parquet"),
    )
}
