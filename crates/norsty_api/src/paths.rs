//! Where the store keeps each thing, under its root.

use std::path::{Path, PathBuf};

/// The runtime's journal of runs.
#[must_use]
pub fn journal(data: &Path) -> PathBuf {
    data.join("runtime/journal.db")
}

/// The running host's process table, rewritten every second.
#[must_use]
pub fn process_table(data: &Path) -> PathBuf {
    data.join("runtime/ps.json")
}

/// The agents' programs, their gates and the theses.
#[must_use]
pub fn programs(data: &Path) -> PathBuf {
    data.join("programs.db")
}

/// The trial ledger.
#[must_use]
pub fn trials(data: &Path) -> PathBuf {
    data.join("trials.jsonl")
}

/// The research reports (atlas, evals) and downloaded sets (news, SEC); the folder keeps
/// its old name `lab/` so existing stores need no move.
#[must_use]
pub fn lab(data: &Path) -> PathBuf {
    data.join("lab")
}
