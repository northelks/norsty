//! The strategy trait and the driver that feeds it.

use norsty_pnf::construction::BuildError;
use norsty_pnf::patterns::{self, Event, Rules};
use norsty_pnf::{Bar, Chart, Live, Method, ScaleKind};
use serde::{Deserialize, Serialize};

/// The chart a strategy reads.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChartSpec {
    pub box_size: f64,
    pub reversal: i64,
    pub method: Method,
    pub scale: ScaleKind,
}

/// What a strategy sees during a callback.
#[derive(Debug)]
pub struct Ctx<'a> {
    /// The bar just closed (bars are numbered from 0 in the order they arrived).
    pub bar: usize,
    pub ohlc: Bar,
    /// The chart of the bars closed so far.
    pub chart: &'a Chart,
    /// Every chapter-3 event known so far.
    pub events: &'a [Event],
    /// The target position in force before this bar: a fraction of equity, -1 to 1.
    pub position: f64,
    target: Option<f64>,
    /// Why the strategy did what it did at this bar, for the run trace.
    notes: Vec<String>,
}

impl Ctx<'_> {
    /// Asks for a position of `fraction` of equity (negative: short), clamped to -1..1.
    pub fn target(&mut self, fraction: f64) {
        if fraction.is_finite() {
            self.target = Some(fraction.clamp(-1.0, 1.0));
        }
    }

    /// Writes a line of the reason into the run trace (kept only when the run traces).
    pub fn note(&mut self, text: impl Into<String>) {
        self.notes.push(text.into());
    }
}

/// One step of a run's trace (plan P1e): a bar at which something happened, with what was
/// known at it. Claude reads the trace through MCP to explain and debug a run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub bar: usize,
    /// Columns on the chart after this bar, and the last one as `X7` or `O3`.
    pub columns: usize,
    pub last_column: String,
    /// The chapter-3 events that became known at this bar.
    pub events: Vec<Event>,
    /// The position in force before the bar, and the new target if it changed.
    pub position: f64,
    pub target: Option<f64>,
    /// The strategy's own reasons.
    pub notes: Vec<String>,
}

/// Whether a driver keeps the run trace.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Trace {
    #[default]
    Off,
    On,
}

/// A trading strategy on one P&F chart.
pub trait Strategy {
    fn name(&self) -> &str;

    /// The chart the driver keeps.
    fn chart(&self) -> ChartSpec;

    /// After every closed bar, after the column and signal callbacks of that bar.
    fn on_bar(&mut self, _ctx: &mut Ctx<'_>) {}

    /// When a new column starts at this bar.
    fn on_column(&mut self, _ctx: &mut Ctx<'_>, _column: usize) {}

    /// For each chapter-3 event that became known at this bar.
    fn on_signal(&mut self, _ctx: &mut Ctx<'_>, _event: &Event) {}

    /// The protective stop of the position it holds, when it keeps one (a DSL program
    /// does); the broker gets this stop with the entry.
    fn stop(&self) -> Option<f64> {
        None
    }
}

/// A strategy chosen at run time (the registry of `strategies/`) drives like any other.
impl Strategy for Box<dyn Strategy> {
    fn name(&self) -> &str {
        (**self).name()
    }

    fn chart(&self) -> ChartSpec {
        (**self).chart()
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        (**self).on_bar(ctx);
    }

    fn on_column(&mut self, ctx: &mut Ctx<'_>, column: usize) {
        (**self).on_column(ctx, column);
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        (**self).on_signal(ctx, event);
    }

    fn stop(&self) -> Option<f64> {
        (**self).stop()
    }
}

/// A change of the target position.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    pub bar: usize,
    pub target: f64,
}

/// Keeps a strategy's chart and calls it bar by bar.
#[derive(Debug)]
pub struct Driver<S> {
    strategy: S,
    live: Live,
    rules: Rules,
    columns: usize,
    position: f64,
    trace: Option<Vec<Step>>,
}

impl<S: Strategy> Driver<S> {
    pub fn new(strategy: S) -> Result<Self, BuildError> {
        let spec = strategy.chart();
        let live = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
        Ok(Self { strategy, live, rules: Rules::default(), columns: 0, position: 0.0, trace: None })
    }

    /// Keeps the run trace from now on (see [`Step`]).
    #[must_use]
    pub fn traced(mut self, trace: Trace) -> Self {
        self.trace = match trace {
            Trace::On => Some(Vec::new()),
            Trace::Off => None,
        };
        self
    }

    /// The trace kept so far (empty when the driver does not trace).
    pub fn take_trace(&mut self) -> Vec<Step> {
        self.trace.as_mut().map(std::mem::take).unwrap_or_default()
    }

    /// Feeds one closed bar; returns the new target when the strategy changed it.
    pub fn bar(&mut self, ohlc: Bar) -> Option<Decision> {
        let bar = self.live.bars();
        self.live.push(ohlc);
        let chart = self.live.chart();
        // Events are time-honest (each carries the bar that made it known), so the events
        // of this bar are exactly the new ones.
        let events = patterns::find(&chart, &self.rules);
        let mut ctx = Ctx {
            bar,
            ohlc,
            chart: &chart,
            events: &events,
            position: self.position,
            target: None,
            notes: Vec::new(),
        };
        let columns_before = self.columns;
        for column in self.columns..chart.columns.len() {
            self.strategy.on_column(&mut ctx, column);
        }
        self.columns = chart.columns.len();
        for event in events.iter().filter(|e| e.bar == bar) {
            self.strategy.on_signal(&mut ctx, event);
        }
        self.strategy.on_bar(&mut ctx);
        let target = ctx.target.filter(|t| (t - self.position).abs() > f64::EPSILON);
        if let Some(trace) = self.trace.as_mut() {
            let known: Vec<Event> = events.iter().filter(|e| e.bar == bar).copied().collect();
            let new_column = chart.columns.len() > columns_before;
            if !known.is_empty() || target.is_some() || !ctx.notes.is_empty() || new_column {
                let last_column = chart.columns.last().map_or_else(String::new, |c| {
                    let x = matches!(c.kind, norsty_pnf::construction::Kind::X);
                    format!("{}{}", if x { "X" } else { "O" }, c.hi - c.lo + 1)
                });
                trace.push(Step {
                    bar,
                    columns: chart.columns.len(),
                    last_column,
                    events: known,
                    position: self.position,
                    target,
                    notes: std::mem::take(&mut ctx.notes),
                });
            }
        }
        let target = target?;
        self.position = target;
        Some(Decision { bar, target })
    }

    /// Rebuilds the chart from `history` (the bars closed so far, as a reader sees them now,
    /// for instance adjusted for a split that just took effect) without calling the strategy.
    /// The next bar continues from it.
    pub fn rebuild(&mut self, history: &[Bar]) -> Result<(), BuildError> {
        let spec = self.strategy.chart();
        let mut live = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
        for bar in history {
            live.push(*bar);
        }
        self.columns = live.chart().columns.len();
        self.live = live;
        Ok(())
    }

    /// The chart of the bars fed so far.
    #[must_use]
    pub fn chart(&self) -> Chart {
        self.live.chart()
    }

    #[must_use]
    pub const fn strategy(&self) -> &S {
        &self.strategy
    }

    #[must_use]
    pub const fn position(&self) -> f64 {
        self.position
    }
}

/// Runs a strategy over a series of bars and returns its decisions.
pub fn run<S: Strategy>(strategy: S, bars: &[Bar]) -> Result<Vec<Decision>, BuildError> {
    let mut driver = Driver::new(strategy)?;
    Ok(bars.iter().filter_map(|b| driver.bar(*b)).collect())
}
