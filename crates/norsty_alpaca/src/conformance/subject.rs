//! Alpaca on its mocked API as the subject of the conformance suite: the mock plays every fault, so every check and drill runs. Never a paper or
//! live account.

use super::{Faults, Subject};
use norsty_orders::BrokerOrder;

use crate::mock::MockAlpaca;
use crate::trading::{AlpacaTrading, Auth};

/// The mocked API and the trading client over it.
#[derive(Debug, Clone)]
pub struct MockSubject(pub MockAlpaca);

impl MockSubject {
    pub async fn start() -> Result<Self, String> {
        MockAlpaca::start().await.map(Self).map_err(|e| e.to_string())
    }
}

impl Subject for MockSubject {
    type Broker = AlpacaTrading;

    fn name(&self) -> String {
        "alpaca (mock)".into()
    }

    fn broker(&self) -> AlpacaTrading {
        AlpacaTrading::new(&self.0.url, Auth::None)
    }

    fn set_price(&self, symbol: &str, price: f64) {
        self.0.set_price(symbol, price);
    }

    fn all_orders(&self) -> Vec<BrokerOrder> {
        self.0.all_orders()
    }

    fn faults(&self) -> Option<&dyn Faults> {
        Some(self)
    }
}

impl Faults for MockSubject {
    fn link(&self, up: bool) {
        self.0.state.lock().down = !up;
    }

    fn partial(&self, share: Option<f64>) {
        self.0.state.lock().partial = share;
    }

    fn reject_next(&self, why: &str) {
        self.0.state.lock().reject_next = Some(why.to_string());
    }

    fn halt_symbol(&self, symbol: &str) {
        self.0.state.lock().halted.push(symbol.to_uppercase());
    }

    fn clock_offset(&self, ms: i64) {
        self.0.state.lock().clock_offset_ms = ms;
    }

    fn submits(&self) -> usize {
        self.0.state.lock().submits
    }
}
