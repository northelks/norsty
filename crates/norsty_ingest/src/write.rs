//! Parquet writes on pure Rust ([`norsty_data::pq`], D1): atomic (next to the target, then
//! renamed, so a reader never sees half a file) and upserts by key (new rows win).
//!
//! Compact bar files (1m stocks) hold prices and VWAP as integers in units of
//! 1/10,000, volume as an integer and time in whole seconds; they are written as Parquet v2,
//! so the integer columns are delta-encoded.

use std::path::Path;

use norsty_data::pq::{self, Col, Frame, Prune, WriteOpts};

use crate::IngestError;
use crate::bars::Raw;

pub const PRICE_SCALE: f64 = 10_000.0;

impl From<pq::PqError> for IngestError {
    fn from(e: pq::PqError) -> Self {
        IngestError::Other(e.to_string())
    }
}

fn opts(delta: bool) -> WriteOpts {
    WriteOpts { v2: delta }
}

/// Seconds since the epoch of an RFC 3339 time (`2024-01-02T14:30:00Z`), the fraction cut.
pub fn parse_ts(s: &str) -> Option<i64> {
    s.parse::<jiff::Timestamp>().ok().map(|t| t.as_second())
}

/// The raw bars as a frame (symbol, ts, o, h, l, c, v, n, vw), sorted by symbol and time.
pub fn raw_frame(bars: &[Raw]) -> Frame {
    let mut idx: Vec<(usize, i64)> =
        bars.iter().enumerate().filter_map(|(i, b)| Some((i, parse_ts(&b.t)?))).collect();
    idx.sort_by(|a, b| bars[a.0].symbol.cmp(&bars[b.0].symbol).then(a.1.cmp(&b.1)));
    let pick =
        |f: &dyn Fn(&Raw) -> f64| Col::F64(idx.iter().map(|(i, _)| Some(f(&bars[*i]))).collect());
    Frame::new()
        .with("symbol", Col::Str(idx.iter().map(|(i, _)| Some(bars[*i].symbol.clone())).collect()))
        .with("ts", Col::Ts(idx.iter().map(|(_, t)| Some(*t)).collect()))
        .with("o", pick(&|b| b.o))
        .with("h", pick(&|b| b.h))
        .with("l", pick(&|b| b.l))
        .with("c", pick(&|b| b.c))
        .with("v", pick(&|b| b.v))
        .with("n", Col::I64(idx.iter().map(|(i, _)| bars[*i].n).collect()))
        .with("vw", Col::F64(idx.iter().map(|(i, _)| bars[*i].vw).collect()))
}

fn scaled(x: f64) -> i64 {
    (x * PRICE_SCALE).round_ties_even() as i64
}

/// The compact columns of the rows `idx` of `bars` (`ts` in whole seconds, prices in
/// 1/10,000, banker's rounding as DuckDB's `round_even`), with `symbol` first when asked
/// and a `session` column when given (one per row of `idx`).
pub fn compact(
    bars: &[Raw],
    idx: &[usize],
    with_symbol: bool,
    session: Option<Vec<String>>,
) -> Frame {
    let px = |f: &dyn Fn(&Raw) -> f64| {
        Col::I64(idx.iter().map(|&i| Some(scaled(f(&bars[i])))).collect())
    };
    let mut f = Frame::new();
    if with_symbol {
        f = f.with("symbol", Col::Str(idx.iter().map(|&i| Some(bars[i].symbol.clone())).collect()));
    }
    f = f
        .with("ts", Col::Ts(idx.iter().map(|&i| parse_ts(&bars[i].t)).collect()))
        .with("o", px(&|b| b.o))
        .with("h", px(&|b| b.h))
        .with("l", px(&|b| b.l))
        .with("c", px(&|b| b.c))
        .with(
            "v",
            Col::I64(idx.iter().map(|&i| Some(bars[i].v.round_ties_even() as i64)).collect()),
        )
        .with("n", Col::I64(idx.iter().map(|&i| Some(bars[i].n.unwrap_or(0))).collect()))
        .with("vw", Col::I64(idx.iter().map(|&i| bars[i].vw.map(scaled)).collect()));
    if let Some(s) = session {
        f = f.with("session", Col::Str(s.into_iter().map(Some).collect()));
    }
    f
}

/// Writes a frame to `path` atomically. Returns the row count.
pub fn write(path: &Path, f: &Frame, delta: bool) -> Result<usize, IngestError> {
    Ok(pq::write(path, f, opts(delta))?)
}

/// Upserts the rows of `new` into the Parquet file at `path` by `keys` (new rows win),
/// ordered by `order` (the keys when empty). Returns the file's row count.
pub fn merge_write(
    new: &Frame,
    path: &Path,
    keys: &[&str],
    order: &[&str],
    delta: bool,
) -> Result<usize, IngestError> {
    Ok(pq::merge_write(path, new, keys, order, opts(delta))?)
}

/// The write lock of the daily files (`norsty_data::daily`).
pub fn daily_lock(daily: &Path) -> Result<norsty_data::daily::WriteLock, IngestError> {
    norsty_data::daily::lock(daily)
        .map_err(|e| IngestError::Other(format!("daily lock {}: {e}", daily.display())))
}

/// Adds daily bars the Terminal fetched to the recent file beside `daily`: only the bars
/// after the big file's last bar of their symbol, so a bar lives in one file only. When
/// that last bar itself changed (it was written while its session was still open), the
/// bars go into the big file instead, once. Returns the bars kept.
pub fn daily_recent(daily: &Path, new: &Frame) -> Result<usize, IngestError> {
    const PRICES: [&str; 5] = ["o", "h", "l", "c", "v"];
    let guard = daily_lock(daily)?;
    let (symbols, times) = (new.strs("symbol"), new.i64s("ts"));
    let mut wanted: Vec<String> = symbols.iter().flatten().cloned().collect();
    wanted.sort();
    wanted.dedup();
    let stored = if daily.is_file() && !wanted.is_empty() {
        let cols: Vec<&str> =
            ["symbol", "ts"].into_iter().chain(PRICES.into_iter().filter(|c| new.has(c))).collect();
        pq::read(daily, Some(&cols), &[Prune::StrIn("symbol".into(), wanted)])?
    } else {
        Frame::new()
    };
    // The big file's last bar of each symbol: its time and row.
    let mut last: std::collections::HashMap<String, (i64, usize)> =
        std::collections::HashMap::new();
    for (row, (s, t)) in stored.strs("symbol").into_iter().zip(stored.i64s("ts")).enumerate() {
        if let (Some(s), Some(t)) = (s, t) {
            let e = last.entry(s).or_insert((t, row));
            if t > e.0 {
                *e = (t, row);
            }
        }
    }
    let changed = |i: usize, row: usize| {
        PRICES.iter().filter(|c| new.has(c) && stored.has(c)).any(|c| {
            let (a, b) = (new.f64s(c)[i], stored.f64s(c)[row]);
            a.zip(b).is_none_or(|(a, b)| (a - b).abs() > 1e-9 * a.abs().max(1.0))
        })
    };
    let stale_last = (0..new.len()).any(|i| match (&symbols[i], times[i]) {
        (Some(s), Some(t)) => last.get(s).is_some_and(|&(l, row)| t == l && changed(i, row)),
        (None, _) | (_, None) => false,
    });
    if stale_last {
        drop(guard);
        daily_upsert(daily, new)?;
        return Ok(new.len());
    }
    let kept = new.filter(|i| match (&symbols[i], times[i]) {
        (Some(s), Some(t)) => last.get(s).is_none_or(|&(l, _)| t > l),
        (None, _) | (_, None) => false,
    });
    if !kept.is_empty() {
        merge_write(&kept, &norsty_data::daily::recent_of(daily), &["symbol", "ts"], &[], false)?;
    }
    drop(guard);
    Ok(kept.len())
}

/// Upserts bars into the big daily file, folding the recent file into it on the way (the
/// new bars win over both), under the lock. Returns the rows of the big file.
pub fn daily_upsert(daily: &Path, new: &Frame) -> Result<usize, IngestError> {
    let guard = daily_lock(daily)?;
    let mut all = read_all(&norsty_data::daily::recent_of(daily), &[])?;
    if all.is_empty() {
        all = new.clone();
    } else {
        all.extend(new);
    }
    let rows = merge_write(&all, daily, &["symbol", "ts"], &[], false)?;
    daily_recent_folded(daily)?;
    drop(guard);
    Ok(rows)
}

/// Removes the recent daily file once its bars are in the big one (the caller holds the
/// lock).
pub fn daily_recent_folded(daily: &Path) -> Result<(), IngestError> {
    let recent = norsty_data::daily::recent_of(daily);
    match std::fs::remove_file(&recent) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(IngestError::Other(format!("remove {}: {e}", recent.display()))),
    }
}

/// One text column of a file (empty when the file is missing), the rows passing `keep`
/// (given the whole frame and the row).
pub fn strings(
    path: &Path,
    cols: &[&str],
    keep: impl Fn(&Frame, usize) -> bool,
) -> Result<Vec<String>, IngestError> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let f = pq::read(path, Some(cols), &[])?;
    let s = f.strs(cols[0]);
    Ok((0..f.len()).filter(|&i| keep(&f, i)).filter_map(|i| s[i].clone()).collect())
}

/// A boolean column as `false` for nulls.
pub fn flag(f: &Frame, name: &str, i: usize) -> bool {
    match f.col(name) {
        Some(Col::Bool(v)) => v[i].unwrap_or(false),
        Some(c) => c.strs()[i].as_deref() == Some("true"),
        None => false,
    }
}

/// Reads a file's rows (all columns), or an empty frame when it is missing.
pub fn read_all(path: &Path, prunes: &[Prune]) -> Result<Frame, IngestError> {
    Ok(pq::read_opt(path, None, prunes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bars(rows: &[(&str, i64, f64)]) -> Frame {
        Frame::new()
            .with("symbol", Col::Str(rows.iter().map(|r| Some(r.0.to_owned())).collect()))
            .with("ts", Col::Ts(rows.iter().map(|r| Some(r.1)).collect()))
            .with("c", Col::F64(rows.iter().map(|r| Some(r.2)).collect()))
    }

    fn closes(daily: &Path, symbol: &str) -> Vec<(i64, f64)> {
        let f = norsty_data::daily::read(
            daily,
            Some(&["symbol", "ts", "c"]),
            &[Prune::StrIn("symbol".into(), vec![symbol.to_owned()])],
        )
        .expect("read");
        let (s, t, c) = (f.strs("symbol"), f.i64s("ts"), f.f64s("c"));
        let mut out: Vec<(i64, f64)> = (0..f.len())
            .filter(|&i| s[i].as_deref() == Some(symbol))
            .filter_map(|i| Some((t[i]?, c[i]?)))
            .collect();
        out.sort_by_key(|r| r.0);
        out
    }

    #[test]
    fn recent_bars_land_beside_the_big_file_and_only_after_its_last_bar() {
        let dir = tempfile::tempdir().expect("dir");
        let daily = dir.path().join("daily.parquet");
        write(&daily, &bars(&[("AAA", 1, 10.0), ("AAA", 2, 11.0), ("BBB", 1, 5.0)]), false)
            .expect("big");
        let before = std::fs::metadata(&daily).and_then(|m| m.modified()).expect("mtime");
        // Bar 2 of AAA is in the big file already, unchanged; 3 is new; CCC is new as a whole.
        let kept =
            daily_recent(&daily, &bars(&[("AAA", 2, 11.0), ("AAA", 3, 12.0), ("CCC", 7, 1.0)]))
                .expect("recent");
        assert_eq!(kept, 2);
        assert_eq!(std::fs::metadata(&daily).and_then(|m| m.modified()).expect("mtime"), before);
        assert_eq!(closes(&daily, "AAA"), vec![(1, 10.0), (2, 11.0), (3, 12.0)]);
        assert_eq!(closes(&daily, "CCC"), vec![(7, 1.0)]);
        let mut scanned = 0;
        norsty_data::daily::scan(&daily, Some(&["symbol", "ts"]), &[], |f| {
            scanned += f.len();
            Ok(())
        })
        .expect("scan");
        assert_eq!(scanned, 5, "each bar once across the two files");
    }

    #[test]
    fn a_last_bar_written_while_its_session_was_open_is_corrected_in_the_big_file() {
        let dir = tempfile::tempdir().expect("dir");
        let daily = dir.path().join("daily.parquet");
        write(&daily, &bars(&[("AAA", 1, 10.0), ("AAA", 2, 10.5)]), false).expect("big");
        let kept =
            daily_recent(&daily, &bars(&[("AAA", 2, 11.0), ("AAA", 3, 12.0)])).expect("recent");
        assert_eq!(kept, 2);
        assert!(!norsty_data::daily::recent_of(&daily).exists());
        assert_eq!(closes(&daily, "AAA"), vec![(1, 10.0), (2, 11.0), (3, 12.0)]);
    }

    #[test]
    fn an_upsert_folds_the_recent_file_into_the_big_one() {
        let dir = tempfile::tempdir().expect("dir");
        let daily = dir.path().join("daily.parquet");
        write(&daily, &bars(&[("AAA", 1, 10.0)]), false).expect("big");
        daily_recent(&daily, &bars(&[("AAA", 2, 11.0), ("AAA", 3, 12.0)])).expect("recent");
        // A download brings bar 3 again (it wins) and bar 4.
        daily_upsert(&daily, &bars(&[("AAA", 3, 12.5), ("AAA", 4, 13.0)])).expect("upsert");
        assert!(!norsty_data::daily::recent_of(&daily).exists());
        assert_eq!(closes(&daily, "AAA"), vec![(1, 10.0), (2, 11.0), (3, 12.5), (4, 13.0)]);
    }
}
