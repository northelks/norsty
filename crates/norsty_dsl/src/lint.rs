//! The checker's lints (plan N5): a program that checks may still say something it cannot
//! mean. Lints name parts that can never fire or never hold, so an agent fixes them before
//! the gates spend a trial on them. A lint is a warning: the program still runs.

use norsty_pnf::patterns::Side;
use serde::Serialize;

use crate::ast::{BoxSize, Boxes, Cond, PatternName, Price, Program, Rule, Trigger};
use crate::syntax::Span;

/// A warning about a part of a checked program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Lint {
    pub span: Span,
    pub message: String,
}

/// Whether `pattern` can be found on a chart of `reversal` (ch. 3: 1-box charts give
/// semi-catapults only, larger reversals everything but them).
const fn possible(pattern: PatternName, reversal: i64) -> bool {
    match pattern {
        PatternName::SemiCatapult => reversal == 1,
        PatternName::Double
        | PatternName::Triple
        | PatternName::Multiple
        | PatternName::Catapult
        | PatternName::Trap
        | PatternName::Broadening
        | PatternName::Reversed
        | PatternName::Pole => reversal >= 2,
    }
}

/// The conditions that must all hold for `cond` to hold.
fn conjuncts(cond: &Cond) -> Vec<&Cond> {
    match cond {
        Cond::And(parts) => parts.iter().flat_map(conjuncts).collect(),
        other @ (Cond::Or(_)
        | Cond::Not(_)
        | Cond::ComparePrices(..)
        | Cond::CompareBoxes(..)
        | Cond::AboveTrendLine
        | Cond::BelowTrendLine
        | Cond::Match(_)
        | Cond::MinRewardRisk(_)
        | Cond::LevelHeld(_)
        | Cond::Major
        | Cond::Fulcrum
        | Cond::LineStrength(_)
        | Cond::CounterHitRate(_)
        | Cond::ParabolicUp
        | Cond::AveragesUp(..)
        | Cond::Squeeze
        | Cond::CountCluster(_)
        | Cond::LowRisk
        | Cond::InformTrend(..)
        | Cond::RelativeSignal(_)
        | Cond::RelativeRising) => vec![other],
    }
}

/// Why `cond` can never hold, if it cannot.
fn never(cond: &Cond) -> Option<String> {
    let all = conjuncts(cond);
    let has = |c: &Cond| all.contains(&c);
    let both_ways = all.iter().any(|c| {
        if let Cond::InformTrend(name, trend) = c {
            all.iter().any(|o| matches!(o, Cond::InformTrend(n, t) if n == name && t != trend))
        } else {
            false
        }
    });
    if both_ways {
        return Some(
            "it asks one informing chart for a bullish and a bearish line at once".to_owned(),
        );
    }
    if has(&Cond::RelativeSignal(Side::Buy)) && has(&Cond::RelativeSignal(Side::Sell)) {
        return Some("it asks the relative-strength chart for a buy and a sell at once".to_owned());
    }
    if has(&Cond::AboveTrendLine) && has(&Cond::BelowTrendLine) {
        return Some("it asks for a bullish and a bearish 45° line at once".to_owned());
    }
    for c in &all {
        if let Cond::Not(inner) = c
            && has(inner)
        {
            return Some("it asks for a condition and its negation at once".to_owned());
        }
        let same_sides = match c {
            Cond::ComparePrices(cmp, a, b) => (a == b).then_some(*cmp),
            Cond::CompareBoxes(cmp, a, b) => (a == b).then_some(*cmp),
            Cond::And(_)
            | Cond::Or(_)
            | Cond::Not(_)
            | Cond::AboveTrendLine
            | Cond::BelowTrendLine
            | Cond::Match(_)
            | Cond::MinRewardRisk(_)
            | Cond::LevelHeld(_)
            | Cond::Major
            | Cond::Fulcrum
            | Cond::LineStrength(_)
            | Cond::CounterHitRate(_)
            | Cond::ParabolicUp
            | Cond::AveragesUp(..)
            | Cond::Squeeze
            | Cond::CountCluster(_)
            | Cond::LowRisk
            | Cond::InformTrend(..)
            | Cond::RelativeSignal(_)
            | Cond::RelativeRising => None,
        };
        if let Some(cmp) = same_sides
            && matches!(cmp, crate::ast::Cmp::Gt | crate::ast::Cmp::Lt)
        {
            return Some("it compares a value with itself strictly".to_owned());
        }
    }
    None
}

/// Whether `price` is above the close whatever the chart: the close moved up by boxes.
fn above_close(price: &Price) -> bool {
    match price {
        Price::Plus(inner, Boxes::Count(n)) => *n > 0 && matches!(**inner, Price::Close),
        Price::Close | Price::High(_) | Price::Low(_) | Price::Plus(..) | Price::Minus(..) => false,
    }
}

fn rule_lints(rule: &Rule, what: &str, reversal: i64, out: &mut Vec<Lint>) {
    if let Trigger::Signal { side: _, patterns } = &rule.trigger {
        for pattern in patterns.iter().filter(|p| !possible(**p, reversal)) {
            let name = PatternName::ALL.iter().find(|(_, p)| p == pattern).map_or("?", |(n, _)| n);
            out.push(Lint {
                span: rule.span,
                message: format!(
                    "{what}: no {name} is ever found on a chart of reversal {reversal}"
                ),
            });
        }
    }
    if let Some(why) = rule.when.as_ref().and_then(never) {
        out.push(Lint { span: rule.span, message: format!("{what} never fires: {why}") });
    }
}

/// The lints of a checked program, in its order.
#[must_use]
pub fn lints(program: &Program) -> Vec<Lint> {
    let mut out = Vec::new();
    let reversal = program.chart.reversal;
    rule_lints(&program.entry, "the entry", reversal, &mut out);
    for (i, exit) in program.exits.iter().enumerate() {
        rule_lints(exit, &format!("exit {}", i + 1), reversal, &mut out);
    }
    if above_close(&program.stop.initial) {
        out.push(Lint {
            span: program.entry.span,
            message: "the initial stop is above the close: no entry is ever taken".to_owned(),
        });
    }
    if let BoxSize::Percent(b) = program.chart.box_size
        && b >= 10.0
    {
        out.push(Lint {
            span: program.entry.span,
            message: format!("a {b}% box draws few columns on daily bars: few signals"),
        });
    }
    out
}
