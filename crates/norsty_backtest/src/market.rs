//! The prices of a group of stocks on one calendar, as traded, and what a reader sees of
//! them at the close of a bar.
//!
//! A market always has its days. For a strategy on a finer timeframe [`Market::with_bars`]
//! lays that timeframe's bars over them: the run then goes bar by bar, and the days give the
//! group, the splits, the dividends and the history.
//!
//! Prices are kept as they were dealt. A split is applied only to a reader who is past its
//! day, so no price level carries news from the future.

use norsty_market::bars::Tf;
use norsty_market::sessions::Day;
use serde::{Deserialize, Serialize};

/// One bar of one stock, as traded.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Bar {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

impl Bar {
    /// This bar with the next one folded into it.
    const fn then(self, next: Self) -> Self {
        Self {
            open: self.open,
            high: self.high.max(next.high),
            low: self.low.min(next.low),
            close: next.close,
            volume: self.volume + next.volume,
        }
    }

    /// The same bar counted in shares of which there are `ratio` for one.
    fn in_shares(self, ratio: f64) -> Self {
        Self {
            open: self.open / ratio,
            high: self.high / ratio,
            low: self.low / ratio,
            close: self.close / ratio,
            volume: self.volume * ratio,
        }
    }
}

/// One stock over the market's days.
#[derive(Debug, Clone, PartialEq)]
pub struct Stock {
    pub symbol: String,
    /// A bar a day of the market, `None` when the stock did not trade.
    pub bars: Vec<Option<Bar>>,
    /// `(day, ratio)`: from that day on a share is `ratio` shares.
    pub splits: Vec<(usize, f64)>,
    /// `(ex-day, dollars a share as it was that day)`.
    pub dividends: Vec<(usize, f64)>,
    /// Whether the stock was in the group each day; empty when it always was.
    pub member: Vec<bool>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MarketError {
    #[error("the days are not in order")]
    Days,
    #[error("{0}: a value for every day is needed")]
    Lengths(String),
    #[error("{symbol}: a bad price, split or dividend on day {day}")]
    Value { symbol: String, day: usize },
    #[error("{0} is in the market twice")]
    Twice(String),
    #[error("a bar at {0} is on none of the market's days")]
    Stray(i64),
}

/// A group of stocks on one calendar.
#[derive(Debug, Clone, PartialEq)]
pub struct Market {
    times: Vec<i64>,
    stocks: Vec<Stock>,
    /// By stock and day: how many of today's shares one first-day share has become.
    grown: Vec<Vec<f64>>,
    /// The first day a run trades; the days before are history to look back on.
    start: usize,
    /// The bars a run goes by when they are finer than a day.
    fine: Option<Fine>,
}

/// Bars finer than a day.
#[derive(Debug, Clone, PartialEq)]
struct Fine {
    timeframe: Tf,
    times: Vec<i64>,
    /// The day of each bar.
    day_of: Vec<usize>,
    /// By stock and bar.
    bars: Vec<Vec<Option<Bar>>>,
}

impl Market {
    /// `times` are the days' bar times (epoch seconds), oldest first.
    pub fn new(times: Vec<i64>, stocks: Vec<Stock>) -> Result<Self, MarketError> {
        if times.windows(2).any(|w| w[0] >= w[1]) {
            return Err(MarketError::Days);
        }
        let mut grown = Vec::with_capacity(stocks.len());
        for (i, stock) in stocks.iter().enumerate() {
            if stocks[..i].iter().any(|s| s.symbol == stock.symbol) {
                return Err(MarketError::Twice(stock.symbol.clone()));
            }
            grown.push(check(stock, times.len())?);
        }
        Ok(Self { times, stocks, grown, start: 0, fine: None })
    }

    /// The same market with a run starting on `day`.
    #[must_use]
    pub fn starting(mut self, day: usize) -> Self {
        self.start = day.min(self.times.len());
        self
    }

    /// The same market to be run bar by bar: `times` are the bars' starts, oldest first, and
    /// `bars` a row a stock, in the order of the stocks.
    pub fn with_bars(
        mut self,
        timeframe: Tf,
        times: Vec<i64>,
        bars: Vec<Vec<Option<Bar>>>,
    ) -> Result<Self, MarketError> {
        if times.windows(2).any(|w| w[0] >= w[1]) {
            return Err(MarketError::Days);
        }
        let mut day_of = Vec::with_capacity(times.len());
        let mut day = 0;
        let mut whole: Option<Day> = None;
        for &t in &times {
            let now = whole.map_or_else(|| Day::of(t), |d| d.at(t));
            whole = Some(now);
            while self.times.get(day).is_some_and(|start| *start < now.start) {
                day += 1;
            }
            if self.times.get(day).is_none_or(|start| *start >= now.end) {
                return Err(MarketError::Stray(t));
            }
            day_of.push(day);
        }
        if let Some((stock, _)) =
            self.stocks.iter().zip(&bars).find(|(_, row)| row.len() != times.len())
        {
            return Err(MarketError::Lengths(stock.symbol.clone()));
        }
        if bars.len() != self.stocks.len() {
            return Err(MarketError::Lengths("the stocks".to_owned()));
        }
        self.fine = Some(Fine { timeframe, times, day_of, bars });
        Ok(self)
    }

    /// The market as it was after its first `bars` bars: nothing later is in it.
    pub fn until(&self, bars: usize) -> Result<Self, MarketError> {
        let bars = bars.min(self.times().len());
        let days = bars.checked_sub(1).map_or(0, |last| self.day_of(last) + 1);
        let before = |events: &[(usize, f64)]| {
            events.iter().copied().filter(|(day, _)| *day < days).collect::<Vec<_>>()
        };
        let stocks = self
            .stocks
            .iter()
            .map(|stock| {
                let mut kept = stock.bars[..days].to_vec();
                // The bar of a day not over yet would tell its close.
                if self.fine.is_some()
                    && let Some(today) = kept.last_mut()
                {
                    *today = None;
                }
                Stock {
                    symbol: stock.symbol.clone(),
                    bars: kept,
                    splits: before(&stock.splits),
                    dividends: before(&stock.dividends),
                    member: stock.member.iter().copied().take(days).collect(),
                }
            })
            .collect();
        let cut = Self::new(self.times[..days].to_vec(), stocks)?.starting(self.start);
        match &self.fine {
            None => Ok(cut),
            Some(fine) => cut.with_bars(
                fine.timeframe,
                fine.times[..bars].to_vec(),
                fine.bars.iter().map(|row| row[..bars].to_vec()).collect(),
            ),
        }
    }

    #[must_use]
    pub fn timeframe(&self) -> Tf {
        self.fine.as_ref().map_or(Tf::D1, |fine| fine.timeframe)
    }

    /// The first day a run trades.
    #[must_use]
    pub const fn first_day(&self) -> usize {
        self.start
    }

    /// The first bar a run trades.
    #[must_use]
    pub fn start(&self) -> usize {
        self.fine
            .as_ref()
            .map_or(self.start, |fine| fine.day_of.partition_point(|day| *day < self.start))
    }

    /// The bars' times.
    #[must_use]
    pub fn times(&self) -> &[i64] {
        self.fine.as_ref().map_or(&self.times, |fine| &fine.times)
    }

    #[must_use]
    pub fn days(&self) -> &[i64] {
        &self.times
    }

    #[must_use]
    pub fn day_of(&self, bar: usize) -> usize {
        self.fine.as_ref().map_or(bar, |fine| fine.day_of[bar])
    }

    /// Whether `bar` is the last of its day.
    #[must_use]
    pub fn ends_day(&self, bar: usize) -> bool {
        bar + 1 >= self.times().len() || self.day_of(bar + 1) != self.day_of(bar)
    }

    #[must_use]
    pub fn stocks(&self) -> &[Stock] {
        &self.stocks
    }

    /// The bar of `stock` numbered `bar`, as traded.
    #[must_use]
    pub fn bar(&self, stock: usize, bar: usize) -> Option<Bar> {
        self.fine.as_ref().map_or_else(|| self.stocks[stock].bars[bar], |f| f.bars[stock][bar])
    }

    /// The days that began since the bar before `bar`: none within a day.
    fn begun(&self, bar: usize) -> std::ops::Range<usize> {
        let day = self.day_of(bar);
        let first = bar.checked_sub(1).map_or(day, |before| self.day_of(before) + 1);
        first..day + 1
    }

    /// How many shares a share held at the bar before is at `bar`.
    #[must_use]
    pub fn split(&self, stock: usize, bar: usize) -> f64 {
        let days = self.begun(bar);
        let before = days.start.checked_sub(1).map_or(1.0, |d| self.grown[stock][d]);
        self.grown[stock][self.day_of(bar)] / before
    }

    /// The dividend a share held over the night before `bar` is paid, in dollars.
    #[must_use]
    pub fn dividend(&self, stock: usize, bar: usize) -> f64 {
        let days = self.begun(bar);
        if days.is_empty() {
            return 0.0;
        }
        self.stocks[stock].dividends.iter().filter(|(d, _)| days.contains(d)).map(|(_, a)| a).sum()
    }

    /// What a reader knows at the close of `bar`.
    #[must_use]
    pub const fn at(&self, bar: usize) -> View<'_> {
        View { market: self, bar }
    }
}

/// Checks a stock and returns its share growth by day.
fn check(stock: &Stock, days: usize) -> Result<Vec<f64>, MarketError> {
    let member_fits = stock.member.is_empty() || stock.member.len() == days;
    if stock.bars.len() != days || !member_fits {
        return Err(MarketError::Lengths(stock.symbol.clone()));
    }
    let bad = |day| MarketError::Value { symbol: stock.symbol.clone(), day };
    let good = |x: f64| x.is_finite() && x > 0.0;
    for (day, bar) in stock.bars.iter().enumerate() {
        if let Some(b) = bar
            && ![b.open, b.high, b.low, b.close].into_iter().all(good)
        {
            return Err(bad(day));
        }
    }
    for &(day, value) in stock.splits.iter().chain(&stock.dividends) {
        if day >= days || !good(value) {
            return Err(bad(day));
        }
    }
    let mut shares = 1.0;
    Ok((0..days)
        .map(|day| {
            shares *=
                stock.splits.iter().filter(|(d, _)| *d == day).map(|(_, r)| r).product::<f64>();
            shares
        })
        .collect())
}

/// The market as known at the close of a bar: nothing later can be reached through it.
#[derive(Debug, Clone, Copy)]
pub struct View<'a> {
    market: &'a Market,
    bar: usize,
}

impl<'a> View<'a> {
    /// The bar's time, epoch seconds: a daily bar's is its day's midnight in New York.
    #[must_use]
    pub fn time(&self) -> i64 {
        self.market.times()[self.bar]
    }

    /// The time of the bar before, if there was one.
    #[must_use]
    pub fn time_before(&self) -> Option<i64> {
        self.bar.checked_sub(1).map(|b| self.market.times()[b])
    }

    fn today(&self) -> usize {
        self.market.day_of(self.bar)
    }

    /// Minutes of the regular session behind and ahead at the bar's close. The hours of a
    /// day are known before it.
    #[must_use]
    pub fn session(&self) -> (i64, i64) {
        let day = Day::of(self.time());
        let timeframe = self.market.timeframe();
        let now = if timeframe.intraday() {
            (self.time() + timeframe.minutes() * 60).min(day.close)
        } else {
            day.close
        };
        ((now - day.open) / 60, (day.close - now) / 60)
    }

    /// The stocks of the group today that traded in this bar, by index.
    pub fn members(&self) -> impl Iterator<Item = usize> + use<'a> {
        let (market, bar, day) = (self.market, self.bar, self.today());
        market.stocks.iter().enumerate().filter_map(move |(i, s)| {
            let member = s.member.get(day).copied().unwrap_or(true);
            (member && market.bar(i, bar).is_some()).then_some(i)
        })
    }

    #[must_use]
    pub fn symbol(&self, stock: usize) -> &'a str {
        &self.market.stocks[stock].symbol
    }

    /// The bar just closed.
    #[must_use]
    pub fn bar(&self, stock: usize) -> Option<Bar> {
        self.market.bar(stock, self.bar)
    }

    /// The last `n` closes, oldest first, in today's shares (adjusted for the splits up to
    /// today). `None` when the stock did not trade in this bar or has fewer closes.
    #[must_use]
    pub fn closes(&self, stock: usize, n: usize) -> Option<Vec<f64>> {
        self.bar(stock)?;
        let grown = &self.market.grown[stock];
        let now = grown[self.today()];
        let mut out: Vec<f64> = (0..=self.bar)
            .rev()
            .filter_map(|b| {
                let g = grown[self.market.day_of(b)];
                self.market.bar(stock, b).map(|bar| bar.close * g / now)
            })
            .take(n)
            .collect();
        out.reverse();
        (out.len() == n).then_some(out)
    }

    /// The closes of the last `n` days, oldest first, today's being the price now: the same
    /// as [`Self::closes`] on daily bars, and as many days on any finer ones.
    #[must_use]
    pub fn day_closes(&self, stock: usize, n: usize) -> Option<Vec<f64>> {
        let now = self.bar(stock)?.close;
        let grown = &self.market.grown[stock];
        let today = self.today();
        let days = &self.market.stocks[stock].bars[..today];
        let before = days.iter().enumerate().rev();
        let closes =
            before.filter_map(|(day, bar)| Some(bar.as_ref()?.close * grown[day] / grown[today]));
        let mut out: Vec<f64> = std::iter::once(now).chain(closes).take(n).collect();
        out.reverse();
        (out.len() == n).then_some(out)
    }

    /// The day so far, from its first bar to this one.
    #[must_use]
    pub fn day(&self, stock: usize) -> Option<Bar> {
        let today = self.today();
        (0..=self.bar)
            .rev()
            .take_while(|b| self.market.day_of(*b) == today)
            .filter_map(|b| self.market.bar(stock, b))
            .reduce(|later, earlier| earlier.then(later))
    }

    /// The last `n` whole days before today, oldest first, in today's shares; `None` when
    /// there are fewer.
    #[must_use]
    pub fn days_before(&self, stock: usize, n: usize) -> Option<Vec<Bar>> {
        let grown = &self.market.grown[stock];
        let today = self.today();
        let mut out: Vec<Bar> = (0..today)
            .rev()
            .filter_map(|d| {
                let bar = self.market.stocks[stock].bars[d]?;
                Some(bar.in_shares(grown[today] / grown[d]))
            })
            .take(n)
            .collect();
        out.reverse();
        (out.len() == n).then_some(out)
    }
}
