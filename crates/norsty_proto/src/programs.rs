//! The agents' programs, their gates, the theses and the autonomous mode: `norsty data
//! programs | program | theses | autonomy`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A gate of the line a program walks before it may trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Gate {
    Checker,
    Scenarios,
    Simulation,
    HeldOut,
    Emulator,
    Shadow,
    Paper,
}

impl Gate {
    /// The gates in the order a program walks them.
    pub const ALL: [Self; 7] = [
        Self::Checker,
        Self::Scenarios,
        Self::Simulation,
        Self::HeldOut,
        Self::Emulator,
        Self::Shadow,
        Self::Paper,
    ];

    /// The gate's name on the wire.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Checker => "checker",
            Self::Scenarios => "scenarios",
            Self::Simulation => "simulation",
            Self::HeldOut => "held-out",
            Self::Emulator => "emulator",
            Self::Shadow => "shadow",
            Self::Paper => "paper",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Passed,
    Failed,
    /// Waiting on time (shadow) or on the user (paper).
    Pending,
}

/// `programs.list`: every program's latest version and the last gate it reached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Programs {
    pub programs: Vec<ProgramRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProgramRow {
    pub name: String,
    pub version: u32,
    pub author: String,
    pub thesis: String,
    pub created_ms: i64,
    pub last: Option<LastGate>,
    pub passed: Vec<Gate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LastGate {
    pub gate: Gate,
    pub outcome: Outcome,
}

/// `programs.show`: one program for the reader window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProgramView {
    pub program: StoredProgram,
    /// The text in classed pieces: `[class, text]`.
    pub pieces: Vec<(String, String)>,
    pub check: Check,
    pub gates: Vec<GateRow>,
    pub versions: Vec<VersionRow>,
    /// The line diff from its parent: `[op, line]`, op `=`, `-` or `+`.
    pub diff: Option<Vec<(String, String)>>,
    /// What changed from its parent part by part (the rules, not the text), when both
    /// parse; empty when the versions do the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    /// Where its rules fired on the asked symbol, newest first.
    pub fired: Option<Vec<Fired>>,
}

/// A version against its parent by meaning (`norsty_dsl::identity`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Changes {
    /// Whether the two hash the same: then the change is only in names, order or comments.
    pub same_rules: bool,
    /// 0 the same rules, 1 nothing in common.
    pub distance: f64,
    pub parts: Vec<PartChange>,
}

/// One part that went, came or changed: `entry when`, `exit`, `stop`…
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PartChange {
    pub part: String,
    pub was: Option<String>,
    pub now: Option<String>,
}

/// A program version as stored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StoredProgram {
    pub name: String,
    pub version: u32,
    pub source: String,
    pub author: String,
    pub thesis: String,
    /// The version it was changed from, as `name@version`.
    pub parent: Option<String>,
    pub created_ms: i64,
}

/// The checker's state: the blocks of a program that parses, or its errors.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Check {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub errors: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rendered: Option<String>,
}

/// One gate a version went through.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GateRow {
    pub gate: Gate,
    pub outcome: Outcome,
    pub at_ms: i64,
    pub details: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct VersionRow {
    pub version: u32,
    pub author: String,
    pub created_ms: i64,
}

/// A bar where the program's rules said something.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fired {
    pub date: Option<String>,
    pub notes: Vec<String>,
    pub target: Option<f64>,
}

/// `theses.list`: the theses and their audits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Theses {
    pub theses: Vec<Thesis>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Up,
    Down,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThesisStatus {
    Pending,
    Confirmed,
    Invalidated,
}

impl ThesisStatus {
    /// The status's name on the wire.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Confirmed => "confirmed",
            Self::Invalidated => "invalidated",
        }
    }
}

/// A researcher's claim about a symbol, due after some columns or days.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Thesis {
    pub id: i64,
    pub symbol: String,
    pub direction: Direction,
    pub claim: String,
    pub columns: u32,
    pub days: u32,
    pub author: String,
    pub made_ms: i64,
    pub made_close: f64,
    pub status: ThesisStatus,
    pub audited_ms: Option<i64>,
    /// The move by the audit, in boxes of 1% (positive: up).
    pub moved_boxes: Option<f64>,
    pub lesson: Option<String>,
    /// Made in the held-out period: its lesson stays away from writing agents.
    pub held_out: bool,
    /// The earlier thesis whose lesson this one's repeats in meaning.
    #[serde(default)]
    pub repeats: Option<i64>,
}

/// `autonomy.status`: the switch and the programs in the autonomous paper mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Autonomy {
    /// The switch as stored, absent until the user first set it.
    pub switch: Option<Switch>,
    /// The programs in it, as `name@version`.
    pub programs: Vec<String>,
    /// Which program holds each ticker.
    pub owners: Option<BTreeMap<String, String>>,
}

/// The user's switch of the autonomous paper mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Switch {
    pub on: bool,
    /// The configured account (its venue must be paper).
    pub account: String,
    /// Dollars the mode may use, split between the programs.
    pub capital: f64,
    pub symbols: Vec<String>,
    /// Who set it and when.
    pub by: String,
    pub at_ms: i64,
}

/// `programs.funnel`: how far the programs got through the gates (plan V3), the latest
/// version of each.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct GateFunnel {
    pub programs: u64,
    /// The gates in their order.
    pub stages: Vec<FunnelStage>,
    /// Trials the ledger holds for each family, and how many distinct rule sets they were.
    pub families: Vec<FamilyTries>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FunnelStage {
    pub gate: Gate,
    /// Programs with a result at this gate.
    pub reached: u64,
    pub passed: u64,
    pub failed: u64,
    pub pending: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct FamilyTries {
    pub family: String,
    pub trials: u64,
    /// Trials of one identity count once (plan N0).
    pub distinct: u64,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_the_wire_names() {
        for gate in Gate::ALL {
            assert_eq!(serde_json::to_value(gate).unwrap(), gate.name());
        }
        for status in [ThesisStatus::Pending, ThesisStatus::Confirmed, ThesisStatus::Invalidated] {
            assert_eq!(serde_json::to_value(status).unwrap(), status.name());
        }
    }
}
