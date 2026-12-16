//! Agents' DSL programs on their way to paper (plan R4): [`store::Store`] keeps every
//! version with its author, thesis and lineage; [`gates::Gates`] runs a version through the
//! checker, the scenarios, the simulation on the agents' period, the held-out check, the
//! emulator, shadow and paper, each outcome kept and every simulation a trial of the
//! program's family in the ledger.

pub mod autonomy;
pub mod emulator;
pub mod gatekeeper;
pub mod gates;
pub mod relative;
pub mod scenarios;
pub mod store;
pub mod theses;

pub use gates::{Gate, Gates, Market, Outcome, Series};
pub use store::{GateRow, Store, Stored};

/// The facts of a version an agent may read: the held-out check says passed or failed and
/// nothing more, so no agent can fit a program to the held-out period.
#[must_use]
pub fn for_agents(rows: &[GateRow]) -> Vec<serde_json::Value> {
    rows.iter()
        .map(|r| {
            let details = if r.gate == Gate::HeldOut {
                serde_json::json!({ "tries": r.details["tries"] })
            } else {
                r.details.clone()
            };
            serde_json::json!({ "gate": r.gate, "outcome": r.outcome, "at_ms": r.at_ms, "details": details })
        })
        .collect()
}
