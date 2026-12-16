//! A program's identity (plan N0): what it does, apart from how it is written. The ledger
//! counts a trial per identity, so reordering clauses, a comment or a new version number on
//! the same rules makes no new trial; near variants are found by a distance; versions are
//! compared part by part for the reader window.

use serde::Serialize;

use crate::ast::{Cond, Program, Rule, Trigger};
use crate::syntax::Span;

/// The program with its name, version and places cleared and every part whose order means
/// nothing put in one order: the operands of `and` and `or`, the pattern lists, the exits.
#[must_use]
pub fn normalized(program: &Program) -> Program {
    let mut p = program.clone();
    p.name = String::new();
    p.version = 0;
    // Informing charts by their drawing, named by place: the names are how it is written.
    p.inform.sort_by_key(|i| text(&i.chart));
    let renamed: Vec<(String, String)> = p
        .inform
        .iter_mut()
        .enumerate()
        .map(|(at, i)| {
            let new = format!("inform-{}", at + 1);
            (std::mem::replace(&mut i.name, new.clone()), new)
        })
        .collect();
    for rule in std::iter::once(&mut p.entry).chain(p.exits.iter_mut()) {
        if let Some(when) = &mut rule.when {
            rename(when, &renamed);
        }
        normalize_rule(rule);
    }
    p.exits.sort_by_key(text);
    p
}

/// Points the conditions at the informing charts' new names.
fn rename(cond: &mut Cond, renamed: &[(String, String)]) {
    match cond {
        Cond::And(parts) | Cond::Or(parts) => {
            for part in parts.iter_mut() {
                rename(part, renamed);
            }
        }
        Cond::Not(inner) => rename(inner, renamed),
        Cond::InformTrend(name, _) => {
            if let Some((_, new)) = renamed.iter().find(|(old, _)| old == name) {
                name.clone_from(new);
            }
        }
        Cond::ComparePrices(..)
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
        | Cond::RelativeSignal(_)
        | Cond::RelativeRising => {}
    }
}

fn normalize_rule(rule: &mut Rule) {
    rule.span = Span { line: 0, column: 0, start: 0, end: 0 };
    if let Trigger::Signal { patterns, .. } = &mut rule.trigger {
        patterns.sort_by_key(|p| format!("{p:?}"));
        patterns.dedup();
    }
    if let Some(when) = &mut rule.when {
        normalize_cond(when);
    }
}

fn normalize_cond(cond: &mut Cond) {
    match cond {
        Cond::And(parts) | Cond::Or(parts) => {
            for part in parts.iter_mut() {
                normalize_cond(part);
            }
            parts.sort_by_key(text);
            parts.dedup();
        }
        Cond::Not(inner) => normalize_cond(inner),
        Cond::ComparePrices(..)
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
        | Cond::RelativeRising => {}
    }
}

/// A part as text, for ordering and for the diff.
fn text<T: Serialize>(part: &T) -> String {
    serde_json::to_string(part).unwrap_or_default()
}

/// The identity: the BLAKE3 hash of the normalized program, in hex.
#[must_use]
pub fn identity(program: &Program) -> String {
    blake3::hash(text(&normalized(program)).as_bytes()).to_hex().to_string()
}

/// The parts a program is made of, each as text: what the distance and the diff compare.
fn atoms(program: &Program) -> Vec<(&'static str, String)> {
    let p = normalized(program);
    let mut out = vec![("chart", text(&p.chart)), ("entry", text(&p.entry.trigger))];
    if let Some(benchmark) = &p.relative {
        out.push(("relative", benchmark.clone()));
    }
    if let Some(when) = &p.entry.when {
        let leaves = match when {
            Cond::And(parts) => parts.iter().map(text).collect(),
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
            | Cond::RelativeRising) => vec![text(other)],
        };
        out.extend(leaves.into_iter().map(|leaf| ("entry when", leaf)));
    }
    out.extend(p.exits.iter().map(|exit| ("exit", text(exit))));
    out.push(("stop", text(&p.stop.initial)));
    if let Some(trail) = &p.stop.trail {
        out.push(("trail", text(trail)));
    }
    out.push(("risk", text(&p.risk)));
    out
}

/// How far apart two programs are: 0 the same rules, 1 nothing in common (one minus the
/// share of their parts they have in common).
#[must_use]
pub fn distance(a: &Program, b: &Program) -> f64 {
    let (a, b) = (atoms(a), atoms(b));
    let common = a.iter().filter(|x| b.contains(x)).count();
    let union = a.len() + b.len() - common;
    if union == 0 { 0.0 } else { 1.0 - common as f64 / union as f64 }
}

/// One difference between two versions: a part that went, came or changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Change {
    pub part: &'static str,
    pub was: Option<String>,
    pub now: Option<String>,
}

/// What changed from `old` to `new`, part by part; empty when they do the same.
#[must_use]
pub fn diff(old: &Program, new: &Program) -> Vec<Change> {
    let (a, b) = (atoms(old), atoms(new));
    let mut out = Vec::new();
    for part in ["chart", "entry", "entry when", "exit", "stop", "trail", "risk"] {
        let was: Vec<&String> = a
            .iter()
            .filter(|(p, x)| *p == part && !b.contains(&(*p, (*x).clone())))
            .map(|(_, x)| x)
            .collect();
        let now: Vec<&String> = b
            .iter()
            .filter(|(p, x)| *p == part && !a.contains(&(*p, (*x).clone())))
            .map(|(_, x)| x)
            .collect();
        let pairs = was.len().max(now.len());
        for i in 0..pairs {
            out.push(Change {
                part,
                was: was.get(i).map(|x| (*x).clone()),
                now: now.get(i).map(|x| (*x).clone()),
            });
        }
    }
    out
}
