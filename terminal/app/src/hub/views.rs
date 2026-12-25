//! What the hub reads every quarter minute: paper trading and what the agents found.

use norsty_proto::agents::AgentResult;
use norsty_proto::paper::PaperStatus;

/// The last answer of each view; empty until the first comes.
#[derive(Debug, Clone, Default)]
pub struct Views {
    pub paper: Option<PaperStatus>,
    pub results: Vec<AgentResult>,
}

impl Views {
    /// Whether a strategy trades on paper: the user's switch, or the demo, which has none.
    pub fn trading(&self) -> bool {
        self.paper
            .as_ref()
            .is_some_and(|p| p.switch.as_ref().map_or_else(|| p.plan.is_some(), |switch| switch.on))
    }

    /// The strategy on paper, with its settings.
    pub fn on_paper(&self) -> Option<String> {
        let paper = self.paper.as_ref()?;
        match (&paper.plan, &paper.switch) {
            (Some(plan), _) => Some(format!("{} ({})", plan.strategy, plan.settings)),
            (None, Some(switch)) => Some(switch.strategy.clone()),
            (None, None) => None,
        }
    }
}
