//! Function agents as a strategy sees them: methods that take a typed question and give a
//! typed answer. Who answers is not known here. The core answers from kept answers only, so a
//! test on history is repeatable and calls no model while it runs.

use norsty_proto::functions::{Breadth, Dips, Picks, Posture};

/// The function agents a strategy may ask. `None` is "not answered yet": the strategy leaves
/// the account alone, and whoever runs it gets the question answered and runs it again.
pub trait Functions: std::fmt::Debug + Send + Sync {
    /// How much of the capital belongs in stocks in a market like this.
    fn read_market(&self, market: &Breadth) -> Option<Posture>;

    /// Which of the stocks that fell are worth buying.
    fn pick_dips(&self, dips: &Dips) -> Option<Picks>;
}

/// Nobody to ask: what a strategy that asks nothing is given.
#[derive(Debug, Clone, Copy, Default)]
pub struct Nobody;

impl Functions for Nobody {
    fn read_market(&self, _market: &Breadth) -> Option<Posture> {
        None
    }

    fn pick_dips(&self, _dips: &Dips) -> Option<Picks> {
        None
    }
}
