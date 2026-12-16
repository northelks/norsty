//! Optimisation of chart parameters (book ch. 8), as a grid over the backtest (plan C1).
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
//! Each grid point is one run of [`crate::run`] with the chapter's rule as a strategy, so a
//! grid point's trades are the backtest's: one execution model for research and runs. A
//! short's return is the account's (what it gave back over what it took in), as every run
//! of the backtest counts it.

use std::cell::RefCell;
use std::rc::Rc;

use norsty_pnf::Bar;
use norsty_pnf::construction::{BuildError, Method, ScaleKind, Series};
use norsty_pnf::patterns::{Event, Pattern, Side};
use norsty_pnf::stops::{Breach, Trail, trailing};
use norsty_strategy::{ChartSpec, Ctx, Strategy, Trace};
use serde::{Deserialize, Serialize};

use crate::{BacktestError, Config, Fees, FillAt, Input, Shares};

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

/// Which signals open a trade (ch. 8 optimises for the first double top and suggests doing
/// the same for the entries a trader prefers).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Entry {
    /// Any double, triple or multiple top (bottom for a short): the chapter's grid.
    Basic,
    /// Triple and wider tops only.
    Triple,
    /// Catapults only.
    Catapult,
}

impl Entry {
    const fn takes(self, pattern: Pattern) -> bool {
        match self {
            Self::Basic => {
                matches!(pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
            }
            Self::Triple => matches!(pattern, Pattern::Triple | Pattern::Multiple { .. }),
            Self::Catapult => matches!(pattern, Pattern::Catapult),
        }
    }
}

/// Dealing assumptions.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dealing {
    pub direction: Direction,
    /// Commission in percent of the price, charged on entry and on exit.
    pub commission_pct: f64,
    pub fill: Fill,
    pub entry: Entry,
}

impl Dealing {
    /// The chapter's assumptions: long, 1.5% each way, the middle of the bar, any basic signal.
    #[must_use]
    pub const fn book() -> Self {
        Self {
            direction: Direction::Long,
            commission_pct: 1.5,
            fill: Fill::Mid,
            entry: Entry::Basic,
        }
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

/// The chapter's rule on one grid point: the first entry signal the trade's way opens, the
/// first basic signal against it or the trailing stop closes; a new trade waits for a
/// signal after the bar that closed the last.
struct Rule {
    params: Params,
    dealing: Dealing,
    /// The open trade: its side, the column and bar of the signal that opened it.
    open: Option<(Side, usize, usize)>,
    closed_at: Option<usize>,
    /// The bars where a stop closed a trade, read after the run.
    stopped: Rc<RefCell<Vec<usize>>>,
}

const fn opens(side: Side, direction: Direction) -> bool {
    matches!((side, direction), (Side::Buy, Direction::Long) | (Side::Sell, Direction::Short))
}

impl Rule {
    fn close(&mut self, ctx: &mut Ctx<'_>) {
        ctx.target(0.0);
        self.open = None;
        self.closed_at = Some(ctx.bar);
    }
}

impl Strategy for Rule {
    fn name(&self) -> &str {
        "book-optimise"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec {
            box_size: self.params.box_pct,
            reversal: self.params.reversal,
            method: self.params.method,
            scale: ScaleKind::Pct,
        }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        match self.open {
            // Exits are the first basic signal against the trade, whatever the entry was.
            Some((side, _, since))
                if event.side != side && since < ctx.bar && Entry::Basic.takes(event.pattern) =>
            {
                self.close(ctx);
            }
            Some(_) => {}
            None => {
                if self.dealing.entry.takes(event.pattern)
                    && opens(event.side, self.dealing.direction)
                    && self.closed_at.is_none_or(|b| b < ctx.bar)
                {
                    ctx.target(match self.dealing.direction {
                        Direction::Long => 1.0,
                        Direction::Short => -1.0,
                    });
                    self.open = Some((event.side, event.column, ctx.bar));
                }
            }
        }
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        let (Some(pct), Some((side, column, since))) = (self.params.stop_pct, self.open) else {
            return;
        };
        let stop = trailing(ctx.chart, column, side, Trail::Percent(pct), Breach::AnyBox, &|_| 0.0);
        if stop.breached.is_some_and(|(_, bar)| bar == ctx.bar && bar > since) {
            self.stopped.borrow_mut().push(ctx.bar);
            self.close(ctx);
        }
    }
}

/// The price a fill deals at, and where (the book's middle of the bar, its close, the next
/// bar's open).
const fn fill_at(fill: Fill) -> FillAt {
    match fill {
        Fill::Mid => FillAt::SameMid,
        Fill::Close => FillAt::SameClose,
        Fill::NextOpen => FillAt::NextOpen,
    }
}

/// The trades of one grid point on a series, through the backtest; an open position at the
/// end is left out.
pub fn simulate(
    series: Series<'_>,
    params: &Params,
    dealing: &Dealing,
) -> Result<Vec<Trade>, BuildError> {
    let n = series.close.len();
    let at = |v: Option<&[f64]>, i: usize| v.map_or(series.close[i], |v| v[i]);
    let bars: Vec<Bar> = (0..n)
        .map(|i| Bar {
            open: at(series.open, i),
            high: at(series.high, i),
            low: at(series.low, i),
            close: series.close[i],
        })
        .collect();
    let times: Vec<i64> = (0..n as i64).map(|i| i * 86_400).collect();
    let config = Config {
        cash: 100_000.0,
        slippage_bps: 0.0,
        fill_at: fill_at(dealing.fill),
        shares: Shares::Fractional,
        fees: Fees::Percent(dealing.commission_pct),
        bars_per_year: 252.0,
        trace: Trace::Off,
    };
    let stopped = Rc::new(RefCell::new(Vec::new()));
    let rule = Rule {
        params: *params,
        dealing: *dealing,
        open: None,
        closed_at: None,
        stopped: Rc::clone(&stopped),
    };
    let report = match crate::run(rule, Input { bars: &bars, times: &times, splits: &[] }, &config)
    {
        Ok(report) => report,
        Err(BacktestError::Chart(e)) => return Err(e),
        Err(BacktestError::Lengths | BacktestError::Emulator(_)) => return Ok(Vec::new()),
    };
    let stopped = stopped.borrow();
    // Each closed trade's two fills: the one at its entry bar and the one at its exit bar.
    let price_at = |bar: usize, first: bool| {
        let mut at_bar = report.fills.iter().filter(|f| f.bar == bar);
        if first { at_bar.next() } else { at_bar.next_back() }.map_or(0.0, |f| f.price)
    };
    Ok(report
        .trades
        .iter()
        .map(|t| Trade {
            entry_bar: t.entry_bar,
            exit_bar: t.exit_bar,
            entry: price_at(t.entry_bar, false),
            exit: price_at(t.exit_bar, true),
            exit_by: if stopped.contains(&t.exit_bar) { Exit::Stop } else { Exit::Signal },
            net: t.ret,
        })
        .collect())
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
