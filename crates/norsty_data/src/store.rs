//! Reads of the store: what the charts and the backtests ask for.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

use jiff::{ToSpan, civil::Date};
use norsty_market::{
    Bars,
    bars::tf_minutes,
    time::{Ts, ny_date, ny_midnight, parse_bound, zoned},
};
use parking_lot::Mutex;

use crate::{
    calendar::Calendar,
    daily::{self, Rows},
    layout::{DAILY, Layout, year_of},
    minutes::{self, Wanted},
    pq::{self, Prune, median},
};

/// What can go wrong with the store and its downloads.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("unknown symbol: {0}")]
    UnknownSymbol(String),
    #[error("{0}")]
    BadRequest(String),
    #[error("store: {0}")]
    File(#[from] pq::PqError),
    #[error("Alpaca: {0}")]
    Download(#[from] norsty_alpaca::BrokerError),
}

pub type Result<T> = std::result::Result<T, StoreError>;

/// Prices adjusted for splits (charts) or as traded that day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Adjust {
    Split,
    Raw,
}

/// The regular session only, or with pre-market and after-hours.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSel {
    Rth,
    Ext,
}

/// `(ex-date, ratio)` of a symbol's splits, oldest first.
type Splits = Vec<(Date, f64)>;

/// The store over a data root.
#[derive(Debug)]
pub struct Store {
    layout: Layout,
    /// The splits of every symbol, while their file and the day stay the same.
    splits: Mutex<Option<(SystemTime, Date, Arc<HashMap<String, Splits>>)>>,
}

/// A bound of a range: a date is New York midnight, a bare date-time New York time.
fn bound(s: Option<&str>) -> Result<Option<Ts>> {
    s.map(|s| parse_bound(s).ok_or_else(|| StoreError::BadRequest(format!("bad time: {s}"))))
        .transpose()
}

/// The split factor of a bar at `t`: raw price / factor = adjusted price. A split counts for
/// the bars before New York midnight of its ex-date.
#[derive(Debug, Clone, Default)]
pub(crate) struct Factor(Vec<(Ts, f64)>);

impl Factor {
    fn new(splits: &[(Date, f64)]) -> Self {
        let mut k = 1.0;
        let mut steps: Vec<(Ts, f64)> = Vec::with_capacity(splits.len());
        for (day, ratio) in splits.iter().rev() {
            k *= ratio;
            steps.push((ny_midnight(*day), k));
        }
        steps.reverse();
        Self(steps)
    }

    pub(crate) fn at(&self, t: Ts) -> f64 {
        self.0.iter().find(|(day, _)| t < *day).map_or(1.0, |(_, k)| *k)
    }
}

/// Bars being folded into one, in time order.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Agg {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

impl Agg {
    pub(crate) const fn new(open: f64, high: f64, low: f64, close: f64, volume: f64) -> Self {
        Self { open, high, low, close, volume }
    }

    pub(crate) const fn add(&mut self, next: &Self) {
        self.high = self.high.max(next.high);
        self.low = self.low.min(next.low);
        self.close = next.close;
        self.volume += next.volume;
    }
}

fn tail(bars: Bars, limit: Option<usize>) -> Bars {
    match limit {
        Some(n) if n > 0 && bars.len() > n => bars.tail(n),
        _ => bars,
    }
}

/// The week of a day, by its Monday.
fn monday(day: Date) -> Date {
    day.saturating_sub(i64::from(day.weekday().to_monday_zero_offset()).days())
}

/// Months since year 0.
fn month_of(t: Ts) -> i32 {
    let day = ny_date(t);
    i32::from(day.year()) * 12 + i32::from(day.month()) - 1
}

impl Store {
    /// The store over `root`.
    pub fn open(root: impl AsRef<Path>) -> Self {
        Self { layout: Layout::new(root.as_ref()), splits: Mutex::new(None) }
    }

    pub const fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn calendar(&self) -> Result<Calendar> {
        Ok(Calendar::load(&self.layout)?)
    }

    /// A symbol's splits up to today, oldest first.
    pub fn splits(&self, symbol: &str) -> Result<Splits> {
        let path = self.layout.meta("splits");
        let Ok(changed) = path.metadata().and_then(|m| m.modified()) else {
            return Ok(Vec::new());
        };
        let today = ny_date(norsty_market::clock::wall());
        let mut kept = self.splits.lock();
        if let Some((at, day, all)) = kept.as_ref()
            && (*at, *day) == (changed, today)
        {
            return Ok(all.get(symbol).cloned().unwrap_or_default());
        }
        let f = pq::read(&path, Some(&["symbol", "ex_date", "ratio"]), &[])?;
        let mut all: HashMap<String, Splits> = HashMap::new();
        for ((symbol, day), ratio) in
            f.strs("symbol").into_iter().zip(f.dates("ex_date")).zip(f.f64s("ratio"))
        {
            if let (Some(symbol), Some(day), Some(ratio)) = (symbol, day, ratio)
                && ratio > 0.0
                && day <= today
            {
                all.entry(symbol).or_default().push((day, ratio));
            }
        }
        all.values_mut().for_each(|splits| splits.sort_by_key(|(day, _)| *day));
        let out = all.get(symbol).cloned().unwrap_or_default();
        *kept = Some((changed, today, Arc::new(all)));
        Ok(out)
    }

    /// Cash dividends as (ex-date New York midnight, amount per share in today's split
    /// units), oldest first. Prices do not include them.
    pub fn dividends(&self, symbol: &str) -> Result<Vec<(Ts, f64)>> {
        let path = self.layout.meta("dividends");
        if !path.exists() {
            return Ok(Vec::new());
        }
        let only = [Prune::StrIn("symbol", vec![symbol.to_owned()])];
        let f = pq::read(&path, Some(&["symbol", "ex_date", "rate"]), &only)?;
        let (symbols, days, rates) = (f.texts("symbol"), f.dates("ex_date"), f.f64s("rate"));
        let factor = Factor::new(&self.splits(symbol)?);
        let mut out: Vec<(Ts, f64)> = (0..f.len())
            .filter(|i| symbols.value(*i) == symbol)
            .filter_map(|i| Some((ny_midnight(days[i]?), rates[i].filter(|r| *r > 0.0)?)))
            .map(|(t, rate)| (t, rate / factor.at(t)))
            .collect();
        out.sort_by_key(|(t, _)| *t);
        Ok(out)
    }

    /// The newest `limit` bars of `symbol` in `[start, end)` in the timeframe `tf`.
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
        let symbol = norsty_market::ticker(symbol)
            .ok_or_else(|| StoreError::UnknownSymbol(symbol.to_owned()))?;
        let minutes = tf_minutes(tf)
            .ok_or_else(|| StoreError::BadRequest(format!("unknown timeframe: {tf}")))?;
        let factor = match adjust {
            Adjust::Split => Factor::new(&self.splits(&symbol)?),
            Adjust::Raw => Factor::default(),
        };
        let (from, to) = (bound(start)?, bound(end)?);
        if minutes >= DAILY {
            let bars = self.daily(&symbol, minutes, from, to, &factor)?;
            return Ok(tail(bars, limit));
        }
        let in_range = |year: i16| {
            from.is_none_or(|t| year_of(t) <= year) && to.is_none_or(|t| year_of(t) >= year)
        };
        let ones = self.layout.intraday_files(1, &symbol);
        let fives = if minutes.is_multiple_of(5) {
            self.layout.intraday_files(5, &symbol)
        } else {
            Vec::new()
        };
        if ones.is_empty() && fives.is_empty() {
            return Err(StoreError::UnknownSymbol(symbol));
        }
        let years: BTreeSet<i16> =
            ones.iter().chain(&fives).map(|(year, _)| *year).filter(|y| in_range(*y)).collect();
        let calendar = self.calendar().unwrap_or_default();
        // Without a start, only as many years back as the limit needs.
        let mut back = if from.is_none() && limit.is_some() { 1 } else { years.len() };
        loop {
            let some: BTreeSet<i16> = years.iter().rev().take(back).copied().collect();
            let of = |files: &[(i16, PathBuf)]| -> Vec<PathBuf> {
                let mine = files.iter().filter(|(year, _)| some.contains(year));
                mine.map(|(_, path)| path.clone()).collect()
            };
            let (ones, fives) = (of(&ones), of(&fives));
            let wanted =
                Wanted { ones: &ones, fives: &fives, minutes, from, to, session, factor: &factor };
            let bars = minutes::read(&wanted, &calendar)?;
            if back >= years.len() || limit.is_none_or(|n| bars.len() >= n) {
                return Ok(tail(bars, limit));
            }
            back *= 2;
        }
    }

    /// Daily bars, or weekly ones from Monday.
    fn daily(
        &self,
        symbol: &str,
        minutes: u32,
        from: Option<Ts>,
        to: Option<Ts>,
        factor: &Factor,
    ) -> Result<Bars> {
        let symbols = [symbol.to_owned()];
        let rows = Rows { symbols: Some(&symbols), from, to };
        let years = daily::scan(&self.layout, &rows, &["o", "h", "l", "c", "v"], |f| {
            let [o, h, l, c, v] = ["o", "h", "l", "c", "v"].map(|name| f.f64n(name));
            let times = f.i64s("ts").into_iter().flatten().enumerate();
            times
                .map(|(i, t)| {
                    let k = factor.at(t);
                    (t, Agg::new(o[i] / k, h[i] / k, l[i] / k, c[i] / k, v[i] * k))
                })
                .collect::<Vec<_>>()
        })?;
        let days = years.into_iter().flatten();
        let bars: Vec<(Ts, Agg)> = if minutes == DAILY {
            days.collect()
        } else {
            days.fold(Vec::new(), |mut weeks: Vec<(Ts, Agg)>, (t, day)| {
                let start = ny_midnight(monday(ny_date(t)));
                match weeks.last_mut() {
                    Some((week, bar)) if *week == start => bar.add(&day),
                    _ => weeks.push((start, day)),
                }
                weeks
            })
        };
        if bars.is_empty() && from.is_none() && to.is_none() {
            return Err(StoreError::UnknownSymbol(symbol.to_owned()));
        }
        let mut out = Bars::with_capacity(bars.len());
        for (t, b) in bars {
            out.push(t, b.open, b.high, b.low, b.close, b.volume);
        }
        Ok(out)
    }

    /// The `n` symbols with the highest median dollar volume over the three months before
    /// each month's first day, best first, for every month from `start` to `end`: a choice
    /// that knows nothing after the month began.
    pub fn top_by_dollar_volume(
        &self,
        n: usize,
        start: Date,
        end: Option<Date>,
        exclude: &HashSet<String>,
    ) -> Result<Vec<(Ts, Vec<String>)>> {
        type Volumes = HashMap<String, BTreeMap<i32, Vec<f64>>>;
        let first = month_of(ny_midnight(start));
        let from = ny_midnight(start.first_of_month().saturating_sub(3.months()));
        let to = end.map(ny_midnight);
        let rows = Rows { from: Some(from), to, ..Rows::default() };
        let years = daily::scan(&self.layout, &rows, &["c", "v"], |f| {
            let (names, closes, volumes) = (f.texts("symbol"), f.f64s("c"), f.f64s("v"));
            let mut out: Volumes = HashMap::new();
            let mut months = BTreeSet::new();
            // The rows are sorted by symbol: one lookup for a run of them.
            let times = f.i64s("ts");
            let mut at = 0;
            while at < f.len() {
                let name = names.value(at);
                let end = (at..f.len()).find(|i| names.value(*i) != name).unwrap_or(f.len());
                let mut mine: BTreeMap<i32, Vec<f64>> = BTreeMap::new();
                for i in at..end {
                    let Some(t) = times[i] else { continue };
                    let month = month_of(t);
                    months.insert(month);
                    if let (Some(close), Some(volume)) = (closes[i], volumes[i])
                        && close > 0.0
                    {
                        mine.entry(month).or_default().push(close * volume);
                    }
                }
                if !exclude.contains(name) {
                    out.insert(name.to_owned(), mine);
                }
                at = end;
            }
            (months, out)
        })?;
        let mut months = BTreeSet::new();
        let mut volumes: Volumes = HashMap::new();
        for (year_months, year) in years {
            months.extend(year_months);
            for (symbol, mine) in year {
                volumes.entry(symbol).or_default().extend(mine);
            }
        }
        let mut out = Vec::new();
        for month in months.range(first..) {
            let mut ranked: Vec<(f64, &String)> = Vec::new();
            for (symbol, mine) in &volumes {
                let mut before: Vec<f64> =
                    mine.range(month - 3..*month).flat_map(|(_, v)| v).copied().collect();
                if before.len() >= 40
                    && let Some(middle) = median(&mut before)
                {
                    ranked.push((middle, symbol));
                }
            }
            if ranked.is_empty() {
                continue;
            }
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            let year = i16::try_from(month.div_euclid(12)).unwrap_or(i16::MAX);
            let start = jiff::civil::date(year, month.rem_euclid(12) as i8 + 1, 1);
            // A renamed company keeps its history under the old ticker too: of the tickers with
            // the same trades last month the one that lives longest stands for it.
            let mut best: Vec<&String> = Vec::with_capacity(n);
            let mut seen: HashMap<Vec<u64>, usize> = HashMap::new();
            for (_, symbol) in ranked {
                let last = volumes[symbol].get(&(month - 1)).into_iter().flatten();
                let trades: Vec<u64> = last.map(|v| v.to_bits()).collect();
                let lives = |s: &String| volumes[s].last_key_value().map(|(month, _)| *month);
                match seen.get(&trades) {
                    Some(i) if !trades.is_empty() => {
                        if lives(symbol) > lives(best[*i]) {
                            best[*i] = symbol;
                        }
                    }
                    Some(_) | None if best.len() < n => {
                        seen.insert(trades, best.len());
                        best.push(symbol);
                    }
                    Some(_) | None => break,
                }
            }
            out.push((ny_midnight(start), best.into_iter().cloned().collect()));
        }
        Ok(out)
    }
}

/// `YYYY-MM` of a moment in New York.
pub fn month_name(t: Ts) -> String {
    zoned(t).strftime("%Y-%m").to_string()
}
