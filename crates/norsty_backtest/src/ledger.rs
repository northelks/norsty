//! The trial ledger and the deflated Sharpe.
//!
//! Every variant tried is a trial, kept or not. The ledger is an append-only file of JSON
//! lines, so the count of tries behind a result cannot shrink after the fact; the deflated
//! Sharpe of the best variant is judged against all the trials of its family.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;

use norsty_proto::strategies::Run;
use serde::{Deserialize, Serialize};

/// One variant tried.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trial {
    /// The strategy and its family of variants, such as "daily/momentum".
    pub family: String,
    pub symbol: String,
    /// The variant's settings as text, such as "top=10".
    pub params: String,
    /// When it ran (epoch seconds).
    pub at: i64,
    pub bars: usize,
    /// Sharpe per bar (not annualised), what the deflated Sharpe compares.
    pub sharpe: f64,
    pub total_return: f64,
    pub trades: usize,
    /// What it ran on: `history` or `held-out`; older lines name other worlds.
    #[serde(default = "history")]
    pub world: String,
    /// What the variant does, apart from when it ran: trials of one identity count once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<String>,
}

/// One trial per identity, the latest; trials without one all stay. The same
/// strategy run again on the same question is not a new try.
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

/// What a run decided, in a few letters: the times, the stocks and their weights. It tells
/// a changed strategy from the one before when both describe their settings alike.
#[must_use]
pub fn fingerprint(run: &Run) -> String {
    let mut hash = blake3::Hasher::new();
    for decided in &run.decisions {
        let time = decided.bar.checked_sub(run.start).and_then(|i| run.times.get(i));
        hash.update(&time.copied().unwrap_or_default().to_le_bytes());
        for choice in decided.choices.iter().filter(|c| c.weight > 0.0) {
            hash.update(choice.symbol.as_bytes());
            hash.update(b"\0");
            hash.update(&choice.weight.to_le_bytes());
        }
    }
    hash.finalize().to_hex()[..12].to_owned()
}

#[derive(Debug, thiserror::Error)]
#[error("the trial ledger: {0}")]
pub struct LedgerError(String);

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
