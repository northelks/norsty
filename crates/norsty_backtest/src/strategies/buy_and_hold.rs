//! Every stock of the group in equal parts: what any other strategy has to beat.

use norsty_market::bars::Tf;
use norsty_proto::strategies::Choice;

use crate::market::View;
use crate::portfolio::Strategy;

#[derive(Debug, Clone)]
pub struct BuyAndHold {
    pub timeframe: Tf,
    started: bool,
}

impl BuyAndHold {
    #[must_use]
    pub const fn new(timeframe: Tf) -> Self {
        Self { timeframe, started: false }
    }
}

impl Strategy for BuyAndHold {
    fn name(&self) -> &'static str {
        "buy_and_hold"
    }

    fn settings(&self) -> String {
        super::on(self.timeframe, "equal parts, yearly".to_owned())
    }

    fn timeframe(&self) -> Tf {
        self.timeframe
    }

    fn decide(&mut self, today: &View<'_>) -> Option<Vec<Choice>> {
        let members: Vec<usize> = today.members().collect();
        if members.is_empty() || (self.started && !super::new_year(today)) {
            return None;
        }
        self.started = true;
        let weight = 1.0 / members.len() as f64;
        Some(
            members
                .into_iter()
                .map(|stock| Choice {
                    symbol: today.symbol(stock).to_owned(),
                    score: None,
                    weight,
                    why: "in the group".to_owned(),
                })
                .collect(),
        )
    }
}
