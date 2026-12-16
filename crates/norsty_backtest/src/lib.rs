//! The backtest of P&F strategies (plan P4).
//!
//! [`run`] walks the bars in order. At each bar it first fills the target the strategy set
//! at the bar before (at this bar's open, or at the previous close if asked), then hands the
//! closed bar to the strategy through [`norsty_strategy::Driver`]. A decision therefore never
//! trades on the bar that made it. Fills pay Alpaca's fees (SEC and TAF on sales, CAT; no
//! commission on US stocks) and a slippage in basis points.
//!
//! Bars are given as traded. When a split takes effect the position's shares are multiplied
//! by the ratio and the strategy's chart is rebuilt from the history adjusted for the splits
//! known by then ([`norsty_pnf::adjust`]), so the chart is the one a chartist had that day.
//! Dividends are not paid into the cash yet.
//!
//! [`study`] runs the book's event study: what happened after each pattern and count.
//! [`emu`] runs the same strategy against the emulated Alpaca account (the second stage).
//! [`paper`] plans the next session after a close and sends it through the order path.
//! [`ledger`] keeps every variant tried and judges the best with the deflated Sharpe.

pub mod emu;
pub mod ledger;
pub mod optimise;
pub mod paper;
pub mod stats;
pub mod study;

use norsty_emu::costs::alpaca;
use norsty_emu::events::Side as FeeSide;
use norsty_pnf::Bar;
use norsty_pnf::adjust::Split;
use norsty_pnf::construction::BuildError;
use norsty_strategy::{Decision, Driver, Step, Strategy, Trace};
use serde::{Deserialize, Serialize};

/// When a target is filled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillAt {
    /// At the next bar's open (the default: the decision is made after the close).
    NextOpen,
    /// At the close of the bar that made the decision (optimistic; for comparison only).
    SameClose,
    /// At the middle of the high and low of the bar that made the decision: the book's
    /// dealing in its optimisation chapter (ch. 8), kept to compare with it.
    SameMid,
}

/// Which fees fills pay.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Fees {
    /// Alpaca's US stock fees on the fill's day.
    Alpaca,
    /// This percent of each fill's value, either way: the book's 1.5% (ch. 8).
    Percent(f64),
    /// None (to isolate other effects).
    None,
}

/// Whether positions are in whole shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Shares {
    Whole,
    Fractional,
}

/// How a run trades.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub cash: f64,
    pub slippage_bps: f64,
    pub fill_at: FillAt,
    pub shares: Shares,
    pub fees: Fees,
    /// Bars in a year, for annualised figures (252 for daily bars).
    pub bars_per_year: f64,
    /// Whether the report carries the run trace (`norsty trace`, the MCP tools).
    pub trace: Trace,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            cash: 100_000.0,
            slippage_bps: 5.0,
            fill_at: FillAt::NextOpen,
            shares: Shares::Whole,
            fees: Fees::Alpaca,
            bars_per_year: 252.0,
            trace: Trace::Off,
        }
    }
}

/// The bars of one symbol as traded, their times (epoch seconds) and its splits.
#[derive(Debug, Clone, Copy)]
pub struct Input<'a> {
    pub bars: &'a [Bar],
    pub times: &'a [i64],
    pub splits: &'a [Split],
}

/// One fill.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Fill {
    pub bar: usize,
    /// Positive buys, negative sells.
    pub qty: f64,
    pub price: f64,
    pub fees: f64,
}

/// A position opened and closed.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub entry_bar: usize,
    pub exit_bar: usize,
    /// Profit after fees, in cash.
    pub pl: f64,
    /// Return on the cash put in, after fees.
    pub ret: f64,
}

/// The figures of a run.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Metrics {
    pub total_return: f64,
    pub cagr: f64,
    pub max_drawdown: f64,
    pub sharpe: f64,
    pub trades: usize,
    pub win_rate: f64,
    /// The share of bars with a position.
    pub exposure: f64,
    pub fees: f64,
}

/// The result of a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    /// Equity at each bar's close.
    pub equity: Vec<f64>,
    pub decisions: Vec<Decision>,
    pub fills: Vec<Fill>,
    pub trades: Vec<Trade>,
    pub metrics: Metrics,
    /// The steps of the run when `Config::trace` is on, else empty.
    pub trace: Vec<Step>,
}

#[derive(Debug, thiserror::Error)]
pub enum BacktestError {
    #[error("the chart: {0}")]
    Chart(#[from] BuildError),
    #[error("bars and times differ in length")]
    Lengths,
    #[error("the emulator: {0}")]
    Emulator(String),
}

/// The bars `0..end` as a reader at bar `end` sees them: adjusted for the splits that took
/// effect after each bar and by `end`.
pub(crate) fn adjusted_history(bars: &[Bar], splits: &[Split], end: usize) -> Vec<Bar> {
    let known: Vec<&Split> = splits.iter().filter(|s| s.bar <= end && s.ratio > 0.0).collect();
    bars[..end]
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let f: f64 = known.iter().filter(|s| s.bar > i).map(|s| s.ratio).product();
            Bar { open: b.open / f, high: b.high / f, low: b.low / f, close: b.close / f }
        })
        .collect()
}

/// The ledger of one run.
struct Book<'a> {
    config: &'a Config,
    times: &'a [i64],
    cash: f64,
    shares: f64,
    fills: Vec<Fill>,
    trades: Vec<Trade>,
    /// The open position's first fill bar and the cash it took, net of what it gave back.
    open: Option<(usize, f64)>,
    fees: f64,
}

impl Book<'_> {
    /// Trades to `target` (a fraction of equity) at `price` on bar `bar`.
    fn fill(&mut self, bar: usize, target: f64, price: f64) {
        if !(price.is_finite() && price > 0.0) {
            return;
        }
        let equity = self.cash + self.shares * price;
        let want = target * equity / price;
        let want = match self.config.shares {
            Shares::Whole => want.trunc(),
            Shares::Fractional => want,
        };
        let qty = want - self.shares;
        if qty.abs() < 1e-9 {
            return;
        }
        let slip = self.config.slippage_bps / 10_000.0;
        let dealt = if qty > 0.0 { price * (1.0 + slip) } else { price * (1.0 - slip) };
        let side = if qty > 0.0 { FeeSide::Buy } else { FeeSide::Sell };
        let fees = match self.config.fees {
            Fees::Alpaca => {
                alpaca(side, qty.abs(), dealt, self.times.get(bar).copied().unwrap_or(0)).total
            }
            Fees::Percent(pct) => qty.abs() * dealt * pct / 100.0,
            Fees::None => 0.0,
        };
        self.cash -= qty * dealt + fees;
        self.fees += fees;
        self.shares = want;
        self.fills.push(Fill { bar, qty, price: dealt, fees });
        let outlay = qty * dealt + fees;
        match self.open {
            Some((entry, put_in)) if self.shares.abs() < 1e-9 => {
                let pl = -(put_in + outlay);
                let ret = if put_in.abs() > 0.0 { pl / put_in.abs() } else { 0.0 };
                self.trades.push(Trade { entry_bar: entry, exit_bar: bar, pl, ret });
                self.open = None;
            }
            Some((entry, put_in)) => self.open = Some((entry, put_in + outlay)),
            None => self.open = Some((bar, outlay)),
        }
    }
}

/// The bar of the first split after `from` (the bars up to it read in one set of prices),
/// or `len`.
pub(crate) fn next_split(splits: &[Split], from: usize, len: usize) -> usize {
    splits
        .iter()
        .filter(|s| s.bar > from && s.ratio > 0.0)
        .map(|s| s.bar)
        .min()
        .unwrap_or(len)
        .min(len)
}

/// Runs a strategy over one symbol.
pub fn run<S: Strategy>(
    strategy: S,
    input: Input<'_>,
    config: &Config,
) -> Result<Report, BacktestError> {
    if input.bars.len() != input.times.len() {
        return Err(BacktestError::Lengths);
    }
    let mut driver = Driver::new(strategy)?.traced(config.trace);
    driver.prepare(&input.bars[..next_split(input.splits, 0, input.bars.len())])?;
    let mut book = Book {
        config,
        times: input.times,
        cash: config.cash,
        shares: 0.0,
        fills: Vec::new(),
        trades: Vec::new(),
        open: None,
        fees: 0.0,
    };
    let mut pending: Option<f64> = None;
    let mut equity = Vec::with_capacity(input.bars.len());
    let mut decisions = Vec::new();
    let mut exposed = 0usize;
    for (i, bar) in input.bars.iter().enumerate() {
        let splits_now: f64 =
            input.splits.iter().filter(|s| s.bar == i && s.ratio > 0.0).map(|s| s.ratio).product();
        if (splits_now - 1.0).abs() > f64::EPSILON {
            book.shares *= splits_now;
            driver.rebuild(&adjusted_history(input.bars, input.splits, i))?;
            driver.prepare(&input.bars[i..next_split(input.splits, i, input.bars.len())])?;
        }
        if let Some(target) = pending.take() {
            book.fill(i, target, bar.open);
        }
        if book.shares.abs() > 1e-9 {
            exposed += 1;
        }
        if let Some(decision) = driver.bar(*bar) {
            decisions.push(decision);
            match config.fill_at {
                FillAt::NextOpen => pending = Some(decision.target),
                FillAt::SameClose => book.fill(i, decision.target, bar.close),
                FillAt::SameMid => book.fill(i, decision.target, (bar.high + bar.low) / 2.0),
            }
        }
        equity.push(book.cash + book.shares * bar.close);
    }
    let metrics = metrics(&equity, &book.trades, exposed, book.fees, config);
    let trace = driver.take_trace();
    Ok(Report { equity, decisions, fills: book.fills, trades: book.trades, metrics, trace })
}

fn metrics(
    equity: &[f64],
    trades: &[Trade],
    exposed: usize,
    fees: f64,
    config: &Config,
) -> Metrics {
    let n = equity.len();
    let last = equity.last().copied().unwrap_or(config.cash);
    let total_return = last / config.cash - 1.0;
    let years = n as f64 / config.bars_per_year;
    let cagr =
        if years > 0.0 && last > 0.0 { (last / config.cash).powf(1.0 / years) - 1.0 } else { 0.0 };
    let mut peak = config.cash;
    let mut max_drawdown: f64 = 0.0;
    for &v in equity {
        peak = peak.max(v);
        max_drawdown = max_drawdown.min(v / peak - 1.0);
    }
    let rets = ledger::equity_returns(equity, config.cash);
    let mean = rets.iter().sum::<f64>() / rets.len().max(1) as f64;
    let var = rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>()
        / rets.len().saturating_sub(1).max(1) as f64;
    let sharpe = if var > 0.0 { mean / var.sqrt() * config.bars_per_year.sqrt() } else { 0.0 };
    let wins = trades.iter().filter(|t| t.pl > 0.0).count();
    Metrics {
        total_return,
        cagr,
        max_drawdown,
        sharpe,
        trades: trades.len(),
        win_rate: if trades.is_empty() { 0.0 } else { wins as f64 / trades.len() as f64 },
        exposure: if n == 0 { 0.0 } else { exposed as f64 / n as f64 },
        fees,
    }
}
