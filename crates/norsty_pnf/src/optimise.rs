//! Optimisation of chart parameters (book ch. 8).
//!
//! The chapter's ground rules: 3-box reversal only (1-box signals are not clear-cut), log
//! scale only (a points box stops fitting once the price moves far), a range of percentage
//! boxes (0.5% to 5% by 0.1%), close-only and high/low construction, entry on the first
//! double-top buy (later buys ignored), exit on the first double-bottom sell or on a
//! trailing stop, since an exit must be guaranteed (no triple or catapult exits). Costs keep
//! tiny trades from winning: 1.5% on entry and on exit, dealt at the middle of the bar.
//! Results come from closed trades only, never an open position. Parameters drift, so the
//! search is repeated on overlapping windows that include the latest data.
//!
//! This module runs the grid on one series. Recording every trial, the deflated Sharpe and
//! running it over a universe belong to the backtest (plan P4), which calls in here.

use serde::{Deserialize, Serialize};

use crate::construction::{BuildError, Chart, Method, ScaleKind, Series, build};
use crate::patterns::{self, Pattern, Rules, Side};
use crate::stops::{Breach, Trail, trailing};

/// Long or short trades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Direction {
    Long,
    Short,
}

/// The price a trade is dealt at on its bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Fill {
    /// The middle of the bar's high and low (the book's choice).
    Mid,
    /// The bar's close.
    Close,
    /// The next bar's open (stricter: the signal is acted on after it is known).
    NextOpen,
}

/// One point of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Params {
    pub box_pct: f64,
    pub method: Method,
    pub reversal: i64,
    /// A percentage trailing stop on the P&F chart as a second exit.
    pub stop_pct: Option<f64>,
}

/// The grid to search.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub boxes_pct: Vec<f64>,
    pub methods: Vec<Method>,
    pub reversal: i64,
    pub stops_pct: Vec<Option<f64>>,
}

impl Grid {
    /// The chapter's grid: 0.5% to 5% by 0.1%, close and high/low, 3-box, no stop.
    #[must_use]
    pub fn book() -> Self {
        Self {
            boxes_pct: (5..=50).map(|t| f64::from(t) / 10.0).collect(),
            methods: vec![Method::Close, Method::HighLow],
            reversal: 3,
            stops_pct: vec![None],
        }
    }

    /// Every combination.
    #[must_use]
    pub fn points(&self) -> Vec<Params> {
        let mut out = Vec::new();
        for &method in &self.methods {
            for &box_pct in &self.boxes_pct {
                for &stop_pct in &self.stops_pct {
                    out.push(Params { box_pct, method, reversal: self.reversal, stop_pct });
                }
            }
        }
        out
    }
}

/// Dealing assumptions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dealing {
    pub direction: Direction,
    /// Commission in percent of the price, charged on entry and on exit.
    pub commission_pct: f64,
    pub fill: Fill,
}

impl Dealing {
    /// The chapter's assumptions: long, 1.5% each way, the middle of the bar.
    #[must_use]
    pub const fn book() -> Self {
        Self { direction: Direction::Long, commission_pct: 1.5, fill: Fill::Mid }
    }
}

/// Why a trade closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Exit {
    Signal,
    Stop,
}

/// A closed trade.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Trade {
    pub entry_bar: usize,
    pub exit_bar: usize,
    pub entry: f64,
    pub exit: f64,
    pub exit_by: Exit,
    /// The return after costs, as a fraction.
    pub net: f64,
}

/// The result of one grid point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trial {
    pub params: Params,
    pub trades: Vec<Trade>,
    /// Compounded return of the closed trades, in percent.
    pub profit_pct: f64,
}

/// The price a trade is dealt at on bar `bar`; `None` when the fill needs a bar that does not
/// exist yet.
fn dealt(series: Series<'_>, bar: usize, fill: Fill) -> Option<f64> {
    match fill {
        Fill::Mid => {
            let high = series.high.map_or(series.close[bar], |h| h[bar]);
            let low = series.low.map_or(series.close[bar], |l| l[bar]);
            Some((high + low) / 2.0)
        }
        Fill::Close => Some(series.close[bar]),
        Fill::NextOpen => {
            let next = bar + 1;
            (next < series.close.len()).then(|| series.open.map_or(series.close[next], |o| o[next]))
        }
    }
}

const fn opens(side: Side, direction: Direction) -> bool {
    matches!((side, direction), (Side::Buy, Direction::Long) | (Side::Sell, Direction::Short))
}

/// The trades of one grid point on a series: the first basic signal the trade's way opens,
/// the first basic signal against it or the trailing stop closes; an open position at the end
/// is left out.
pub fn simulate(
    series: Series<'_>,
    params: &Params,
    dealing: &Dealing,
) -> Result<Vec<Trade>, BuildError> {
    let chart = build(series, params.box_pct, params.reversal, params.method, ScaleKind::Pct)?;
    Ok(trades(series, &chart, params, dealing))
}

fn trades(series: Series<'_>, chart: &Chart, params: &Params, dealing: &Dealing) -> Vec<Trade> {
    let events = patterns::find(chart, &Rules::default());
    let basic: Vec<_> = events
        .iter()
        .filter(|e| {
            matches!(e.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
        })
        .collect();
    let cost = dealing.commission_pct / 100.0;
    let mut out = Vec::new();
    let mut i = 0;
    while i < basic.len() {
        let open = basic[i];
        if !opens(open.side, dealing.direction) {
            i += 1;
            continue;
        }
        let close_signal =
            basic[i + 1..].iter().position(|e| e.side != open.side).map(|j| i + 1 + j);
        let stop_bar = params.stop_pct.and_then(|pct| {
            let side = open.side;
            let stop =
                trailing(chart, open.column, side, Trail::Percent(pct), Breach::AnyBox, &|_| 0.0);
            stop.breached.map(|(_, bar)| bar).filter(|&b| b > open.bar)
        });
        let signal_bar = close_signal.map(|j| basic[j].bar);
        let (exit_bar, exit_by) = match (signal_bar, stop_bar) {
            (Some(s), Some(t)) if t < s => (t, Exit::Stop),
            (Some(s), Some(_) | None) => (s, Exit::Signal),
            (None, Some(t)) => (t, Exit::Stop),
            (None, None) => break,
        };
        let (Some(entry), Some(exit)) =
            (dealt(series, open.bar, dealing.fill), dealt(series, exit_bar, dealing.fill))
        else {
            break;
        };
        let gross = match dealing.direction {
            Direction::Long => exit / entry,
            Direction::Short => entry / exit,
        };
        let net = gross * (1.0 - cost) / (1.0 + cost) - 1.0;
        out.push(Trade { entry_bar: open.bar, exit_bar, entry, exit, exit_by, net });
        // The next trade waits for a fresh signal after this one closed.
        i = basic.iter().position(|e| e.bar > exit_bar).unwrap_or(basic.len());
    }
    out
}

/// Runs every grid point on a series and ranks them by profit, best first.
pub fn optimise(
    series: Series<'_>,
    grid: &Grid,
    dealing: &Dealing,
) -> Result<Vec<Trial>, BuildError> {
    let mut trials = Vec::new();
    for params in grid.points() {
        let trades = simulate(series, &params, dealing)?;
        let profit_pct = (trades.iter().map(|t| 1.0 + t.net).product::<f64>() - 1.0) * 100.0;
        trials.push(Trial { params, trades, profit_pct });
    }
    trials.sort_by(|a, b| b.profit_pct.total_cmp(&a.profit_pct));
    Ok(trials)
}

/// The best parameters of one window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Window {
    pub from: usize,
    /// The last bar the window saw: its parameters are known from this bar on.
    pub to: usize,
    pub best: Option<Trial>,
}

/// Re-optimises on overlapping windows of `length` bars, one ending every `every` bars, each
/// seeing only its own bars: the parameters chosen at bar `to` use nothing after it.
pub fn rolling(
    series: Series<'_>,
    grid: &Grid,
    dealing: &Dealing,
    length: usize,
    every: usize,
) -> Result<Vec<Window>, BuildError> {
    let n = series.close.len();
    let mut out = Vec::new();
    if length == 0 || every == 0 || n < length {
        return Ok(out);
    }
    let mut end = length;
    while end <= n {
        let from = end - length;
        let window = Series {
            close: &series.close[from..end],
            high: series.high.map(|v| &v[from..end]),
            low: series.low.map(|v| &v[from..end]),
            open: series.open.map(|v| &v[from..end]),
        };
        let mut trials = optimise(window, grid, dealing)?;
        let best = (!trials.is_empty()).then(|| trials.swap_remove(0)).map(|mut t| {
            for trade in &mut t.trades {
                trade.entry_bar += from;
                trade.exit_bar += from;
            }
            t
        });
        out.push(Window { from, to: end - 1, best });
        end += every;
    }
    Ok(out)
}
