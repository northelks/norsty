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
    std::iter::once(cash)
        .chain(report.equity.iter().copied())
        .collect::<Vec<_>>()
        .windows(2)
        .map(|w| w[1] / w[0] - 1.0)
        .collect()
}

/// The Sharpe per bar of a series of returns.
#[must_use]
pub fn sharpe(returns: &[f64]) -> f64 {
    let n = returns.len();
    if n < 2 {
        return 0.0;
    }
    let mean = returns.iter().sum::<f64>() / n as f64;
    let var = returns.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1) as f64;
    if var > 0.0 { mean / var.sqrt() } else { 0.0 }
}

/// Appends trials to the ledger at `path`.
pub fn append(path: &Path, trials: &[Trial]) -> Result<(), LedgerError> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| LedgerError(e.to_string()))?;
    for trial in trials {
        let line = serde_json::to_string(trial).map_err(|e| LedgerError(e.to_string()))?;
        writeln!(file, "{line}").map_err(|e| LedgerError(e.to_string()))?;
    }
    Ok(())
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
#[must_use]
pub fn deflated_sharpe(best: &[f64], sharpes: &[f64]) -> Option<f64> {
    crate::stats::deflated_sharpe(best, sharpes)
}
