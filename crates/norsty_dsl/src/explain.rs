//! A program in English (plan N5), without a model: for the program reader, the theses and
//! MCP. Every part of the language has its sentence; the result reads the program in its
//! order: the chart, the entry, the exits, the stop, the risk.

use norsty_pnf::Kind;
use norsty_pnf::patterns::Side;
use norsty_pnf::trendlines::Trend;

use crate::ast::{
    BoxSize, Boxes, Chart, Cmp, ColumnPattern, ColumnRef, Cond, Method, PatternName, Price,
    Program, Rule, Trigger,
};

fn kind(k: Kind) -> &'static str {
    match k {
        Kind::X => "X",
        Kind::O => "O",
    }
}

fn column(r: ColumnRef) -> String {
    let nth = match r.back {
        1 => "the last".to_owned(),
        2 => "the one before the last".to_owned(),
        n => format!("the {n}th last"),
    };
    format!("{nth} {} column", kind(r.kind))
}

fn boxes(b: &Boxes) -> String {
    match b {
        Boxes::Count(1) => "one box".to_owned(),
        Boxes::Count(n) => format!("{n} boxes"),
        Boxes::Length(r) => format!("the length of {}", column(*r)),
    }
}

fn price(p: &Price) -> String {
    match p {
        Price::Close => "the close".to_owned(),
        Price::High(r) => format!("the top of {}", column(*r)),
        Price::Low(r) => format!("the bottom of {}", column(*r)),
        Price::Plus(p, b) => format!("{} above {}", boxes(b), price(p)),
        Price::Minus(p, b) => format!("{} below {}", boxes(b), price(p)),
    }
}

fn cmp(c: Cmp) -> &'static str {
    match c {
        Cmp::Gt => "is above",
        Cmp::Lt => "is below",
        Cmp::Ge => "is at or above",
        Cmp::Le => "is at or below",
        Cmp::Eq => "equals",
    }
}

fn seq(parts: &[ColumnPattern]) -> String {
    parts
        .iter()
        .map(|p| match p.max {
            Some(max) if max == p.min => format!("{} of {} boxes", kind(p.kind), p.min),
            Some(max) => format!("{} of {} to {} boxes", kind(p.kind), p.min, max),
            None => format!("{} of {} boxes or more", kind(p.kind), p.min),
        })
        .collect::<Vec<_>>()
        .join(", then ")
}

fn cond(c: &Cond) -> String {
    match c {
        Cond::And(parts) => parts.iter().map(cond).collect::<Vec<_>>().join(" and "),
        Cond::Or(parts) => {
            format!("either {}", parts.iter().map(cond).collect::<Vec<_>>().join(" or "))
        }
        Cond::Not(inner) => format!("not ({})", cond(inner)),
        Cond::ComparePrices(c, a, b) => format!("{} {} {}", price(a), cmp(*c), price(b)),
        Cond::CompareBoxes(c, a, b) => format!("{} {} {}", boxes(a), cmp(*c), boxes(b)),
        Cond::AboveTrendLine => "a bullish 45° support line stands".to_owned(),
        Cond::BelowTrendLine => "a bearish 45° resistance line stands".to_owned(),
        Cond::Match(parts) => format!("the last columns are {}", seq(parts)),
        Cond::MinRewardRisk(r) => format!("an upside count pays at least {r} times its risk"),
        Cond::LevelHeld(n) => format!("the signal's level held at least {n} times before"),
        Cond::Major => "nothing to the left still reaches the signal's level".to_owned(),
        Cond::Fulcrum => "the signal completes a fulcrum".to_owned(),
        Cond::LineStrength(n) => format!("the strongest standing 45° line scores at least {n}"),
        Cond::CounterHitRate(r) => {
            format!("the chart's counts were met at least {:.0}% of the time", r * 100.0)
        }
        Cond::ParabolicUp => "the parabolic on the columns points up".to_owned(),
        Cond::AveragesUp(fast, slow) => {
            format!("the {fast}-column average last crossed above the {slow}-column one")
        }
        Cond::Squeeze => "the Bollinger band is the narrowest so far".to_owned(),
        Cond::CountCluster(within) => {
            format!("two open upside counts aim within {within}% of each other")
        }
        Cond::LowRisk => "a low-risk entry off a base that held appears".to_owned(),
        Cond::RelativeSignal(side) => format!(
            "the stock's relative strength last gave a {} signal",
            match side {
                Side::Buy => "buy",
                Side::Sell => "sell",
            }
        ),
        Cond::RelativeRising => "the stock gains on its benchmark in the current column".to_owned(),
        Cond::InformTrend(name, trend) => format!(
            "the informing chart \"{name}\" stands on a {} 45° line",
            match trend {
                Trend::Bull => "bullish",
                Trend::Bear => "bearish",
            }
        ),
    }
}

fn patterns(list: &[PatternName]) -> String {
    let names: Vec<&str> = list
        .iter()
        .filter_map(|p| PatternName::ALL.iter().find(|(_, q)| q == p).map(|(n, _)| *n))
        .collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

fn trigger(t: &Trigger) -> String {
    match t {
        Trigger::Signal { side, patterns: p } => {
            let side = match side {
                Side::Buy => "buy",
                Side::Sell => "sell",
            };
            format!("on a {} {side} signal", patterns(p))
        }
        Trigger::Column(k) => format!("when a new {} column starts", kind(*k)),
        Trigger::Target => {
            "when the close reaches the target of the best count open at entry".to_owned()
        }
        Trigger::AfterColumns(n) => format!("once {n} columns have started since the entry"),
        Trigger::LineBreak => "when the bullish 45° line standing at entry breaks".to_owned(),
    }
}

fn rule(r: &Rule) -> String {
    match &r.when {
        Some(when) => format!("{}, if {}", trigger(&r.trigger), cond(when)),
        None => trigger(&r.trigger),
    }
}

/// A drawing: its box, reversal and method.
fn drawing(chart: &Chart) -> String {
    let boxes = match chart.box_size {
        BoxSize::Percent(b) => format!("{b}% boxes"),
        BoxSize::Points(b) => format!("boxes of {b} points"),
    };
    let method = match chart.method {
        Method::Close => "closes",
        Method::HighLow => "highs and lows",
    };
    format!("{boxes}, a {}-box reversal, drawn from {method}", chart.reversal)
}

/// The program in English, one sentence a part.
#[must_use]
pub fn explain(p: &Program) -> String {
    let mut out = vec![format!(
        "{} (version {}) reads a P&F chart of {}.",
        p.name,
        p.version,
        drawing(&p.chart)
    )];
    out.extend(p.inform.iter().map(|i| {
        format!("It also draws \"{}\", an informing chart of {}.", i.name, drawing(&i.chart))
    }));
    if let Some(benchmark) = &p.relative {
        out.push(format!("It reads its relative strength against {benchmark}."));
    }
    out.push(format!("It buys {}.", rule(&p.entry)));
    out.extend(p.exits.iter().map(|exit| format!("It sells {}.", rule(exit))));
    out.push(format!("Its stop starts at {}.", price(&p.stop.initial)));
    if let Some((k, trail)) = &p.stop.trail {
        out.push(format!(
            "When a new {} column starts the stop rises to {}, never down.",
            kind(*k),
            price(trail)
        ));
    }
    out.push(format!(
        "It risks at most {}% of equity a trade and holds at most {} symbols.",
        p.risk.max_risk_pct, p.risk.max_positions
    ));
    out.join(" ")
}
