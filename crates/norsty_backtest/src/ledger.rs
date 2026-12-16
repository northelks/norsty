//! The trial ledger and the deflated Sharpe.
//!
//! Every variant tried is a trial, kept or not. The ledger is an append-only file of JSON
//! lines, so the count of tries behind a result cannot shrink after the fact; the deflated
//! Sharpe of the best variant is judged against all the trials of its family.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Report;

/// One variant tried.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trial {
    /// The strategy and its family of variants, such as "pnf_trend/box".
    pub family: String,
    pub symbol: String,
    /// The variant's settings as text, such as "box=1.5".
    pub params: String,
    /// When it ran (epoch seconds).
    pub at: i64,
    pub bars: usize,
    /// Sharpe per bar (not annualised), what the deflated Sharpe compares.
    pub sharpe: f64,
    pub total_return: f64,
    pub trades: usize,
    /// The world it ran in: `history`, `emulator`, `synthetic:<seed>`, `journal:<run>`.
    #[serde(default = "history")]
    pub world: String,
    /// The strategy version this one came from (`pnf_trend@2` from `pnf_trend@1`), so the
    /// deflated Sharpe counts a strategy's whole line of versions as one family.
    #[serde(default)]
    pub lineage: Option<String>,
    /// What the variant does, apart from how it is written (a program's
    /// `norsty_dsl::identity`): trials of one identity count once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
    /// The nearest earlier program of another family by its rules (plan Q2), when it is
    /// near enough to be the same idea under another name: the ledger sees it, the count of
    /// tries is left as it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
}

/// An earlier program close to a trial's by its rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Near {
    /// `name@version`.
    pub program: String,
    /// `norsty_dsl::identity::distance`: 0 the same rules, 1 nothing in common.
    pub distance: f64,
}

/// One trial per identity, the latest; trials without one all stay. A program resubmitted
/// with its rules reordered or its version raised is not a new try.
#[must_use]
pub fn one_per_identity<'a>(trials: impl IntoIterator<Item = &'a Trial>) -> Vec<&'a Trial> {
    let all: Vec<&Trial> = trials.into_iter().collect();
    all.iter()
        .enumerate()
        .filter(|(i, t)| {
            t.identity.as_ref().is_none_or(|id| {
                !all[i + 1..].iter().any(|later| later.identity.as_ref() == Some(id))
            })
        })
        .map(|(_, t)| *t)
        .collect()
}

fn history() -> String {
    "history".to_owned()
}

/// The trials of `family` and of every family in its line of versions: a family whose
/// trials name, as lineage, a family already counted joins it.
#[must_use]
pub fn family<'a>(trials: &'a [Trial], family: &str) -> Vec<&'a Trial> {
    let mut names = vec![family.to_owned()];
    loop {
        let more: Vec<String> = trials
            .iter()
            .filter(|t| !names.contains(&t.family))
            .filter(|t| {
                t.lineage.as_ref().is_some_and(|l| names.contains(l))
                    || names.iter().any(|n| {
                        trials
                            .iter()
                            .any(|u| u.family == *n && u.lineage.as_ref() == Some(&t.family))
                    })
            })
            .map(|t| t.family.clone())
            .collect();
        if more.is_empty() {
            break;
        }
        for m in more {
            if !names.contains(&m) {
                names.push(m);
            }
        }
    }
    trials.iter().filter(|t| names.contains(&t.family)).collect()
}

/// A trade one run made and the other did not, with what the strategy said at its entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeDiff {
    /// `a` or `b`: the run that made it.
    pub only_in: String,
    pub entry_bar: usize,
    pub exit_bar: usize,
    pub ret: f64,
    /// The events and notes known at the entry bar (from the run's trace, when kept).
    pub reason: Vec<String>,
}

/// The trades that differ between two runs of the same bars.
#[must_use]
pub fn diff(a: &Report, b: &Report) -> Vec<TradeDiff> {
    let side = |name: &str, mine: &Report, other: &Report| -> Vec<TradeDiff> {
        mine.trades
            .iter()
            .filter(|t| {
                !other.trades.iter().any(|u| u.entry_bar == t.entry_bar && u.exit_bar == t.exit_bar)
            })
            .map(|t| TradeDiff {
                only_in: name.to_owned(),
                entry_bar: t.entry_bar,
                exit_bar: t.exit_bar,
                ret: t.ret,
                reason: mine
                    .trace
                    .iter()
                    .filter(|s| s.bar + 1 >= t.entry_bar && s.bar <= t.entry_bar)
                    .flat_map(|s| {
                        s.events
                            .iter()
                            .map(|e| format!("{:?} {:?}", e.pattern, e.side))
                            .chain(s.notes.iter().cloned())
                    })
                    .collect(),
            })
            .collect()
    };
    let mut out = side("a", a, b);
    out.extend(side("b", b, a));
    out.sort_by_key(|d| d.entry_bar);
    out
}

#[derive(Debug, thiserror::Error)]
#[error("the trial ledger: {0}")]
pub struct LedgerError(String);

/// The per-bar returns of a report's equity.
#[must_use]
pub fn returns(report: &Report, cash: f64) -> Vec<f64> {
    equity_returns(&report.equity, cash)
}

/// The per-bar returns of an equity curve that starts from `cash`.
#[must_use]
pub fn equity_returns(equity: &[f64], cash: f64) -> Vec<f64> {
    std::iter::once(&cash)
        .chain(equity)
        .zip(equity)
        .map(|(before, after)| after / before - 1.0)
        .collect()
}

pub use crate::stats::sharpe;

/// Appends trials to the ledger at `path`, in one write: several writers at once (the CLI,
/// the Terminal, agents) each add whole lines, none cut into another's.
pub fn append(path: &Path, trials: &[Trial]) -> Result<(), LedgerError> {
    let mut lines = String::new();
    for trial in trials {
        lines.push_str(&serde_json::to_string(trial).map_err(|e| LedgerError(e.to_string()))?);
        lines.push('\n');
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| LedgerError(e.to_string()))?;
    file.write_all(lines.as_bytes()).map_err(|e| LedgerError(e.to_string()))
}

/// Every trial in the ledger; a missing file is an empty ledger.
pub fn load(path: &Path) -> Result<Vec<Trial>, LedgerError> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(LedgerError(e.to_string())),
    };
    let mut out = Vec::new();
    for line in BufReader::new(file).lines() {
        let line = line.map_err(|e| LedgerError(e.to_string()))?;
        if !line.trim().is_empty() {
            out.push(serde_json::from_str(&line).map_err(|e| LedgerError(e.to_string()))?);
        }
    }
    Ok(out)
}

/// The chance that the best variant's Sharpe beats what the best of all the family's tries
/// would show by luck (Bailey and López de Prado). `best` are the winner's per-bar returns,
/// `sharpes` the per-bar Sharpes of every trial of the family, the winner included.
pub use crate::stats::deflated_sharpe;
