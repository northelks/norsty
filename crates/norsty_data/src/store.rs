//! Read-only access to the Parquet store, on pure Rust (D1: DuckDB's SQL became functions
//! over columns, [`crate::pq`]).
//!
//! The shared vectors in `testdata/bars_vectors.json` hold the bars to their expected
//! values.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use jiff::civil::Date;
use norsty_core::{
    Bars,
    bars::tf_minutes,
    calendar::Calendar,
    clock::{SharedClock, system},
    time::{Ts, ny_at, ny_date, ny_midnight, parse_bound},
};
use parking_lot::Mutex;
use serde::Serialize;

use crate::pq::{self, Col, Frame, Prune};

/// What can go wrong reading the store.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("unknown symbol: {0}")]
    UnknownSymbol(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("store: {0}")]
    Db(String),
}

impl From<pq::PqError> for StoreError {
    fn from(e: pq::PqError) -> Self {
        Self::Db(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Prices adjusted for splits (charts) or as traded that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjust {
    Split,
    Raw,
}

impl Adjust {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "split" => Ok(Self::Split),
            "raw" => Ok(Self::Raw),
            _ => Err(StoreError::BadRequest(format!("unknown adjust: {s}"))),
        }
    }
}

/// The regular session only, or with pre-market and after-hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSel {
    Rth,
    Ext,
}

impl SessionSel {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "rth" => Ok(Self::Rth),
            "ext" => Ok(Self::Ext),
            _ => Err(StoreError::BadRequest(format!("unknown session: {s}"))),
        }
    }
}

/// One row of the universe search.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SymbolRow {
    pub symbol: String,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub last_price: Option<f64>,
    pub med_dv: Option<f64>,
    pub is_etf: Option<bool>,
}

/// A symbol's last closes for a watchlist line.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Sparkline {
    pub c: Vec<f64>,
    pub last: f64,
    pub chg: f64,
}

/// A calendar row as the API returns it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct CalendarRow {
    pub date: String,
    pub open: String,
    pub close: String,
}

type SplitCache = Option<((std::time::SystemTime, Date), Arc<HashMap<String, Vec<(Date, f64)>>>)>;

/// The store over a data root.
#[derive(Debug)]
pub struct Store {
    root: PathBuf,
    /// The bars' tree (`<root>/bars`, or `<root>/bars/feed=iex`).
    bars: PathBuf,
    feed: Option<String>,
    clock: SharedClock,
    splits: Mutex<SplitCache>,
    daily: Mutex<DailyMemo>,
}

/// Daily bars already read, by query; dropped when the daily file changes (the split
/// factors are part of the key, so a split taking effect is a new key).
#[derive(Debug, Default)]
struct DailyMemo {
    stamp: Option<std::time::SystemTime>,
    rows: std::collections::HashMap<String, Bars>,
}

const DAILY_MEMO_MAX: usize = 4096;

/// Whether a ticker is well formed (`^[A-Z][A-Z0-9.\-]{0,9}$` after upper-casing).
pub fn check_symbol(symbol: &str) -> Result<String> {
    let s = symbol.to_ascii_uppercase();
    let mut ch = s.chars();
    let ok = s.len() <= 10
        && ch.next().is_some_and(|c| c.is_ascii_uppercase())
        && ch.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '.' || c == '-');
    if ok { Ok(s) } else { Err(StoreError::UnknownSymbol(symbol.to_string())) }
}

/// A bound of a range (`?::TIMESTAMPTZ` before): a date is New York midnight, a bare
/// date-time New York wall time.
fn bound(s: Option<&str>) -> Result<Option<Ts>> {
    s.map(|s| parse_bound(s).ok_or_else(|| StoreError::BadRequest(format!("bad time: {s}"))))
        .transpose()
}

/// The split factor of a bar at `t`: raw price / factor = adjusted price. A split counts
/// for bars before New York midnight of its ex-date.
#[derive(Debug, Clone, Default)]
struct Factor(Vec<(Ts, f64)>);

impl Factor {
    fn new(splits: &[(Date, f64)]) -> Self {
        // Cumulated from the newest split back, as the CASE of the SQL was.
        let mut k = 1.0;
        let mut v: Vec<(Ts, f64)> = splits
            .iter()
            .rev()
            .map(|(d, r)| {
                k *= r;
                (ny_midnight(*d), k)
            })
            .collect();
        v.reverse();
        Self(v)
    }

    fn at(&self, t: Ts) -> f64 {
        self.0.iter().find(|(d, _)| t < *d).map_or(1.0, |(_, k)| *k)
    }

    fn key(&self) -> String {
        format!("{:?}", self.0)
    }
}

/// Bars being folded into one (first open, highest high, lowest low, last close, volume
/// summed), in time order.
#[derive(Debug, Clone, Copy)]
struct Agg {
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    v: f64,
}

impl Agg {
    fn new(o: f64, h: f64, l: f64, c: f64, v: f64) -> Self {
        Self { o, h, l, c, v }
    }

    fn add(&mut self, h: f64, l: f64, c: f64, v: f64) {
        self.h = self.h.max(h);
        self.l = self.l.min(l);
        self.c = c;
        self.v += v;
    }
}

fn tail(b: Bars, limit: Option<usize>) -> Bars {
    match limit {
        Some(n) if n > 0 && b.len() > n => b.tail(n),
        _ => b,
    }
}

impl Store {
    /// A store over `root` with the wall clock.
    pub fn open(root: impl Into<PathBuf>) -> Result<Self> {
        Self::with_clock(root, system())
    }

    /// A store whose "today" comes from `clock` (announced splits apply from their
    /// ex-date by that clock).
    pub fn with_clock(root: impl Into<PathBuf>, clock: SharedClock) -> Result<Self> {
        let root: PathBuf = root.into();
        Ok(Self {
            bars: root.join("bars"),
            feed: None,
            root,
            clock,
            splits: Mutex::new(None),
            daily: Mutex::default(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn daily_path(&self) -> PathBuf {
        self.bars.join("tf=1440").join("daily.parquet")
    }

    /// The same store with its bars from another feed (`iex`: what the free plan's live
    /// feed sees, downloaded with `norsty ingest iex`); meta and the rest stay shared.
    pub fn with_feed(mut self, feed: &str) -> Self {
        self.bars = self.root.join("bars").join(format!("feed={feed}"));
        self.feed = Some(feed.to_string());
        self
    }

    /// The feed of the bars, when not the default SIP history.
    pub fn feed(&self) -> Option<&str> {
        self.feed.as_deref()
    }

    pub fn meta_path(&self, name: &str) -> PathBuf {
        self.root.join("meta").join(format!("{name}.parquet"))
    }

    fn today(&self) -> Date {
        ny_date(self.clock.now())
    }

    /// Universe search: prefix match on the ticker first, then name match, by liquidity.
    pub fn symbols(&self, q: &str, limit: usize) -> Result<Vec<SymbolRow>> {
        let q = q.trim().to_ascii_uppercase();
        let f = pq::read(
            &self.meta_path("universe"),
            Some(&["symbol", "name", "exchange", "last_price", "med_dv", "is_etf"]),
            &[],
        )?;
        let (sym, name) = (f.strs("symbol"), f.strs("name"));
        let (ex, last, dv) = (f.strs("exchange"), f.f64s("last_price"), f.f64s("med_dv"));
        let etf: Vec<Option<bool>> = match f.col("is_etf") {
            Some(Col::Bool(v)) => v.clone(),
            _ => vec![None; f.len()],
        };
        let mut idx: Vec<usize> = (0..f.len())
            .filter(|&i| {
                let s = sym[i].as_deref().unwrap_or("");
                q.is_empty()
                    || s.starts_with(&q)
                    || name[i].as_deref().is_some_and(|n| n.to_uppercase().contains(&q))
            })
            .collect();
        // (symbol = q) DESC, (prefix) DESC, med_dv DESC with nulls last.
        idx.sort_by(|&a, &b| {
            let s = |i: usize| sym[i].as_deref().unwrap_or("");
            let rank = |i: usize| (s(i) == q, s(i).starts_with(&q));
            rank(b).cmp(&rank(a)).then_with(|| match (dv[a], dv[b]) {
                (Some(x), Some(y)) => y.partial_cmp(&x).unwrap_or(std::cmp::Ordering::Equal),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            })
        });
        Ok(idx
            .into_iter()
            .take(limit)
            .map(|i| SymbolRow {
                symbol: sym[i].clone().unwrap_or_default(),
                name: name[i].clone(),
                exchange: ex[i].clone(),
                last_price: last[i],
                med_dv: dv[i],
                is_etf: etf[i],
            })
            .collect())
    }

    /// `(ex_date, ratio)` of the symbol's splits up to today, oldest first.
    pub fn splits(&self, symbol: &str) -> Result<Vec<(Date, f64)>> {
        let path = self.meta_path("splits");
        let Ok(meta) = std::fs::metadata(&path) else { return Ok(Vec::new()) };
        let key = (meta.modified().unwrap_or(std::time::UNIX_EPOCH), self.today());
        {
            let c = self.splits.lock();
            if let Some((k, m)) = c.as_ref()
                && *k == key
            {
                return Ok(m.get(symbol).cloned().unwrap_or_default());
            }
        }
        let f = pq::read(&path, Some(&["symbol", "ex_date", "ratio"]), &[])?;
        let (sym, d, ratio) = (f.strs("symbol"), f.strs("ex_date"), f.f64s("ratio"));
        let mut by: HashMap<String, Vec<(Date, f64)>> = HashMap::new();
        let today = self.today();
        for i in 0..f.len() {
            let (Some(s), Some(d), Some(r)) = (&sym[i], &d[i], ratio[i]) else { continue };
            let Ok(d) = d.parse::<Date>() else { continue };
            if r > 0.0 && d <= today {
                by.entry(s.clone()).or_default().push((d, r));
            }
        }
        for v in by.values_mut() {
            v.sort_by_key(|a| a.0);
        }
        let by = Arc::new(by);
        let out = by.get(symbol).cloned().unwrap_or_default();
        *self.splits.lock() = Some((key, by));
        Ok(out)
    }

    fn factor(&self, symbol: &str, adjust: Adjust) -> Result<Factor> {
        Ok(match adjust {
            Adjust::Split => Factor::new(&self.splits(symbol)?),
            Adjust::Raw => Factor::default(),
        })
    }

    /// Cash dividends as (ex-date New York midnight, amount per share in today's split
    /// units), oldest first. Prices do not include them.
    pub fn dividends(&self, symbol: &str) -> Result<Vec<(Ts, f64)>> {
        let path = self.meta_path("dividends");
        if !path.exists() {
            return Ok(Vec::new());
        }
        let sym = symbol.to_ascii_uppercase();
        let f = pq::read(
            &path,
            Some(&["symbol", "ex_date", "rate"]),
            &[Prune::StrIn("symbol".into(), vec![sym.clone()])],
        )?;
        let (s, d, rate) = (f.strs("symbol"), f.col("ex_date"), f.f64s("rate"));
        let days = d.map(Col::i64s).unwrap_or_default();
        let mut rows: Vec<(i64, f64)> = (0..f.len())
            .filter(|&i| s[i].as_deref() == Some(sym.as_str()))
            .filter_map(|i| Some((days.get(i).copied().flatten()?, rate[i].filter(|r| *r > 0.0)?)))
            .collect();
        rows.sort_by_key(|r| r.0);
        let splits = self.splits(&sym)?;
        Ok(rows
            .into_iter()
            .map(|(d, rate)| {
                let d = pq::civil(i32::try_from(d).unwrap_or(0));
                let k: f64 = splits.iter().filter(|(sd, _)| *sd > d).map(|(_, r)| r).product();
                (ny_midnight(d), rate / k)
            })
            .collect())
    }

    /// The intraday files a request of `minutes` is built from, and their width: the 1m tree
    /// where the symbol has one, else the 5m tree (the download keeps 5m since 2026-12-07),
    /// which serves only widths that are multiples of five.
    fn intraday_files(
        &self,
        symbol: &str,
        years: Option<(i32, i32)>,
        minutes: u32,
    ) -> (Vec<PathBuf>, u32) {
        for width in [1, 5] {
            if !minutes.is_multiple_of(width) {
                continue;
            }
            let files = self.tree_files(width, symbol, years);
            if !files.is_empty() {
                return (files, width);
            }
        }
        (Vec::new(), 1)
    }

    fn tree_files(&self, width: u32, symbol: &str, years: Option<(i32, i32)>) -> Vec<PathBuf> {
        let base = self.bars.join(format!("tf={width}"));
        let Ok(rd) = std::fs::read_dir(&base) else { return Vec::new() };
        let mut out: Vec<(i32, PathBuf)> = rd
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().to_string();
                let y: i32 = name.strip_prefix("year=")?.parse().ok()?;
                let f = e.path().join(format!("{symbol}.parquet"));
                f.exists().then_some((y, f))
            })
            .filter(|(y, _)| years.is_none_or(|(lo, hi)| *y >= lo && *y <= hi))
            .collect();
        out.sort();
        out.into_iter().map(|(_, f)| f).collect()
    }

    fn year_of(f: &Path) -> i32 {
        f.parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix("year="))
            .and_then(|y| y.parse().ok())
            .unwrap_or(0)
    }

    /// Bars from the local store.
    #[allow(clippy::too_many_arguments)]
    pub fn bars(
        &self,
        symbol: &str,
        tf: &str,
        start: Option<&str>,
        end: Option<&str>,
        limit: Option<usize>,
        session: SessionSel,
        adjust: Adjust,
    ) -> Result<Bars> {
        // The time machine: only bars closed by the store's "now". The range ends there
        // first, so a `limit` counts back from then, not from today.
        if self.clock.simulated() {
            let now = self.clock.now();
            let cut = norsty_core::time::zoned(now).strftime("%Y-%m-%d %H:%M:%S%:z").to_string();
            let end = match end {
                Some(e) if e < cut.as_str() => Some(e.to_string()),
                _ => Some(cut),
            };
            let b = self.bars_all(
                symbol,
                tf,
                start,
                end.as_deref(),
                limit.map(|n| n + 2),
                session,
                adjust,
            )?;
            let b = b.closed_by(tf, now);
            return Ok(tail(b, limit));
        }
        self.bars_all(symbol, tf, start, end, limit, session, adjust)
    }

    #[allow(clippy::too_many_arguments)]
    fn bars_all(
        &self,
        symbol: &str,
        tf: &str,
        start: Option<&str>,
        end: Option<&str>,
        limit: Option<usize>,
        session: SessionSel,
        adjust: Adjust,
    ) -> Result<Bars> {
        let symbol = check_symbol(symbol)?;
        let minutes = tf_minutes(tf)
            .ok_or_else(|| StoreError::BadRequest(format!("unknown timeframe: {tf}")))?;
        let k = self.factor(&symbol, adjust)?;
        let range = (bound(start)?, bound(end)?);
        if minutes >= 1440 {
            return self.daily_bars(&symbol, minutes, range, limit, &k);
        }
        let (files, _) = self.intraday_files(&symbol, None, minutes);
        let (Some(first), Some(last)) = (files.first(), files.last()) else {
            return Err(StoreError::UnknownSymbol(symbol));
        };
        let (first_year, last_year) = (Self::year_of(first), Self::year_of(last));
        let yr = |s: Option<&str>| s.and_then(|s| s.get(..4)).and_then(|y| y.parse::<i32>().ok());
        let lo = yr(start).unwrap_or(first_year);
        let hi = yr(end).unwrap_or(last_year);
        if let (Some(n), None) = (limit, start) {
            let mut y = hi;
            loop {
                let out = self.intraday(&symbol, minutes, range, limit, &k, session, (y, hi))?;
                if out.len() >= n || y <= first_year {
                    return Ok(out);
                }
                y -= (hi - y + 1).max(1);
            }
        }
        self.intraday(&symbol, minutes, range, limit, &k, session, (lo, hi))
    }

    /// The calendar's regular close by New York day (for after-hours bar times).
    fn closes(&self) -> HashMap<i32, (i8, i8)> {
        let Ok(f) = pq::read(&self.meta_path("calendar"), Some(&["date", "close"]), &[]) else {
            return HashMap::new();
        };
        let (d, c) = (f.strs("date"), f.strs("close"));
        (0..f.len())
            .filter_map(|i| {
                let day = pq::parse_date(d[i].as_deref()?)?;
                let c = c[i].as_deref()?;
                let (h, m) = c.split_once(':')?;
                Some((day, (h.parse().ok()?, m.get(..2)?.parse().ok()?)))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn intraday(
        &self,
        symbol: &str,
        minutes: u32,
        (start, end): (Option<Ts>, Option<Ts>),
        limit: Option<usize>,
        k: &Factor,
        session: SessionSel,
        years: (i32, i32),
    ) -> Result<Bars> {
        let (files, width) = self.intraday_files(symbol, Some(years), minutes);
        if files.is_empty() {
            return Ok(Bars::default());
        }
        let m = Minutes::read(&files, start, end, session == SessionSel::Rth)?;
        let n = m.ts.len();
        // Intraday files keep prices as integers in units of 1/10,000.
        let px = |x: i64, kk: f64| if x == NULL { f64::NAN } else { x as f64 / 1e4 } / kk;
        let vol = |x: i64, kk: f64| if x == NULL { f64::NAN } else { x as f64 } * kk;
        let mut span = (i64::MAX, i64::MIN, 1.0);
        let mut k_at = |t: Ts| {
            // The factor is constant between split dates: keep the span of the last one.
            if t < span.0 || t >= span.1 {
                let lo = k.0.iter().rev().find(|(d, _)| *d <= t).map_or(i64::MIN, |(d, _)| *d);
                let hi = k.0.iter().find(|(d, _)| t < *d).map_or(i64::MAX, |(d, _)| *d);
                span = (lo, hi, k.at(t));
            }
            span.2
        };
        if minutes == width {
            let mut b = Bars::with_capacity(n);
            for i in 0..n {
                let t = m.ts[i];
                let kk = k_at(t);
                b.push(
                    t,
                    px(m.o[i], kk),
                    px(m.h[i], kk),
                    px(m.l[i], kk),
                    px(m.c[i], kk),
                    vol(m.v[i], kk),
                );
                b.s.push(m.name(i));
            }
            return Ok(tail(b, limit));
        }
        // Buckets of `minutes` from 2000-01-03 09:30 New York (in UTC seconds, as
        // `time_bucket` with a width in minutes does); a bucket's time is its start, or the
        // session's start when that is later (09:30, 04:00, or the day's close for
        // after-hours). Rows come in time order, so the groups of one bucket are open
        // together and closed when the bucket changes.
        let width = i64::from(minutes) * 60;
        let origin: Ts = 946_909_800; // 2000-01-03 09:30:00-05:00
        let closes = self.closes();
        let mut out: Vec<(Ts, usize, Agg)> = Vec::new();
        // (session code, first row, bar time, the fold) of the current bucket's groups.
        let mut open: Vec<(u8, usize, Ts, Agg)> = Vec::new();
        let mut cur_bk = i64::MIN;
        let mut day = (i64::MAX, i64::MIN, jiff::civil::date(1970, 1, 1));
        for i in 0..n {
            let t = m.ts[i];
            let kk = k_at(t);
            let bk = origin + (t - origin).div_euclid(width) * width;
            if bk != cur_bk {
                out.extend(open.drain(..).map(|(_, first, tt, a)| (tt, first, a)));
                cur_bk = bk;
            }
            let (o, h, l, c, v) =
                (px(m.o[i], kk), px(m.h[i], kk), px(m.l[i], kk), px(m.c[i], kk), vol(m.v[i], kk));
            let code = m.ses[i];
            let found = open
                .iter_mut()
                .find(|g| g.0 == code && (code != OTHER || m.name(g.1) == m.name(i)));
            match found {
                Some(g) => g.3.add(h, l, c, v),
                None => {
                    if t < day.0 || t >= day.1 {
                        let d = ny_date(t);
                        day = (ny_midnight(d), d.tomorrow().map_or(i64::MAX, ny_midnight), d);
                    }
                    let d = day.2;
                    let ss = match code {
                        PRE => Some(ny_at(d, 4, 0)),
                        RTH => Some(ny_at(d, 9, 30)),
                        _ => closes.get(&pq::days(d)).map(|(hh, mm)| ny_at(d, *hh, *mm)),
                    };
                    open.push((code, i, ss.map_or(bk, |ss| bk.max(ss)), Agg::new(o, h, l, c, v)));
                }
            }
        }
        out.extend(open.drain(..).map(|(_, first, tt, a)| (tt, first, a)));
        out.sort_by_key(|r| r.0);
        let mut b = Bars::with_capacity(out.len());
        for (t, first, a) in out {
            b.push(t, a.o, a.h, a.l, a.c, a.v);
            b.s.push(m.name(first));
        }
        Ok(tail(b, limit))
    }

    fn daily_bars(
        &self,
        symbol: &str,
        minutes: u32,
        range: (Option<Ts>, Option<Ts>),
        limit: Option<usize>,
        k: &Factor,
    ) -> Result<Bars> {
        let key = format!("{symbol}|{minutes}|{range:?}|{limit:?}|{}", k.key());
        let stamp = crate::daily::stamp(&self.daily_path());
        {
            let mut memo = self.daily.lock();
            if memo.stamp != stamp {
                memo.rows.clear();
                memo.stamp = stamp;
            }
            if let Some(b) = memo.rows.get(&key) {
                return Ok(b.clone());
            }
        }
        let out = self.daily_bars_read(symbol, minutes, range, limit, k)?;
        let mut memo = self.daily.lock();
        if memo.rows.len() >= DAILY_MEMO_MAX {
            memo.rows.clear();
        }
        memo.rows.insert(key, out.clone());
        Ok(out)
    }

    fn daily_bars_read(
        &self,
        symbol: &str,
        minutes: u32,
        (start, end): (Option<Ts>, Option<Ts>),
        limit: Option<usize>,
        k: &Factor,
    ) -> Result<Bars> {
        let f = crate::daily::read(
            &self.daily_path(),
            Some(&["symbol", "ts", "o", "h", "l", "c", "v"]),
            &[Prune::StrIn("symbol".into(), vec![symbol.to_string()])],
        )?;
        let sym = f.strs("symbol");
        let ts = f.i64s("ts");
        let (o, h, l, c, v) = (f.f64n("o"), f.f64n("h"), f.f64n("l"), f.f64n("c"), f.f64n("v"));
        let mut idx: Vec<usize> = (0..f.len())
            .filter(|&i| {
                sym[i].as_deref() == Some(symbol)
                    && ts[i]
                        .is_some_and(|t| start.is_none_or(|s| t >= s) && end.is_none_or(|e| t < e))
            })
            .collect();
        idx.sort_by_key(|&i| ts[i]);
        let mut b = Bars::with_capacity(idx.len());
        if minutes == 1440 {
            for i in idx {
                let t = ts[i].unwrap_or_default();
                let kk = k.at(t);
                b.push(t, o[i] / kk, h[i] / kk, l[i] / kk, c[i] / kk, v[i] * kk);
            }
        } else {
            // Weeks from Monday, New York midnight (`date_trunc('week', ts)`).
            let mut cur: Option<(Ts, Agg)> = None;
            for i in idx {
                let t = ts[i].unwrap_or_default();
                let kk = k.at(t);
                let d = ny_date(t);
                let monday = d
                    .checked_sub(
                        jiff::Span::new().days(i64::from(d.weekday().to_monday_zero_offset())),
                    )
                    .unwrap_or(d);
                let wk = ny_midnight(monday);
                let (o, h, l, c, v) = (o[i] / kk, h[i] / kk, l[i] / kk, c[i] / kk, v[i] * kk);
                match cur.as_mut() {
                    Some((w, a)) if *w == wk => a.add(h, l, c, v),
                    _ => {
                        if let Some((w, a)) = cur.take() {
                            b.push(w, a.o, a.h, a.l, a.c, a.v);
                        }
                        cur = Some((wk, Agg::new(o, h, l, c, v)));
                    }
                }
            }
            if let Some((w, a)) = cur {
                b.push(w, a.o, a.h, a.l, a.c, a.v);
            }
        }
        let out = tail(b, limit);
        if out.is_empty() && start.is_none() && end.is_none() {
            return Err(StoreError::UnknownSymbol(symbol.to_string()));
        }
        Ok(out)
    }

    /// Symbols whose median dollar volume over the `window` sessions before `asof` is at
    /// least `min_dv` (no data from after `asof`).
    pub fn liquid(&self, asof: &str, min_dv: f64, window: usize) -> Result<Vec<String>> {
        let cut = bound(Some(asof))?.unwrap_or(i64::MAX);
        let mut by: HashMap<String, Vec<(Ts, f64)>> = HashMap::new();
        crate::daily::scan(
            &self.daily_path(),
            Some(&["symbol", "ts", "c", "v"]),
            &[Prune::TsRange("ts".into(), None, Some(cut))],
            |f| {
                let (s, ts, c, v) = (f.strs("symbol"), f.i64s("ts"), f.f64s("c"), f.f64s("v"));
                for i in 0..f.len() {
                    let (Some(s), Some(t)) = (&s[i], ts[i]) else { continue };
                    if t < cut {
                        let dv = match (c[i], v[i]) {
                            (Some(c), Some(v)) => c * v,
                            _ => f64::NAN,
                        };
                        by.entry(s.clone()).or_default().push((t, dv));
                    }
                }
                Ok(())
            },
        )?;
        let mut out: Vec<(String, f64)> = by
            .into_iter()
            .filter_map(|(s, mut rows)| {
                rows.sort_by(|a, b| b.0.cmp(&a.0));
                let mut dv: Vec<f64> =
                    rows.into_iter().take(window).map(|r| r.1).filter(|x| !x.is_nan()).collect();
                let m = pq::median(&mut dv)?;
                (m >= min_dv).then_some((s, m))
            })
            .collect();
        out.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        Ok(out.into_iter().map(|r| r.0).collect())
    }

    /// The `n` symbols with the highest median dollar volume over the three months before
    /// each month's first day, for every month from `start` to `end` (a ticker set that
    /// knows nothing after the month began). Returns (month start, symbols best first).
    pub fn top_by_dollar_volume(
        &self,
        n: usize,
        start: &str,
        end: Option<&str>,
        candidates: &[String],
        exclude: &[String],
    ) -> Result<Vec<(Ts, Vec<String>)>> {
        let start_t = bound(Some(start))?.unwrap_or(i64::MIN);
        let end_t = bound(Some(end.unwrap_or("2100-01-01")))?.unwrap_or(i64::MAX);
        // `start - INTERVAL 1 MONTH` in New York.
        let lo_t = norsty_core::time::zoned(start_t)
            .checked_sub(jiff::Span::new().months(1))
            .map_or(start_t, |z| z.timestamp().as_second());
        let cand: std::collections::HashSet<String> =
            candidates.iter().map(|s| s.to_ascii_uppercase()).collect();
        let excl: std::collections::HashSet<String> =
            exclude.iter().map(|s| s.to_ascii_uppercase()).collect();
        let month_of = |t: Ts| {
            let d = ny_date(t);
            i32::from(d.year()) * 12 + i32::from(d.month()) - 1
        };
        let mut months = std::collections::BTreeSet::new();
        // (symbol, month) → the month's dollar volumes.
        let mut dv: HashMap<(String, i32), Vec<f64>> = HashMap::new();
        crate::daily::scan(&self.daily_path(), Some(&["symbol", "ts", "c", "v"]), &[], |f| {
            let (s, ts, c, v) = (f.strs("symbol"), f.i64s("ts"), f.f64s("c"), f.f64s("v"));
            for i in 0..f.len() {
                let Some(t) = ts[i] else { continue };
                if t >= lo_t && t < end_t {
                    months.insert(month_of(t));
                }
                let (Some(s), Some(c)) = (&s[i], c[i]) else { continue };
                if c <= 0.0 || (!cand.is_empty() && !cand.contains(s)) || excl.contains(s) {
                    continue;
                }
                let x = v[i].map_or(f64::NAN, |v| c * v);
                dv.entry((s.clone(), month_of(t))).or_default().push(x);
            }
            Ok(())
        })?;
        let mut syms: HashMap<&str, ()> = HashMap::new();
        for (s, _) in dv.keys() {
            syms.insert(s.as_str(), ());
        }
        let mut out = Vec::new();
        for m in months {
            let mut ranked: Vec<(f64, &str)> = Vec::new();
            for s in syms.keys() {
                let mut all: Vec<f64> = Vec::new();
                for back in 1..=3 {
                    if let Some(v) = dv.get(&((*s).to_string(), m - back)) {
                        all.extend(v.iter().copied());
                    }
                }
                let count = all.len();
                all.retain(|x| !x.is_nan());
                if count >= 40
                    && let Some(med) = pq::median(&mut all)
                {
                    ranked.push((med, s));
                }
            }
            if ranked.is_empty() {
                continue;
            }
            ranked.sort_by(|a, b| {
                b.0.partial_cmp(&a.0)
                    .unwrap_or(std::cmp::Ordering::Equal)
                    .then_with(|| a.1.cmp(b.1))
            });
            let year = i16::try_from(m.div_euclid(12)).unwrap_or(2000);
            let month = i8::try_from(m.rem_euclid(12) + 1).unwrap_or(1);
            let t = ny_midnight(jiff::civil::date(year, month, 1));
            out.push((t, ranked.into_iter().take(n).map(|r| r.1.to_string()).collect()));
        }
        // Month starts are New York midnight, a little after the UTC month start.
        let first = start
            .get(..10)
            .and_then(|s| s.parse::<Date>().ok())
            .and_then(|d| {
                d.first_of_month()
                    .to_datetime(jiff::civil::Time::midnight())
                    .to_zoned_datetime(jiff::tz::TimeZone::UTC)
                    .ok()
            })
            .map_or(i64::MIN, |z| z.timestamp().as_second() - 86400);
        Ok(out.into_iter().filter(|(t, _)| *t >= first).collect())
    }

    /// The last `n` daily closes of each symbol (split adjusted), one read for the list.
    pub fn sparklines(&self, symbols: &[String], n: usize) -> Result<HashMap<String, Sparkline>> {
        let syms: Vec<String> = symbols.iter().map(|s| check_symbol(s)).collect::<Result<_>>()?;
        if syms.is_empty() {
            return Ok(HashMap::new());
        }
        let f = crate::daily::read(
            &self.daily_path(),
            Some(&["symbol", "ts", "c"]),
            &[Prune::StrIn("symbol".into(), syms.clone())],
        )?;
        let (s, ts, c) = (f.strs("symbol"), f.i64s("ts"), f.f64s("c"));
        let mut by: HashMap<String, Vec<(Ts, f64)>> = HashMap::new();
        for i in 0..f.len() {
            let (Some(sym), Some(t), Some(c)) = (&s[i], ts[i], c[i]) else { continue };
            if syms.contains(sym) {
                by.entry(sym.clone()).or_default().push((t, c));
            }
        }
        let mut out = HashMap::new();
        for (sym, mut rows) in by {
            rows.sort_by_key(|r| r.0);
            let rows = &rows[rows.len().saturating_sub(n)..];
            let splits = self.splits(&sym)?;
            let closes: Vec<f64> = rows
                .iter()
                .map(|(t, c)| {
                    let d = ny_date(*t);
                    let k: f64 = splits.iter().filter(|(sd, _)| *sd > d).map(|(_, r)| r).product();
                    c / k
                })
                .collect();
            let Some(&last) = closes.last() else { continue };
            let prev = if closes.len() > 1 { closes[closes.len() - 2] } else { last };
            out.insert(
                sym,
                Sparkline {
                    c: closes.iter().map(|x| (x * 1e4).round() / 1e4).collect(),
                    last,
                    chg: if prev != 0.0 { last / prev - 1.0 } else { 0.0 },
                },
            );
        }
        Ok(out)
    }

    fn calendar_frame(&self) -> Result<Frame> {
        Ok(pq::read(&self.meta_path("calendar"), None, &[])?.sorted(&["date"]))
    }

    /// Calendar rows from `start` to `end` (dates as strings, both included).
    pub fn calendar_rows(
        &self,
        start: Option<&str>,
        end: Option<&str>,
    ) -> Result<Vec<CalendarRow>> {
        let f = self.calendar_frame()?;
        let (d, o, c) = (f.strs("date"), f.strs("open"), f.strs("close"));
        Ok((0..f.len())
            .filter_map(|i| {
                let date = d[i].clone()?;
                let ok = start.is_none_or(|s| date.as_str() >= s)
                    && end.is_none_or(|e| date.as_str() <= e);
                ok.then(|| CalendarRow {
                    date,
                    open: o[i].clone().unwrap_or_default(),
                    close: c[i].clone().unwrap_or_default(),
                })
            })
            .collect())
    }

    /// The whole exchange calendar.
    pub fn calendar(&self) -> Result<Calendar> {
        let f = self.calendar_frame()?;
        let (d, o, c) = (f.strs("date"), f.strs("open"), f.strs("close"));
        let (so, sc) = (f.strs("session_open"), f.strs("session_close"));
        let rows: Vec<[String; 5]> = (0..f.len())
            .map(|i| {
                [
                    d[i].clone().unwrap_or_default(),
                    o[i].clone().unwrap_or_default(),
                    c[i].clone().unwrap_or_default(),
                    so[i].clone().unwrap_or_else(|| "04:00".into()),
                    sc[i].clone().unwrap_or_else(|| "20:00".into()),
                ]
            })
            .collect();
        Ok(Calendar::from_rows(
            rows.iter().map(|r| {
                [r[0].as_str(), r[1].as_str(), r[2].as_str(), r[3].as_str(), r[4].as_str()]
            }),
        ))
    }
}

/// A null price or volume in [`Minutes`].
const NULL: i64 = i64::MIN;
const PRE: u8 = 0;
const RTH: u8 = 1;
const POST: u8 = 2;
/// A session name other than the three (kept in `Minutes::other`).
const OTHER: u8 = 3;
const NONE: u8 = 4;

/// 1m bars as the files keep them (prices in 1/10,000, sessions as codes), decoded
/// straight from the Arrow batches: the hot path of every intraday chart and backtest.
#[derive(Debug, Default)]
struct Minutes {
    ts: Vec<Ts>,
    o: Vec<i64>,
    h: Vec<i64>,
    l: Vec<i64>,
    c: Vec<i64>,
    v: Vec<i64>,
    ses: Vec<u8>,
    other: HashMap<usize, String>,
}

impl Minutes {
    /// The rows of the files in `[start, end)`, regular session only when `rth`, in time
    /// order (the files are read in parallel).
    fn read(files: &[PathBuf], start: Option<Ts>, end: Option<Ts>, rth: bool) -> Result<Self> {
        use rayon::prelude::*;
        let parts: Vec<Minutes> =
            files.par_iter().map(|f| Self::read_one(f, start, end, rth)).collect::<Result<_>>()?;
        let mut m = Minutes::default();
        for p in parts {
            let base = m.ts.len();
            m.other.extend(p.other.into_iter().map(|(i, s)| (base + i, s)));
            m.ts.extend(p.ts);
            m.o.extend(p.o);
            m.h.extend(p.h);
            m.l.extend(p.l);
            m.c.extend(p.c);
            m.v.extend(p.v);
            m.ses.extend(p.ses);
        }
        if !m.ts.windows(2).all(|w| w[0] <= w[1]) {
            let mut idx: Vec<usize> = (0..m.ts.len()).collect();
            idx.sort_by_key(|&i| m.ts[i]);
            let pick = |v: &[i64]| idx.iter().map(|&i| v[i]).collect::<Vec<_>>();
            let other = idx
                .iter()
                .enumerate()
                .filter_map(|(new, old)| m.other.get(old).map(|s| (new, s.clone())))
                .collect();
            m = Minutes {
                ts: pick(&m.ts),
                o: pick(&m.o),
                h: pick(&m.h),
                l: pick(&m.l),
                c: pick(&m.c),
                v: pick(&m.v),
                ses: idx.iter().map(|&i| m.ses[i]).collect(),
                other,
            };
        }
        Ok(m)
    }

    fn read_one(f: &Path, start: Option<Ts>, end: Option<Ts>, rth: bool) -> Result<Self> {
        use arrow::{
            array::{Array, Int64Array, StringArray},
            compute::cast,
            datatypes::{DataType, TimeUnit},
        };
        let mut m = Minutes::default();
        let prunes = [Prune::TsRange("ts".into(), start, end)];
        let cols = ["ts", "o", "h", "l", "c", "v", "session"];
        let err = |e: arrow::error::ArrowError| pq::PqError::Arrow(e);
        let ints = |b: &arrow::array::RecordBatch, name: &str| -> pq::Result<Option<Int64Array>> {
            let Some(a) = b.column_by_name(name) else { return Ok(None) };
            let a = cast(a, &DataType::Int64).map_err(err)?;
            Ok(a.as_any().downcast_ref::<Int64Array>().cloned())
        };
        pq::scan_batches(f, Some(&cols), &prunes, |b| {
            let unit = match b.schema().field_with_name("ts").map(|f| f.data_type().clone()) {
                Ok(DataType::Timestamp(u, _)) => match u {
                    TimeUnit::Second => 1,
                    TimeUnit::Millisecond => 1_000,
                    TimeUnit::Microsecond => 1_000_000,
                    TimeUnit::Nanosecond => 1_000_000_000,
                },
                _ => 1,
            };
            let Some(ts) = ints(b, "ts")? else { return Ok(()) };
            let cols = [ints(b, "o")?, ints(b, "h")?, ints(b, "l")?, ints(b, "c")?, ints(b, "v")?];
            let ses = match b.column_by_name("session") {
                Some(a) => cast(a, &DataType::Utf8)
                    .map_err(err)?
                    .as_any()
                    .downcast_ref::<StringArray>()
                    .cloned(),
                None => None,
            };
            let get = |a: &Option<Int64Array>, i: usize| match a {
                Some(a) if !a.is_null(i) => a.value(i),
                _ => NULL,
            };
            for i in 0..b.num_rows() {
                if ts.is_null(i) {
                    continue;
                }
                let t = ts.value(i).div_euclid(unit);
                if start.is_some_and(|s| t < s) || end.is_some_and(|e| t >= e) {
                    continue;
                }
                let (code, name) = match &ses {
                    Some(s) if !s.is_null(i) => match s.value(i) {
                        "pre" => (PRE, None),
                        "rth" => (RTH, None),
                        "post" => (POST, None),
                        o => (OTHER, Some(o.to_string())),
                    },
                    _ => (NONE, None),
                };
                if rth && code != RTH {
                    continue;
                }
                if let Some(n) = name {
                    m.other.insert(m.ts.len(), n);
                }
                m.ts.push(t);
                m.o.push(get(&cols[0], i));
                m.h.push(get(&cols[1], i));
                m.l.push(get(&cols[2], i));
                m.c.push(get(&cols[3], i));
                m.v.push(get(&cols[4], i));
                m.ses.push(code);
            }
            Ok(())
        })?;
        Ok(m)
    }

    fn name(&self, i: usize) -> String {
        match self.ses[i] {
            PRE => "pre".into(),
            RTH => "rth".into(),
            POST => "post".into(),
            OTHER => self.other.get(&i).cloned().unwrap_or_default(),
            _ => String::new(),
        }
    }
}
