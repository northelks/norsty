//! The daily bars of every stock, one file a year (`symbol, ts, o, h, l, c, v, n, vw`),
//! sorted by symbol and time.

use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    time::SystemTime,
};

use norsty_market::time::Ts;
use rayon::prelude::*;

use crate::{
    layout::{DAILY, Layout, year_of},
    pq::{self, Frame, Prune, Result},
};

const KEYS: [&str; 2] = ["symbol", "ts"];

/// The rows wanted: of some symbols (all when `None`), in `[from, to)`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Rows<'a> {
    pub symbols: Option<&'a [String]>,
    pub from: Option<Ts>,
    pub to: Option<Ts>,
}

impl Rows<'_> {
    fn has_year(&self, year: i16) -> bool {
        self.from.is_none_or(|t| year_of(t) <= year) && self.to.is_none_or(|t| year_of(t) >= year)
    }

    fn prunes(&self) -> Vec<Prune> {
        let symbols = self.symbols.map(|s| Prune::StrIn("symbol", s.to_vec()));
        symbols.into_iter().chain([Prune::TsRange("ts", self.from, self.to)]).collect()
    }

    /// The rows of `f` that are wanted; `f` has the columns `symbol` and `ts`.
    fn of(&self, f: Frame) -> Result<Frame> {
        let (symbols, times) = (f.texts("symbol"), f.i64s("ts"));
        f.filter(|i| {
            self.symbols.is_none_or(|s| s.iter().any(|s| s == symbols.value(i)))
                && times[i].is_some_and(|t| {
                    self.from.is_none_or(|a| t >= a) && self.to.is_none_or(|b| t < b)
                })
        })
    }
}

/// `each` over the wanted rows a year at a time, oldest first, the years read in parallel;
/// `cols` are read beside `symbol` and `ts`.
pub fn scan<T: Send>(
    layout: &Layout,
    rows: &Rows<'_>,
    cols: &[&str],
    each: impl Fn(Frame) -> T + Sync,
) -> Result<Vec<T>> {
    let cols: Vec<&str> = KEYS.iter().chain(cols).copied().collect();
    let prunes = rows.prunes();
    let files: Vec<_> =
        layout.daily_files().into_iter().filter(|(year, _)| rows.has_year(*year)).collect();
    files
        .par_iter()
        .map(|(_, path)| Ok(each(rows.of(pq::read(path, Some(&cols), &prunes)?)?)))
        .collect()
}

/// The newest change to the files: what a cache of daily bars is keyed on.
pub fn stamp(layout: &Layout) -> Option<SystemTime> {
    let files = layout.daily_files().into_iter();
    files.filter_map(|(_, path)| path.metadata().and_then(|m| m.modified()).ok()).max()
}

/// The last stored day's time of `symbol`.
pub fn last(layout: &Layout, symbol: &str) -> Result<Option<Ts>> {
    let symbols = [symbol.to_owned()];
    let rows = Rows { symbols: Some(&symbols), ..Rows::default() };
    let years = scan(layout, &rows, &[], |f| f.i64s("ts").into_iter().flatten().max())?;
    Ok(years.into_iter().flatten().max())
}

/// Adds bars, over the ones of the same symbol and day.
pub fn upsert(layout: &Layout, bars: &Frame) -> Result<()> {
    let lock = lock(layout)?;
    let years: Vec<Option<i16>> = bars.i64s("ts").into_iter().map(|t| t.map(year_of)).collect();
    let each: BTreeSet<i16> = years.iter().flatten().copied().collect();
    for year in each {
        pq::upsert(&layout.daily(year), &bars.filter(|i| years[i] == Some(year))?, &KEYS)?;
    }
    drop(lock);
    Ok(())
}

/// Removes the bars of `symbol` in `[from, to)`; how many there were.
pub fn remove(layout: &Layout, symbol: &str, from: Ts, to: Ts) -> Result<usize> {
    let lock = lock(layout)?;
    let mut removed = 0;
    for (_, path) in layout.daily_files() {
        let f = pq::read(&path, None, &[])?;
        let (symbols, times) = (f.strs("symbol"), f.i64s("ts"));
        let kept = f.filter(|i| {
            symbols[i].as_deref() != Some(symbol)
                || times[i].is_none_or(|t| !(from..to).contains(&t))
        })?;
        if kept.len() < f.len() {
            removed += f.len() - kept.len();
            pq::write(&path, &kept)?;
        }
    }
    drop(lock);
    Ok(removed)
}

/// One writer of the daily files at a time, across processes; released when dropped.
fn lock(layout: &Layout) -> std::io::Result<File> {
    let folder = layout.bars(DAILY);
    std::fs::create_dir_all(&folder)?;
    let file =
        OpenOptions::new().create(true).truncate(false).write(true).open(folder.join("lock"))?;
    file.lock()?;
    Ok(file)
}
