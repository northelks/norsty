//! The trading account beyond the order path's [`Broker`]: the account, the market clock,
//! assets, closing a position, the trading history, watchlists and the equity curve, shaped
//! like Alpaca's Trading API. Alpaca is the only broker, so this is its own contract (it
//! used to be the multi-broker `norsty_platform`); [`BrokerCaps`] says what the account
//! takes, and [`crate::conformance`] checks the client against the mocked API.
//!
//! The guards (hard limits, the halt, idempotent client ids, stops at the broker) sit in
//! front of it, in `norsty_orders`' order path.

use std::future::Future;

use serde::{Deserialize, Serialize};

use norsty_orders::broker::{
    Broker, BrokerError, BrokerOrder, OrderClass, OrderRequest, OrderType, Side, TimeInForce,
};

/// What a broker can do. A host reads it before it offers a feature, and
/// [`BrokerCaps::check`] refuses an order the broker would not take, before it leaves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BrokerCaps {
    /// The broker's name (`emu`, `null`, `alpaca`).
    pub name: String,
    /// Orders go to a practice account, not real money.
    pub paper: bool,
    pub fractional: bool,
    pub short: bool,
    /// Limit orders before the open and after the close.
    pub extended_hours: bool,
    pub order_types: Vec<OrderType>,
    pub order_classes: Vec<OrderClass>,
    pub time_in_force: Vec<TimeInForce>,
    pub watchlists: bool,
    pub portfolio_history: bool,
}

impl BrokerCaps {
    /// Whether the broker takes this order's type, class and time in force.
    pub fn check(&self, o: &OrderRequest) -> Result<(), BrokerError> {
        let kind = o.order_type();
        if !self.order_types.contains(&kind) {
            return Err(BrokerError::Unsupported(format!(
                "{} orders at {}",
                kind.name(),
                self.name
            )));
        }
        let class = o.order_class();
        if !self.order_classes.contains(&class) {
            return Err(BrokerError::Unsupported(format!(
                "{} orders at {}",
                class.name(),
                self.name
            )));
        }
        let tif = o.time_in_force();
        if !self.time_in_force.contains(&tif) {
            return Err(BrokerError::Unsupported(format!(
                "time in force {} at {}",
                tif.name(),
                self.name
            )));
        }
        if o.qty.fract() != 0.0 && !self.fractional {
            return Err(BrokerError::Unsupported(format!(
                "fractional quantities at {}",
                self.name
            )));
        }
        Ok(())
    }
}

/// The account as the broker reports it.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Account {
    pub id: String,
    /// `active`, or the broker's word for why it is not.
    pub status: String,
    pub currency: String,
    pub cash: f64,
    pub equity: f64,
    /// The equity at the last close, so `equity - last_equity` is today's P&L.
    pub last_equity: f64,
    pub buying_power: f64,
    /// Day trades in the last five trading days (the pattern day trader rule).
    pub day_trades: u32,
    pub pattern_day_trader: bool,
    pub trading_blocked: bool,
}

impl Account {
    pub fn day_pnl(&self) -> f64 {
        self.equity - self.last_equity
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AssetClass {
    UsEquity,
}

/// One tradable thing and what the broker allows with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub symbol: String,
    pub class: AssetClass,
    pub exchange: String,
    pub tradable: bool,
    pub fractionable: bool,
    pub shortable: bool,
    pub easy_to_borrow: bool,
}

/// The market's clock at the broker (epoch milliseconds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketClock {
    pub now: i64,
    pub is_open: bool,
    pub next_open: i64,
    pub next_close: i64,
}

/// One entry of the trading history: a fill, or a non-trade event (a dividend, a fee, a
/// transfer) in `kind`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Activity {
    pub id: String,
    /// `fill`, `partial_fill`, `dividend`, `fee`, `transfer`, …
    pub kind: String,
    pub symbol: Option<String>,
    pub side: Option<Side>,
    pub qty: f64,
    pub price: f64,
    /// The cash amount of a non-trade event.
    pub amount: f64,
    pub order_id: Option<String>,
    /// Epoch milliseconds.
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Watchlist {
    pub id: String,
    pub name: String,
    pub symbols: Vec<String>,
}

/// One point of the account's equity curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct EquityPoint {
    /// Epoch seconds.
    pub t: i64,
    pub equity: f64,
    pub profit_loss: f64,
}

/// The whole broker contract: the order path's [`Broker`] (submit, look up, open orders,
/// positions, move a stop, cancel, the clock) and the rest of a trading account. Methods a
/// broker does not have answer [`BrokerError::Unsupported`]; [`BrokerContract::caps`] says
/// which in advance.
pub trait BrokerContract: Broker {
    fn caps(&self) -> BrokerCaps;

    fn account(&self) -> impl Future<Output = Result<Account, BrokerError>> + Send;

    /// Whether the market is open and when it opens and closes next.
    fn market_clock(&self) -> impl Future<Output = Result<MarketClock, BrokerError>> + Send;

    /// None when the broker does not know the symbol.
    fn asset(
        &self,
        symbol: &str,
    ) -> impl Future<Output = Result<Option<Asset>, BrokerError>> + Send;

    /// Closes the whole position in `symbol` at market, after cancelling its open orders
    /// (its stop and target). The one order a person may send by hand.
    fn close_position(
        &self,
        symbol: &str,
    ) -> impl Future<Output = Result<BrokerOrder, BrokerError>> + Send;

    /// The trading history after `after` (epoch milliseconds), oldest first.
    fn activities(
        &self,
        after: i64,
    ) -> impl Future<Output = Result<Vec<Activity>, BrokerError>> + Send;

    fn watchlists(&self) -> impl Future<Output = Result<Vec<Watchlist>, BrokerError>> + Send {
        async { Err(BrokerError::Unsupported("watchlists".into())) }
    }

    /// The equity curve between `from` and `to` (epoch seconds), one point a day.
    fn portfolio_history(
        &self,
        _from: i64,
        _to: i64,
    ) -> impl Future<Output = Result<Vec<EquityPoint>, BrokerError>> + Send {
        async { Err(BrokerError::Unsupported("portfolio history".into())) }
    }
}
