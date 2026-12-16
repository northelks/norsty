//! The agents' side the hub reads every quarter minute, typed as `norsty serve` answers it.

use nt_data::proto::programs::{Autonomy, GateFunnel, ProgramRow, Programs, Theses, Thesis};
use serde_json::Value;

/// A view of the agents' side and the `norsty data` line that asks for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Programs,
    Funnel,
    Autonomy,
    Theses,
}

impl ViewKind {
    pub const ALL: [Self; 4] = [Self::Programs, Self::Funnel, Self::Autonomy, Self::Theses];

    pub const fn command(self) -> &'static str {
        match self {
            Self::Programs => "programs",
            Self::Funnel => "funnel",
            Self::Autonomy => "autonomy",
            Self::Theses => "theses",
        }
    }
}

/// The last answer of each view; empty until the first comes.
#[derive(Debug, Clone, Default)]
pub struct Views {
    pub programs: Vec<ProgramRow>,
    pub funnel: Option<GateFunnel>,
    pub autonomy: Option<Autonomy>,
    pub theses: Vec<Thesis>,
}

impl Views {
    /// Whether the user's switch of the autonomous paper mode is on.
    pub fn autonomous(&self) -> bool {
        self.autonomy.as_ref().and_then(|a| a.switch.as_ref()).is_some_and(|s| s.on)
    }

    /// The programs in the autonomous paper mode, as `name@version`.
    pub fn in_mode(&self) -> &[String] {
        self.autonomy.as_ref().map_or(&[], |a| a.programs.as_slice())
    }

    /// The program that holds `symbol` in the autonomous mode.
    pub fn owner(&self, symbol: &str) -> Option<&str> {
        self.autonomy.as_ref()?.owners.as_ref()?.get(symbol).map(String::as_str)
    }

    /// Takes the answer of `kind`; one that does not read keeps the last and says why.
    pub fn take(&mut self, kind: ViewKind, answer: Value) -> Result<(), String> {
        let read = |error: serde_json::Error| format!("{}: {error}", kind.command());
        match kind {
            ViewKind::Programs => {
                self.programs = serde_json::from_value::<Programs>(answer).map_err(read)?.programs;
            }
            ViewKind::Funnel => self.funnel = Some(serde_json::from_value(answer).map_err(read)?),
            ViewKind::Autonomy => {
                self.autonomy = Some(serde_json::from_value(answer).map_err(read)?);
            }
            ViewKind::Theses => {
                self.theses = serde_json::from_value::<Theses>(answer).map_err(read)?.theses;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_answer_that_does_not_read_keeps_the_last() {
        let mut views = Views::default();
        let autonomy = json!({"switch": {"on": true, "account": "paper", "capital": 1000.0,
            "symbols": ["AAPL"], "by": "user", "at_ms": 1}, "programs": ["p@1"],
            "owners": {"AAPL": "p@1"}});
        views.take(ViewKind::Autonomy, autonomy).unwrap();
        assert!(views.autonomous());
        assert_eq!(views.in_mode(), ["p@1".to_owned()]);
        assert_eq!(views.owner("AAPL"), Some("p@1"));
        assert!(views.take(ViewKind::Autonomy, json!({"switch": 3})).is_err());
        assert!(views.autonomous());
    }
}
