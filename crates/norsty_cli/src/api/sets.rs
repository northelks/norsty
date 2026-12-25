//! What the store holds, by kind, symbol and timeframe, and its removal.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use norsty_data::{
    Layout,
    daily::{self, Rows},
    layout::DAILY,
    news::News,
    pq,
    store::month_name,
};
use norsty_market::time::Ts;
use norsty_proto::data::{DataSet, Listing, Removed};
use norsty_proto::params::{DataKind, Span};

use crate::api::{
    Api,
    data::{check_symbol, moments, tf_minutes},
};

const INTRADAY: [(u32, &str); 4] = [(1, "1m"), (5, "5m"), (15, "15m"), (60, "1h")];

fn bytes(path: &Path) -> u64 {
    path.metadata().map_or(0, |m| m.len())
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| e.path())
}

fn stem(path: &Path) -> Option<String> {
    Some(path.file_stem()?.to_str()?.to_owned())
}

fn set(kind: &str, symbol: &str, timeframe: &str, bytes: u64) -> DataSet {
    DataSet {
        kind: kind.to_owned(),
        symbol: symbol.to_owned(),
        timeframe: timeframe.to_owned(),
        years: None,
        months: None,
        bytes,
        rows: None,
        shared_file: None,
    }
}

fn months(times: impl IntoIterator<Item = Ts>) -> Vec<String> {
    let months: BTreeSet<String> = times.into_iter().map(month_name).collect();
    months.into_iter().collect()
}

/// The sets of one symbol, with their exact months.
fn bars_of(layout: &Layout, symbol: &str) -> anyhow::Result<Vec<DataSet>> {
    let mut sets = Vec::new();
    for (minutes, timeframe) in INTRADAY {
        let files = layout.intraday_files(minutes, symbol);
        let mut times = Vec::new();
        for (_, path) in &files {
            times.extend(pq::read(path, Some(&["ts"]), &[])?.i64s("ts").into_iter().flatten());
        }
        if !times.is_empty() {
            let size = files.iter().map(|(_, path)| bytes(path)).sum();
            let rows = Some(u64::try_from(times.len())?);
            let months = Some(months(times));
            sets.push(DataSet { months, rows, ..set("bars", symbol, timeframe, size) });
        }
    }
    let only = [symbol.to_owned()];
    let rows = Rows { symbols: Some(&only), ..Rows::default() };
    let times: Vec<Ts> = daily::scan(layout, &rows, &[], |f| f.i64s("ts"))?
        .into_iter()
        .flatten()
        .flatten()
        .collect();
    if !times.is_empty() {
        // Its share of the files every stock is in.
        let files = layout.daily_files();
        let all: usize = files.iter().filter_map(|(_, path)| pq::row_count(path).ok()).sum();
        let size: u64 = files.iter().map(|(_, path)| bytes(path)).sum();
        let share = size as f64 * times.len() as f64 / all.max(1) as f64;
        sets.push(DataSet {
            rows: Some(u64::try_from(times.len())?),
            months: Some(months(times)),
            shared_file: Some(true),
            ..set("bars", symbol, "1d", share as u64)
        });
    }
    Ok(sets)
}

/// Every symbol's intraday sets by year and size (no file is opened: there are thousands),
/// and the daily files as one set.
fn all_bars(layout: &Layout) -> Vec<DataSet> {
    let mut sets = Vec::new();
    for (minutes, timeframe) in INTRADAY {
        let mut symbols: BTreeMap<String, (Vec<String>, u64)> = BTreeMap::new();
        for (year, folder) in layout.years(minutes) {
            for path in entries(&folder).filter(|p| p.extension().is_some_and(|e| e == "parquet")) {
                let Some(symbol) = stem(&path) else { continue };
                let entry = symbols.entry(symbol).or_default();
                entry.0.push(year.to_string());
                entry.1 += bytes(&path);
            }
        }
        sets.extend(symbols.into_iter().map(|(symbol, (years, size))| DataSet {
            years: Some(years),
            ..set("bars", &symbol, timeframe, size)
        }));
    }
    let files = layout.daily_files();
    if !files.is_empty() {
        sets.push(DataSet {
            years: Some(files.iter().map(|(year, _)| year.to_string()).collect()),
            shared_file: Some(true),
            ..set("bars", "*", "1d", files.iter().map(|(_, path)| bytes(path)).sum())
        });
    }
    sets
}

impl Api {
    /// What the store holds; with a symbol, its sets with their exact months.
    pub fn list(&self, only: Option<&str>) -> anyhow::Result<Listing> {
        let layout = self.layout();
        let mut sets = match only {
            Some(symbol) => bars_of(&layout, symbol)?,
            None => all_bars(&layout),
        };
        if let Ok(news) = News::open_stored(self.data()) {
            sets.extend(news.stored(only)?.into_iter().map(|s| DataSet {
                months: Some(s.months),
                rows: Some(s.items),
                ..set("news", &s.symbol, "", s.bytes)
            }));
        }
        for folder in entries(&self.filings()).filter(|p| p.is_dir()) {
            let Some(symbol) = stem(&folder) else { continue };
            if only.is_none_or(|o| o == symbol) {
                let names = entries(&folder).filter_map(|p| stem(&p)).collect();
                let size = entries(&folder).map(|p| bytes(&p)).sum();
                sets.push(DataSet { months: Some(names), ..set("company", &symbol, "", size) });
            }
        }
        Ok(Listing {
            bytes: sets.iter().map(|s| s.bytes).sum(),
            sets,
            root: self.data().display().to_string(),
            symbol: only.map(str::to_owned),
        })
    }

    /// Removes a set, or the months of one.
    pub fn remove(&self, what: &Span) -> anyhow::Result<Removed> {
        let symbol = &check_symbol(&what.symbol)?;
        let timeframe = what.timeframe.as_deref().unwrap_or("1m");
        let (start, end) = moments(what.from.as_deref(), what.to.as_deref())?;
        let layout = self.layout();
        let removed = match what.kind {
            DataKind::Bars => match tf_minutes(timeframe)? {
                DAILY => daily::remove(&layout, symbol, start, end)?,
                minutes => {
                    let mut removed = 0;
                    for (_, path) in layout.intraday_files(minutes, symbol) {
                        removed += cut(&path, start, end)?;
                    }
                    removed
                }
            },
            DataKind::News => match News::open_stored(self.data()) {
                Ok(_) => News::open(self.data())?.remove(symbol, start, end)?,
                Err(_) => 0,
            },
            DataKind::Company => {
                let folder = self.filings().join(symbol);
                let files = entries(&folder).count();
                if files > 0 {
                    std::fs::remove_dir_all(&folder)?;
                }
                files
            }
        };
        Ok(Removed {
            ok: true,
            kind: what.kind.name().to_owned(),
            symbol: symbol.clone(),
            timeframe: timeframe.to_owned(),
            removed: u64::try_from(removed)?,
        })
    }
}

/// Removes the bars of an intraday file in `[from, to)`, and the file with its last one.
fn cut(path: &Path, from: Ts, to: Ts) -> anyhow::Result<usize> {
    let f = pq::read(path, None, &[])?;
    let times = f.i64s("ts");
    let kept = f.filter(|i| times[i].is_none_or(|t| !(from..to).contains(&t)))?;
    if kept.is_empty() {
        std::fs::remove_file(path)?;
    } else if kept.len() < f.len() {
        pq::write(path, &kept)?;
    }
    Ok(f.len() - kept.len())
}
