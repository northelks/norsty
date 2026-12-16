//! The paper stage (plan P6): the same strategy and driver after each regular close, its
//! target sent through the order path (`norsty_orders`) to Alpaca paper.
//!
//! [`plan`] replays the strategy over the bars known at the close (as the backtest does) and
//! says what the account should hold for the next session; [`act`] sends the difference as
//! one market order through [`OrderPath::place`], which keeps its guards: the halt, the
//! limits, a stop at the broker on every entry and idempotent client ids. The intent's key
//! is the symbol and the bar, so running again after the same close sends nothing twice.
//! An entry's stop is the chapter-6 signal stop: a box past the last opposite column.
//!
//! Nothing here starts by itself: the user starts a paper run with their own Alpaca login.
//! Tests use the mocked Alpaca API.

use norsty_orders::path::Intent;
use norsty_orders::{Broker, OrderPath, Placed, Refusal, Side as OrderSide};
use norsty_pnf::patterns::Side;
use norsty_pnf::stops::signal_stop;
use norsty_strategy::{Driver, Strategy};
use serde::{Deserialize, Serialize};

use crate::{BacktestError, Input};

/// What the account should hold for the next session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub symbol: String,
    /// The bar the plan was made at (the last closed one) and its time.
    pub bar: usize,
    pub time: i64,
    pub close: f64,
    /// The strategy's target, a fraction of the capital.
    pub target: f64,
    /// Whole shares for the target at the close.
    pub shares: f64,
    /// The protective stop for a long, at the chapter-6 signal stop.
    pub stop: Option<f64>,
}

/// The plan after the last bar of `input` for `capital` dollars.
pub fn plan<S: Strategy>(
    strategy: S,
    symbol: &str,
    input: Input<'_>,
    capital: f64,
) -> Result<Option<Plan>, BacktestError> {
    if input.bars.len() != input.times.len() {
        return Err(BacktestError::Lengths);
    }
    let Some(last) = input.bars.len().checked_sub(1) else { return Ok(None) };
    let mut driver = Driver::new(strategy)?;
    driver.prepare(&input.bars[..crate::next_split(input.splits, 0, input.bars.len())])?;
    for (i, bar) in input.bars.iter().enumerate() {
        if input.splits.iter().any(|s| s.bar == i && s.ratio > 0.0) {
            driver.rebuild(&crate::adjusted_history(input.bars, input.splits, i))?;
            driver.prepare(&input.bars[i..crate::next_split(input.splits, i, input.bars.len())])?;
        }
        driver.bar(*bar);
    }
    let close = input.bars[last].close;
    let target = driver.position();
    let chart = driver.chart();
    // The strategy's own stop when it keeps one (a DSL program), else the chapter-6 signal stop.
    let stop = driver.strategy().stop().or_else(|| {
        signal_stop(&chart, chart.columns.len(), Side::Buy).map(|level| chart.scale.price(level))
    });
    let shares = if close > 0.0 { (target * capital / close).trunc() } else { 0.0 };
    Ok(Some(Plan {
        symbol: symbol.to_uppercase(),
        bar: last,
        time: input.times[last],
        close,
        target,
        shares,
        stop: stop.filter(|s| *s < close),
    }))
}

/// Sends what moves the broker's position to the plan; `None` when it already holds it.
pub async fn act<B: Broker>(
    path: &OrderPath<B>,
    strategy: &str,
    plan: &Plan,
    day_pnl: f64,
) -> Result<Option<Placed>, Refusal> {
    let held = path
        .broker()
        .positions()
        .await?
        .iter()
        .find(|p| p.symbol.eq_ignore_ascii_case(&plan.symbol))
        .map_or(0.0, |p| p.qty);
    let qty = plan.shares - held;
    if qty.abs() < 1e-9 {
        return Ok(None);
    }
    let side = if qty > 0.0 { OrderSide::Buy } else { OrderSide::Sell };
    let intent = Intent {
        strategy: strategy.to_owned(),
        key: format!("{}:{}", plan.symbol, plan.time),
        symbol: plan.symbol.clone(),
        side,
        qty: qty.abs(),
        price: plan.close,
        limit_price: None,
        stop_loss: if side == OrderSide::Buy { plan.stop } else { None },
        take_profit: None,
        trace_id: None,
    };
    path.place(&intent, day_pnl).await.map(Some)
}
