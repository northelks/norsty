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

use norsty_pnf::patterns::Event;
use norsty_pnf::trendlines::{Trend, main_at, main_lines};
use norsty_pnf::{Chart, Column, Kind, Method as PnfMethod, ScaleKind};
use norsty_strategy::{ChartSpec, Ctx, Strategy};

use crate::ast::{BoxSize, Boxes, ColumnRef, Cond, Method, Price, Program, Rule, Trigger};

/// Where a program stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum State {
    Idle,
    InPosition { stop: f64, since: usize },
}

/// A program running on one chart.
#[derive(Debug, Clone)]
pub struct Running {
    program: Program,
    state: State,
    /// The bar that last closed a position (no new entry at it).
    closed_at: Option<usize>,
}

impl Running {
    #[must_use]
    pub const fn new(program: Program) -> Self {
        Self { program, state: State::Idle, closed_at: None }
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
            State::InPosition { stop, since: _ } => Some(stop),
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
        self.state = State::InPosition { stop, since: ctx.bar };
    }

    fn holds(&self, rule: &Rule, ctx: &Ctx<'_>) -> bool {
        rule.when.as_ref().is_none_or(|c| cond(&self.program, ctx, c))
    }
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

fn main_trend(ctx: &Ctx<'_>) -> Option<Trend> {
    let mains = main_lines(ctx.chart, ctx.events);
    main_at(&mains, ctx.bar).map(|l| l.trend)
}

fn cond(program: &Program, ctx: &Ctx<'_>, c: &Cond) -> bool {
    let close = ctx.ohlc.close;
    match c {
        Cond::And(parts) => parts.iter().all(|p| cond(program, ctx, p)),
        Cond::Or(parts) => parts.iter().any(|p| cond(program, ctx, p)),
        Cond::Not(inner) => !cond(program, ctx, inner),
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
    }
}

fn kind_name(kind: Kind) -> &'static str {
    kind.as_str()
}

fn signal_fires(rule: &Rule, event: &Event) -> bool {
    match &rule.trigger {
        Trigger::Signal { side, patterns } => {
            *side == event.side && patterns.iter().any(|p| p.names(event.pattern))
        }
        Trigger::Column(_) => false,
    }
}

impl Strategy for Running {
    fn name(&self) -> &str {
        &self.program.name
    }

    fn chart(&self) -> ChartSpec {
        let (box_size, scale) = match self.program.chart.box_size {
            BoxSize::Percent(b) => (b, ScaleKind::Pct),
            BoxSize::Points(b) => (b, ScaleKind::Fixed),
        };
        let method = match self.program.chart.method {
            Method::Close => PnfMethod::Close,
            Method::HighLow => PnfMethod::HighLow,
        };
        ChartSpec { box_size, reversal: self.program.chart.reversal, method, scale }
    }

    fn on_column(&mut self, ctx: &mut Ctx<'_>, column: usize) {
        let Some(kind) = ctx.chart.columns.get(column).map(|c| c.kind) else { return };
        if let State::InPosition { stop, since } = self.state {
            if let Some((on, trail)) = &self.program.stop.trail
                && *on == kind
                && let Some(next) = price(&self.program, ctx.chart, ctx.ohlc.close, trail)
                && next > stop
            {
                ctx.note(format!(
                    "trail: stop {stop:.4} → {next:.4} on a new {} column",
                    kind_name(kind)
                ));
                self.state = State::InPosition { stop: next, since };
            }
            let fired = self.program.exits.iter().enumerate().find(|(_, r)| {
                matches!(r.trigger, Trigger::Column(k) if k == kind) && self.holds(r, ctx)
            });
            if let Some((i, _)) = fired {
                self.exit(ctx, format!("exit {}: on a new {} column", i + 1, kind_name(kind)));
            }
            return;
        }
        let entry = &self.program.entry;
        if matches!(entry.trigger, Trigger::Column(k) if k == kind) && self.holds(entry, ctx) {
            self.try_enter(ctx, &format!("on a new {} column", kind_name(kind)));
        }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        let what = format!("{:?} {:?} at level {}", event.side, event.pattern, event.level);
        if matches!(self.state, State::InPosition { stop: _, since: _ }) {
            let fired = self
                .program
                .exits
                .iter()
                .enumerate()
                .find(|(_, r)| signal_fires(r, event) && self.holds(r, ctx));
            if let Some((i, _)) = fired {
                self.exit(ctx, format!("exit {}: on {what}", i + 1));
            }
            return;
        }
        if signal_fires(&self.program.entry, event) && self.holds(&self.program.entry, ctx) {
            self.try_enter(ctx, &format!("on {what}"));
        }
    }

    fn stop(&self) -> Option<f64> {
        Self::stop(self)
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        if let State::InPosition { stop, since } = self.state
            && since < ctx.bar
            && ctx.ohlc.low <= stop
        {
            self.exit(ctx, format!("stop: the low {:.4} reached the stop {stop:.4}", ctx.ohlc.low));
        }
    }
}
