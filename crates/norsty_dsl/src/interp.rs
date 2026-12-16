//! The interpreter: a checked [`Program`] runs as a [`Strategy`] on the driver's events,
//! idle → in position → idle, with no model call inside. It reads only the chart and the
//! events the driver hands it at the bar, so it cannot see a later bar.
//!
//! - Within a bar the driver calls new columns first, then the bar's signals, then the bar.
//!   An exit rule fires on its trigger when its condition holds; the entry fires when idle.
//!   A bar that closed a position does not open one again.
//! - At entry the stop is computed; a stop at or above the close (known only at run time)
//!   skips the entry. The size puts `max-risk-pct` of equity at risk down to the stop,
//!   at most the whole equity.
//! - The stop rises on a trailing column; a bar whose low reaches it exits. A position
//!   opened at a bar is first checked against its stop at the next one.
//! - Every decision writes its rule into the driver's notes: the decision journal.

use norsty_pnf::facts::{CountKey, Fact, LiveFacts};
use norsty_pnf::patterns::Rules;
use norsty_pnf::patterns::{Event, Side};
use norsty_pnf::trendlines::Trend;
use norsty_pnf::{Bar, Chart, Column, Method as PnfMethod, ScaleKind};
use norsty_strategy::{ChartSpec, Ctx, Strategy};

use crate::ast::{
    BoxSize, Boxes, Chart as Drawing, ColumnRef, Cond, Method, Price, Program, Rule, Trigger,
};

/// Where a program stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    InPosition { stop: f64, since: usize, at_entry: AtEntry },
}

/// What an exit may compare against, fixed at the entry.
#[derive(Debug, Clone, Copy, PartialEq)]
struct AtEntry {
    /// The target of the best upside count open then, as a price.
    target: Option<f64>,
    /// Columns on the chart then.
    columns: usize,
    /// The main line standing then.
    trend: Option<Trend>,
}

/// An informing chart kept bar by bar, with the main line standing on it.
#[derive(Debug, Clone)]
struct Informing {
    name: String,
    facts: LiveFacts,
    standing: Option<norsty_pnf::facts::LineKey>,
}

impl Informing {
    fn push(&mut self, ohlc: Bar) {
        for known in self.facts.push(ohlc) {
            match known.fact {
                // As in the driver: a new main line is drawn before its predecessor's break.
                Fact::LineDrawn(line) => self.standing = Some(line),
                Fact::LineBroken { line, .. } => {
                    if self.standing == Some(line) {
                        self.standing = None;
                    }
                }
                Fact::Box { .. }
                | Fact::Event(_)
                | Fact::CountEstablished(_)
                | Fact::CountActivated(_)
                | Fact::CountAchieved(_)
                | Fact::CountNegated(_) => {}
            }
        }
    }

    fn trend(&self) -> Option<Trend> {
        self.standing.map(|line| line.trend)
    }
}

/// The relative-strength chart (ch. 7): the close over the benchmark's, a 2% box, 3-box,
/// close only, kept bar by bar from the benchmark's closes aligned to the program's bars.
#[derive(Debug, Clone)]
struct Relative {
    /// The benchmark's close at each of the program's bars (NaN where it has none).
    benchmark: Vec<f64>,
    facts: LiveFacts,
    /// The side of the last basic signal and the kind of the current column, so far.
    last_signal: Option<Side>,
    column: Option<norsty_pnf::Kind>,
}

impl Relative {
    /// The RS chart's box in percent and reversal.
    const BOX_PCT: f64 = 2.0;
    const REVERSAL: i64 = 3;

    fn new(benchmark: Vec<f64>) -> Option<Self> {
        let facts = LiveFacts::new(
            Self::BOX_PCT,
            Self::REVERSAL,
            PnfMethod::Close,
            ScaleKind::Pct,
            Rules::default(),
        )
        .ok()?;
        Some(Self { benchmark, facts, last_signal: None, column: None })
    }

    /// Feeds bar `bar`'s close over the benchmark's; a bar the benchmark lacks adds nothing.
    fn push(&mut self, bar: usize, close: f64) {
        let Some(b) = self.benchmark.get(bar).copied().filter(|b| b.is_finite() && *b > 0.0) else {
            return;
        };
        let value = close / b * 100.0;
        if !value.is_finite() || value <= 0.0 {
            return;
        }
        let point = Bar { open: value, high: value, low: value, close: value };
        for known in self.facts.push(point) {
            match known.fact {
                Fact::Box { kind, .. } => self.column = Some(kind),
                Fact::Event(e) if basic(e.pattern) => self.last_signal = Some(e.side),
                Fact::Event(_)
                | Fact::LineDrawn(_)
                | Fact::LineBroken { .. }
                | Fact::CountEstablished(_)
                | Fact::CountActivated(_)
                | Fact::CountAchieved(_)
                | Fact::CountNegated(_) => {}
            }
        }
    }
}

/// The chapter's basic signals: double, triple and multiple tops and bottoms.
const fn basic(p: norsty_pnf::patterns::Pattern) -> bool {
    use norsty_pnf::patterns::Pattern;
    matches!(p, Pattern::Double | Pattern::Triple | Pattern::Multiple { tops: _ })
}

/// The charts a condition reads besides the program's own.
#[derive(Clone, Copy)]
struct Others<'a> {
    informing: &'a [Informing],
    relative: Option<&'a Relative>,
}

/// How a drawing of the language is drawn on the chart.
fn spec(drawing: &Drawing) -> ChartSpec {
    let (box_size, scale) = match drawing.box_size {
        BoxSize::Percent(b) => (b, ScaleKind::Pct),
        BoxSize::Points(b) => (b, ScaleKind::Fixed),
    };
    let method = match drawing.method {
        Method::Close => PnfMethod::Close,
        Method::HighLow => PnfMethod::HighLow,
    };
    ChartSpec { box_size, reversal: drawing.reversal, method, scale }
}

/// A program running on one chart.
#[derive(Debug, Clone)]
pub struct Running {
    program: Program,
    state: State,
    /// The bar that last closed a position (no new entry at it).
    closed_at: Option<usize>,
    informing: Vec<Informing>,
    relative: Option<Relative>,
}

impl Running {
    /// The program, ready to run; its informing charts are drawn as bars come. A drawing
    /// that checked always builds; one that did not would read no trend.
    #[must_use]
    pub fn new(program: Program) -> Self {
        let informing = program
            .inform
            .iter()
            .filter_map(|inform| {
                let s = spec(&inform.chart);
                let facts =
                    LiveFacts::new(s.box_size, s.reversal, s.method, s.scale, Rules::default())
                        .ok()?;
                Some(Informing { name: inform.name.clone(), facts, standing: None })
            })
            .collect();
        Self { program, state: State::Idle, closed_at: None, informing, relative: None }
    }

    /// The benchmark's closes at each of the program's bars, for a program that declares
    /// `(relative ...)`; NaN where the benchmark has no bar. Without them the RS conditions
    /// never hold.
    #[must_use]
    pub fn with_benchmark(mut self, closes: Vec<f64>) -> Self {
        if self.program.relative.is_some() {
            self.relative = Relative::new(closes);
        }
        self
    }

    #[must_use]
    pub const fn program(&self) -> &Program {
        &self.program
    }

    /// The stop in force, when in a position.
    #[must_use]
    pub const fn stop(&self) -> Option<f64> {
        match self.state {
            State::Idle => None,
            State::InPosition { stop, since: _, at_entry: _ } => Some(stop),
        }
    }

    fn exit(&mut self, ctx: &mut Ctx<'_>, why: String) {
        ctx.note(why);
        ctx.target(0.0);
        self.state = State::Idle;
        self.closed_at = Some(ctx.bar);
    }

    fn try_enter(&mut self, ctx: &mut Ctx<'_>, what: &str) {
        if self.closed_at == Some(ctx.bar) {
            ctx.note(format!("entry: {what}, but a position closed at this bar"));
            return;
        }
        let close = ctx.ohlc.close;
        let Some(stop) = price(&self.program, ctx.chart, close, &self.program.stop.initial) else {
            ctx.note(format!("entry: {what}, but the stop's column is not on the chart yet"));
            return;
        };
        if !(stop < close) || stop <= 0.0 {
            ctx.note(format!(
                "entry: {what}, but the stop {stop:.4} is not below the close {close:.4}"
            ));
            return;
        }
        let at_risk = (close - stop) / close;
        let size = (self.program.risk.max_risk_pct / 100.0 / at_risk).min(1.0);
        ctx.note(format!(
            "entry: {what}; stop {stop:.4} ({:.2}% below), size {size:.4}",
            at_risk * 100.0
        ));
        ctx.target(size);
        let at_entry = AtEntry {
            target: best_count(ctx).map(|(target, _)| target),
            columns: ctx.chart.columns.len(),
            trend: ctx.trend,
        };
        self.state = State::InPosition { stop, since: ctx.bar, at_entry };
    }

    /// Whether `rule`'s condition holds, `signal` the event that triggered it, if one did.
    fn holds(&self, rule: &Rule, ctx: &Ctx<'_>, signal: Option<&Event>) -> bool {
        let others = Others { informing: &self.informing, relative: self.relative.as_ref() };
        rule.when.as_ref().is_none_or(|c| cond(&self.program, others, ctx, c, signal))
    }
}

/// The upside counts open at this bar, from the driver's fact log: established, not yet
/// achieved or negated.
fn open_counts(ctx: &Ctx<'_>) -> Vec<CountKey> {
    let mut open: Vec<CountKey> = Vec::new();
    for known in ctx.facts {
        match known.fact {
            Fact::CountEstablished(count) if count.side == Side::Buy => open.push(count),
            Fact::CountAchieved(count) | Fact::CountNegated(count) => open.retain(|c| *c != count),
            Fact::CountEstablished(_)
            | Fact::Box { .. }
            | Fact::Event(_)
            | Fact::LineDrawn(_)
            | Fact::LineBroken { .. }
            | Fact::CountActivated(_) => {}
        }
    }
    open
}

/// The best of the open upside counts by reward over risk (to its first stop): its target
/// and that ratio, in prices.
fn best_count(ctx: &Ctx<'_>) -> Option<(f64, f64)> {
    let price = |level: i64| ctx.chart.scale.price(level);
    open_counts(ctx)
        .into_iter()
        .filter_map(|c| {
            let risk = (price(c.entry) - price(c.stops[0])).abs();
            (risk > 0.0).then(|| (price(c.target), (price(c.target) - price(c.entry)).abs() / risk))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
}

/// A price moved by `n` boxes of the program's chart.
fn moved(program: &Program, p: f64, n: i64) -> f64 {
    match program.chart.box_size {
        BoxSize::Percent(b) => p * (1.0 + b / 100.0).powi(i32::try_from(n).unwrap_or(0)),
        BoxSize::Points(b) => p + n as f64 * b,
    }
}

fn column(chart: &Chart, r: ColumnRef) -> Option<&Column> {
    chart.columns.iter().rev().filter(|c| c.kind == r.kind).nth(r.back - 1)
}

fn price(program: &Program, chart: &Chart, close: f64, p: &Price) -> Option<f64> {
    Some(match p {
        Price::Close => close,
        Price::High(r) => chart.scale.price(column(chart, *r)?.hi),
        Price::Low(r) => chart.scale.price(column(chart, *r)?.lo),
        Price::Plus(p, b) => moved(program, price(program, chart, close, p)?, boxes(chart, b)?),
        Price::Minus(p, b) => moved(program, price(program, chart, close, p)?, -boxes(chart, b)?),
    })
}

fn boxes(chart: &Chart, b: &Boxes) -> Option<i64> {
    match b {
        Boxes::Count(n) => Some(*n),
        Boxes::Length(r) => column(chart, *r).map(Column::size),
    }
}

/// The main line standing at the bar, from the driver's fact log (plan C8).
const fn main_trend(ctx: &Ctx<'_>) -> Option<Trend> {
    ctx.trend
}

fn cond(
    program: &Program,
    others: Others<'_>,
    ctx: &Ctx<'_>,
    c: &Cond,
    signal: Option<&Event>,
) -> bool {
    let close = ctx.ohlc.close;
    match c {
        Cond::And(parts) => parts.iter().all(|p| cond(program, others, ctx, p, signal)),
        Cond::Or(parts) => parts.iter().any(|p| cond(program, others, ctx, p, signal)),
        Cond::Not(inner) => !cond(program, others, ctx, inner, signal),
        Cond::ComparePrices(cmp, a, b) => {
            match (price(program, ctx.chart, close, a), price(program, ctx.chart, close, b)) {
                (Some(a), Some(b)) => cmp.holds(a, b),
                (None, _) | (_, None) => false,
            }
        }
        Cond::CompareBoxes(cmp, a, b) => match (boxes(ctx.chart, a), boxes(ctx.chart, b)) {
            (Some(a), Some(b)) => cmp.holds(a, b),
            (None, _) | (_, None) => false,
        },
        Cond::AboveTrendLine => main_trend(ctx) == Some(Trend::Bull),
        Cond::BelowTrendLine => main_trend(ctx) == Some(Trend::Bear),
        Cond::Match(seq) => {
            let columns = &ctx.chart.columns;
            columns.len() >= seq.len()
                && columns[columns.len() - seq.len()..].iter().zip(seq).all(|(c, p)| {
                    c.kind == p.kind && c.size() >= p.min && p.max.is_none_or(|m| c.size() <= m)
                })
        }
        Cond::MinRewardRisk(least) => best_count(ctx).is_some_and(|(_, ratio)| ratio >= *least),
        Cond::LevelHeld(n) => signal.is_some_and(|e| {
            norsty_pnf::patterns::control(ctx.chart, ctx.events, e).held >= *n as usize
        }),
        Cond::Major => signal.is_some_and(|e| !e.is_minor()),
        Cond::Fulcrum => signal.is_some_and(|e| {
            norsty_pnf::patterns::fulcrums(ctx.chart, ctx.events).iter().any(|f| f.catapult == *e)
        }),
        Cond::LineStrength(n) => {
            let mains = norsty_pnf::trendlines::main_lines(ctx.chart, ctx.events);
            let internals = norsty_pnf::trendlines::internal_lines(ctx.chart, &mains);
            norsty_pnf::trendlines::strongest_at(ctx.chart, &mains, &internals, ctx.bar)
                .is_some_and(|(_, s)| s.score() >= *n as usize)
        }
        Cond::CounterHitRate(least) => {
            let counts = norsty_pnf::counts::find(ctx.chart, ctx.events);
            norsty_pnf::counts::record_at(&counts, ctx.bar).hit_rate().is_some_and(|r| r >= *least)
        }
        Cond::ParabolicUp => norsty_pnf::overlays::parabolic(ctx.chart, 0.02, 0.2)
            .iter()
            .rev()
            .find(|switch| switch.bar <= ctx.bar)
            .is_some_and(|switch| switch.side == Side::Buy),
        Cond::AveragesUp(fast, slow) => norsty_pnf::overlays::crossovers(
            ctx.chart,
            *fast as usize,
            *slow as usize,
            norsty_pnf::overlays::Average::Simple,
        )
        .iter()
        .rev()
        .find(|switch| switch.bar <= ctx.bar)
        .is_some_and(|switch| switch.side == Side::Buy),
        Cond::Squeeze => {
            let bands = norsty_pnf::overlays::bollinger(ctx.chart, 13, 2.0);
            let last = ctx.chart.columns.len().checked_sub(1);
            last.is_some_and(|k| norsty_pnf::overlays::squeezes(&bands).contains(&k))
        }
        Cond::CountCluster(within) => {
            let upside: Vec<_> = norsty_pnf::counts::find(ctx.chart, ctx.events)
                .into_iter()
                .filter(|c| c.side == Side::Buy)
                .collect();
            !norsty_pnf::counts::clusters(ctx.chart, &upside, ctx.bar, *within).is_empty()
        }
        Cond::LowRisk => {
            let mains = norsty_pnf::trendlines::main_lines(ctx.chart, ctx.events);
            norsty_pnf::stops::low_risk_entries(ctx.chart, &mains)
                .iter()
                .any(|entry| entry.side == Side::Buy && entry.bar == ctx.bar)
        }
        Cond::InformTrend(name, trend) => others
            .informing
            .iter()
            .find(|i| i.name == *name)
            .is_some_and(|i| i.trend() == Some(*trend)),
        Cond::RelativeSignal(side) => others.relative.is_some_and(|r| r.last_signal == Some(*side)),
        Cond::RelativeRising => {
            others.relative.is_some_and(|r| r.column == Some(norsty_pnf::Kind::X))
        }
    }
}

fn signal_fires(rule: &Rule, event: &Event) -> bool {
    match &rule.trigger {
        Trigger::Signal { side, patterns } => {
            *side == event.side && patterns.iter().any(|p| p.names(event.pattern))
        }
        Trigger::Column(_) | Trigger::Target | Trigger::AfterColumns(_) | Trigger::LineBreak => {
            false
        }
    }
}

impl Strategy for Running {
    fn name(&self) -> &str {
        &self.program.name
    }

    fn chart(&self) -> ChartSpec {
        spec(&self.program.chart)
    }

    fn prepare(&mut self, upcoming: &[Bar]) {
        for informing in &mut self.informing {
            informing.facts.prepare(upcoming);
        }
    }

    fn before_bar(&mut self, bar: usize, ohlc: Bar) {
        for informing in &mut self.informing {
            informing.push(ohlc);
        }
        if let Some(relative) = &mut self.relative {
            relative.push(bar, ohlc.close);
        }
    }

    fn on_column(&mut self, ctx: &mut Ctx<'_>, column: usize) {
        let Some(kind) = ctx.chart.columns.get(column).map(|c| c.kind) else { return };
        if let State::InPosition { stop, since, at_entry } = self.state {
            if let Some((on, trail)) = &self.program.stop.trail
                && *on == kind
                && let Some(next) = price(&self.program, ctx.chart, ctx.ohlc.close, trail)
                && next > stop
            {
                ctx.note(format!(
                    "trail: stop {stop:.4} → {next:.4} on a new {} column",
                    kind.as_str()
                ));
                self.state = State::InPosition { stop: next, since, at_entry };
            }
            let fired = self.program.exits.iter().enumerate().find(|(_, r)| {
                matches!(r.trigger, Trigger::Column(k) if k == kind) && self.holds(r, ctx, None)
            });
            if let Some((i, _)) = fired {
                self.exit(ctx, format!("exit {}: on a new {} column", i + 1, kind.as_str()));
            }
            return;
        }
        let entry = &self.program.entry;
        if matches!(entry.trigger, Trigger::Column(k) if k == kind) && self.holds(entry, ctx, None)
        {
            self.try_enter(ctx, &format!("on a new {} column", kind.as_str()));
        }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        let what = format!("{:?} {:?} at level {}", event.side, event.pattern, event.level);
        if matches!(self.state, State::InPosition { stop: _, since: _, at_entry: _ }) {
            let fired = self
                .program
                .exits
                .iter()
                .enumerate()
                .find(|(_, r)| signal_fires(r, event) && self.holds(r, ctx, Some(event)));
            if let Some((i, _)) = fired {
                self.exit(ctx, format!("exit {}: on {what}", i + 1));
            }
            return;
        }
        if signal_fires(&self.program.entry, event)
            && self.holds(&self.program.entry, ctx, Some(event))
        {
            self.try_enter(ctx, &format!("on {what}"));
        }
    }

    fn stop(&self) -> Option<f64> {
        Self::stop(self)
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        let State::InPosition { stop, since, at_entry } = self.state else { return };
        if since < ctx.bar && ctx.ohlc.low <= stop {
            self.exit(ctx, format!("stop: the low {:.4} reached the stop {stop:.4}", ctx.ohlc.low));
            return;
        }
        // The exits that watch the position rather than a signal or a column.
        let reason = |trigger: &Trigger| -> Option<String> {
            match *trigger {
                Trigger::Target => at_entry
                    .target
                    .filter(|target| ctx.ohlc.close >= *target)
                    .map(|target| format!("the close reached the count's target {target:.4}")),
                Trigger::AfterColumns(n) => {
                    let since_entry = ctx.chart.columns.len().saturating_sub(at_entry.columns);
                    (since_entry >= n as usize)
                        .then(|| format!("{since_entry} columns since the entry"))
                }
                Trigger::LineBreak => (at_entry.trend == Some(Trend::Bull)
                    && ctx.trend != Some(Trend::Bull))
                .then(|| "the bullish 45° line standing at entry broke".to_owned()),
                Trigger::Signal { side: _, patterns: _ } | Trigger::Column(_) => None,
            }
        };
        let fired = self.program.exits.iter().enumerate().find_map(|(i, rule)| {
            let why = reason(&rule.trigger)?;
            self.holds(rule, ctx, None).then(|| (i, why))
        });
        if let Some((i, why)) = fired {
            self.exit(ctx, format!("exit {}: {why}", i + 1));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(box_size: &str) -> Program {
        crate::parse(&format!(
            r#"(strategy "t" (version 1) (chart {box_size} (reversal 3) (method close))
  (entry long (on-signal buy (pattern double)))
  (stop (initial (- (low (col O -1)) (boxes 1))))
  (risk (max-risk-pct 1.0) (max-positions 1)))"#
        ))
        .unwrap()
    }

    /// A box up and down on a percent chart multiplies and divides by one box; on a points
    /// chart it adds and takes away one box.
    #[test]
    fn a_box_on_each_scale() {
        let pct = program("(box-pct 2.0)");
        assert!((moved(&pct, 100.0, 1) - 102.0).abs() < 1e-9);
        assert!((moved(&pct, 100.0, -2) - 100.0 / 1.02 / 1.02).abs() < 1e-9);
        let points = program("(box-points 0.5)");
        assert!((moved(&points, 100.0, 3) - 101.5).abs() < 1e-9);
        assert!((moved(&points, 100.0, -1) - 99.5).abs() < 1e-9);
    }
}
