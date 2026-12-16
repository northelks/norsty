//! The strategy trait and the driver that feeds it.

use norsty_pnf::construction::BuildError;
use norsty_pnf::facts::{Fact, FactLog, Known, LineKey};
use norsty_pnf::patterns::{Event, Rules};
use norsty_pnf::trendlines::Trend;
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
    /// Every fact of the chart's log known so far (plan C8).
    pub facts: &'a [Known],
    /// The trend of the main 45° line standing at this bar, if one stands.
    pub trend: Option<Trend>,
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

    /// The bars the driver will be fed next, when it knows them (a backtest): a strategy that
    /// keeps charts of its own may find their facts once.
    fn prepare(&mut self, _upcoming: &[Bar]) {}

    /// Every closed bar, before the other callbacks of that bar: for a strategy that keeps
    /// charts of its own (a program's informing charts).
    fn before_bar(&mut self, _bar: usize, _ohlc: Bar) {}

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

    fn prepare(&mut self, upcoming: &[Bar]) {
        (**self).prepare(upcoming);
    }

    fn before_bar(&mut self, bar: usize, ohlc: Bar) {
        (**self).before_bar(bar, ohlc);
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

/// The fact log of bars the driver was told it will be fed (plan C8): read one bar at a
/// time, it says only what each bar made known, so it is as honest as finding the events
/// anew, and costs one pass instead of one a bar.
#[derive(Debug)]
struct Prepared {
    log: FactLog,
    /// The bar number of `upcoming[0]`.
    from: usize,
    upcoming: Vec<Bar>,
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
    /// The bars the chart holds, rebuilt history included.
    bars: Vec<Bar>,
    /// Every chapter-3 event known so far.
    events: Vec<Event>,
    /// Every fact known so far, and the main line standing.
    facts: Vec<Known>,
    standing: Option<LineKey>,
    prepared: Option<Prepared>,
}

impl<S: Strategy> Driver<S> {
    pub fn new(strategy: S) -> Result<Self, BuildError> {
        let spec = strategy.chart();
        let live = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
        Ok(Self {
            strategy,
            live,
            rules: Rules::default(),
            columns: 0,
            position: 0.0,
            trace: None,
            bars: Vec::new(),
            events: Vec::new(),
            facts: Vec::new(),
            standing: None,
            prepared: None,
        })
    }

    /// Tells the driver the bars it will be fed next, in order (a backtest knows them): their
    /// facts are found once. A bar fed that differs from the one told, or a rebuild, drops
    /// the preparation, and the driver finds the facts bar by bar again.
    pub fn prepare(&mut self, upcoming: &[Bar]) -> Result<(), BuildError> {
        let spec = self.strategy.chart();
        let mut whole = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
        for bar in self.bars.iter().chain(upcoming) {
            whole.push(*bar);
        }
        let log = FactLog::of_chart(&whole.chart(), &self.rules);
        self.prepared = Some(Prepared { log, from: self.live.bars(), upcoming: upcoming.to_vec() });
        self.strategy.prepare(upcoming);
        Ok(())
    }

    /// The facts that bar `at` (just pushed, `ohlc`) made known.
    fn facts_at(&mut self, at: usize, ohlc: Bar) -> Vec<Known> {
        if let Some(prepared) = &self.prepared
            && at >= prepared.from
            && prepared.upcoming.get(at - prepared.from) == Some(&ohlc)
        {
            return prepared.log.at(at).to_vec();
        }
        self.prepared = None;
        let chart = self.live.chart_ref();
        // Only a filled box makes anything known; facts are time-honest, so those of this bar
        // are exactly the new ones.
        if !chart.fills.iter().flatten().any(|&b| b == at) {
            return Vec::new();
        }
        FactLog::of_chart(chart, &self.rules).at(at).to_vec()
    }

    /// Takes in facts in the log's order: events kept, the standing main line followed.
    fn take_in(&mut self, fresh: &[Known]) -> Vec<Event> {
        let mut events = Vec::new();
        for known in fresh {
            match known.fact {
                Fact::Event(event) => events.push(event),
                // A new main line is drawn at the bar its predecessor breaks, before the break
                // in the log's order: the standing line is the newest drawn and not broken.
                Fact::LineDrawn(line) => self.standing = Some(line),
                Fact::LineBroken { line, .. } => {
                    if self.standing == Some(line) {
                        self.standing = None;
                    }
                }
                Fact::Box { .. }
                | Fact::CountEstablished(_)
                | Fact::CountActivated(_)
                | Fact::CountAchieved(_)
                | Fact::CountNegated(_) => {}
            }
        }
        self.facts.extend_from_slice(fresh);
        self.events.extend_from_slice(&events);
        events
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
        self.strategy.before_bar(bar, ohlc);
        self.live.push(ohlc);
        self.bars.push(ohlc);
        let known = self.facts_at(bar, ohlc);
        let fresh = self.take_in(&known);
        let chart = self.live.chart_ref();
        let mut ctx = Ctx {
            bar,
            ohlc,
            chart,
            events: &self.events,
            facts: &self.facts,
            trend: self.standing.map(|line| line.trend),
            position: self.position,
            target: None,
            notes: Vec::new(),
        };
        let columns_before = self.columns;
        for column in self.columns..chart.columns.len() {
            self.strategy.on_column(&mut ctx, column);
        }
        self.columns = chart.columns.len();
        for event in &fresh {
            self.strategy.on_signal(&mut ctx, event);
        }
        self.strategy.on_bar(&mut ctx);
        let target = ctx.target.filter(|t| (t - self.position).abs() > f64::EPSILON);
        if let Some(trace) = self.trace.as_mut() {
            let known = fresh;
            let new_column = chart.columns.len() > columns_before;
            if !known.is_empty() || target.is_some() || !ctx.notes.is_empty() || new_column {
                let last_column = chart
                    .columns
                    .last()
                    .map_or_else(String::new, |c| format!("{}{}", c.kind.as_str(), c.size()));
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
        let chart = live.chart();
        self.columns = chart.columns.len();
        // The history reads anew in the adjusted prices: its facts too.
        let log = FactLog::of_chart(&chart, &self.rules);
        (self.facts, self.events, self.standing) = (Vec::new(), Vec::new(), None);
        self.take_in(log.all());
        self.bars = history.to_vec();
        self.live = live;
        self.prepared = None;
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
    driver.prepare(bars)?;
    Ok(bars.iter().filter_map(|b| driver.bar(*b)).collect())
}
