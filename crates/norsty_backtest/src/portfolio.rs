//! The backtest of a strategy on a group of stocks.
//!
//! A bar goes in this order: splits and dividends reach the shares held overnight (on the
//! first bar of a day), the orders of the bar before fill at the open, the account is valued
//! at the close, and the strategy, shown the market as known at that close, may decide anew.
//! A decision never trades in the bar that made it.
//!
//! The figures are counted from the account at the close of each day, whatever the bars, so
//! a strategy on 5-minute bars and one on daily bars compare.
//!
//! [`orders`] turns a decision into share counts from the bar's closes. Paper trading uses
//! the same function, so what is tested is what is sent.

use std::collections::BTreeMap;

use norsty_market::bars::Tf;
use norsty_market::signals::mean_and_deviation;
use norsty_proto::strategies::{Cause, Choice, Decided, Fill, Metrics, Run, Trade};
use serde::{Deserialize, Serialize};

use crate::costs::{Side as FeeSide, alpaca};
use crate::market::{Market, View};
use crate::{Fees, Shares, stats};

/// A strategy: long only, no borrowing.
pub trait Strategy {
    fn name(&self) -> &str;

    /// Its settings as text, such as "lookback=252 top=10": what the ledger tells variants
    /// apart by.
    fn settings(&self) -> String;

    /// The bars it decides on, 5 minutes to a day.
    fn timeframe(&self) -> Tf {
        Tf::D1
    }

    /// The portfolio wanted after the bar's close, every stock looked at included; `None`
    /// leaves the account alone. A stock held and not named is sold.
    fn decide(&mut self, now: &View<'_>) -> Option<Vec<Choice>>;
}

/// How a run deals.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Dealing {
    pub cash: f64,
    pub slippage_bps: f64,
    pub shares: Shares,
    pub fees: Fees,
}

impl Default for Dealing {
    fn default() -> Self {
        Self { cash: 100_000.0, slippage_bps: 5.0, shares: Shares::Whole, fees: Fees::Alpaca }
    }
}

/// Shares to buy (positive) or sell at the next open.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Order {
    pub symbol: String,
    pub qty: f64,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum RunError {
    #[error("the market has no days")]
    Empty,
    #[error("the strategy decides on {strategy} bars and the market has {market}")]
    Timeframe { strategy: &'static str, market: &'static str },
    #[error("the strategy named {0}, which is not in the group today")]
    Unknown(String),
    #[error("the strategy named {0} twice")]
    Twice(String),
    #[error("weights must be 0 or more and add up to 1 at most, not {0}")]
    Weights(f64),
}

/// Days without a bar after which a holding is taken for delisted.
const GONE_AFTER: usize = 5;
const DAYS_A_YEAR: f64 = 252.0;
const DUST: f64 = 1e-9;

/// The orders that move `held` shares to `choices`, with `equity` dollars in all, at
/// `prices` (today's closes): sales first, then purchases. A stock without a price waits.
pub fn orders(
    choices: &[Choice],
    held: &BTreeMap<String, f64>,
    prices: &BTreeMap<String, f64>,
    equity: f64,
    shares: Shares,
) -> Result<Vec<Order>, RunError> {
    let mut wanted: BTreeMap<&str, f64> = held.keys().map(|s| (s.as_str(), 0.0)).collect();
    let mut named = std::collections::BTreeSet::new();
    let mut total = 0.0;
    for choice in choices {
        if !named.insert(choice.symbol.as_str()) {
            return Err(RunError::Twice(choice.symbol.clone()));
        }
        if !(choice.weight.is_finite() && choice.weight >= 0.0) {
            return Err(RunError::Weights(choice.weight));
        }
        total += choice.weight;
        wanted.insert(&choice.symbol, choice.weight);
    }
    if total > 1.0 + DUST {
        return Err(RunError::Weights(total));
    }
    let mut out: Vec<Order> = wanted
        .into_iter()
        .filter_map(|(symbol, weight)| {
            let price = prices.get(symbol).copied().filter(|p| *p > 0.0)?;
            let want = match shares {
                Shares::Whole => (weight * equity / price).trunc(),
                Shares::Fractional => weight * equity / price,
            };
            let qty = want - held.get(symbol).copied().unwrap_or(0.0);
            (qty.abs() > DUST).then(|| Order { symbol: symbol.to_owned(), qty })
        })
        .collect();
    out.sort_by_key(|o| o.qty > 0.0);
    Ok(out)
}

/// A stock in the account.
struct Holding {
    shares: f64,
    /// The last close seen, in today's shares.
    price: f64,
    entry_bar: usize,
    paid: f64,
    received: f64,
    /// The last day it traded.
    seen: usize,
}

struct Account<'a> {
    market: &'a Market,
    dealing: &'a Dealing,
    cash: f64,
    held: BTreeMap<usize, Holding>,
    fills: Vec<Fill>,
    trades: Vec<Trade>,
    dividends: f64,
}

impl Account<'_> {
    fn equity(&self) -> f64 {
        self.cash + self.invested()
    }

    fn invested(&self) -> f64 {
        self.held.values().map(|h| h.shares * h.price).sum()
    }

    fn fees(&self, qty: f64, price: f64, bar: usize) -> f64 {
        match self.dealing.fees {
            Fees::Alpaca => {
                let side = if qty > 0.0 { FeeSide::Buy } else { FeeSide::Sell };
                alpaca(side, qty.abs(), price, self.market.times()[bar]).total
            }
            Fees::None => 0.0,
        }
    }

    /// What `qty` shares cost to buy, fees included.
    fn cost(&self, qty: f64, price: f64, bar: usize) -> f64 {
        qty * price + self.fees(qty, price, bar)
    }

    /// The part of a purchase the cash covers: the open may be above the close it was
    /// counted at, and nothing is borrowed.
    fn affordable(&self, qty: f64, price: f64, bar: usize) -> f64 {
        if self.cost(qty, price, bar) <= self.cash {
            return qty;
        }
        // Fees are cents beside the price: room for them, then a whole share less if short.
        let most = ((self.cash - self.fees(qty, price, bar)) / price).clamp(0.0, qty);
        match self.dealing.shares {
            Shares::Whole => most.trunc(),
            Shares::Fractional => most,
        }
    }

    fn deal(&mut self, stock: usize, bar: usize, qty: f64, dealt: f64, cause: Cause) {
        let slip = self.dealing.slippage_bps / 10_000.0;
        let price = if qty > 0.0 { dealt * (1.0 + slip) } else { dealt * (1.0 - slip) };
        let have = self.held.get(&stock).map_or(0.0, |h| h.shares);
        let qty = if qty > 0.0 { self.affordable(qty, price, bar) } else { qty.max(-have) };
        if qty.abs() < DUST {
            return;
        }
        let fees = self.fees(qty, price, bar);
        self.cash -= qty * price + fees;
        let symbol = self.market.stocks()[stock].symbol.clone();
        let holding = self.held.entry(stock).or_insert(Holding {
            shares: 0.0,
            price: dealt,
            entry_bar: bar,
            paid: 0.0,
            received: 0.0,
            seen: self.market.day_of(bar),
        });
        holding.shares += qty;
        if qty > 0.0 {
            holding.paid += qty * price + fees;
        } else {
            holding.received += -qty * price - fees;
        }
        self.fills.push(Fill { bar, symbol: symbol.clone(), qty, price, fees, cause });
        if holding.shares < DUST
            && let Some(done) = self.held.remove(&stock)
        {
            let profit = done.received - done.paid;
            self.trades.push(Trade {
                symbol,
                entry_bar: done.entry_bar,
                exit_bar: bar,
                profit,
                ret: if done.paid > 0.0 { profit / done.paid } else { 0.0 },
            });
        }
    }

    /// Splits and dividends of the day `bar` begins on the shares held overnight.
    fn overnight(&mut self, bar: usize) {
        for (&stock, holding) in &mut self.held {
            // An ex-day's dividend is a share as it is that day, after a split of the day.
            let ratio = self.market.split(stock, bar);
            holding.shares *= ratio;
            holding.price /= ratio;
            let paid = holding.shares * self.market.dividend(stock, bar);
            holding.received += paid;
            self.cash += paid;
            self.dividends += paid;
        }
    }

    /// Values the holdings at the close; at a day's end closes those that stopped trading.
    fn close(&mut self, bar: usize) {
        let day = self.market.day_of(bar);
        let mut gone = Vec::new();
        for (&stock, holding) in &mut self.held {
            if let Some(now) = self.market.bar(stock, bar) {
                holding.price = now.close;
                holding.seen = day;
            } else if self.market.ends_day(bar) && day - holding.seen >= GONE_AFTER {
                gone.push((stock, holding.shares, holding.price));
            }
        }
        for (stock, shares, price) in gone {
            self.deal(stock, bar, -shares, price, Cause::Gone);
        }
    }
}

/// Every decision of `strategy` over `market`, without dealing.
pub fn decisions(strategy: &mut dyn Strategy, market: &Market) -> Vec<Decided> {
    (market.start()..market.times().len())
        .filter_map(|bar| Some(Decided { bar, choices: strategy.decide(&market.at(bar))? }))
        .collect()
}

/// Whether a strategy decides the same when the bars after a decision are cut off: one that
/// does not has read the future. `make` gives a fresh strategy for each run.
pub fn sees_no_future(
    make: &dyn Fn() -> Box<dyn Strategy>,
    market: &Market,
) -> Result<bool, crate::market::MarketError> {
    let whole = decisions(make().as_mut(), market);
    // The last decisions are enough: each cut replays everything before it.
    for decided in whole.iter().rev().take(3) {
        let cut = decisions(make().as_mut(), &market.until(decided.bar + 1)?);
        let before = whole.iter().filter(|d| d.bar <= decided.bar);
        if !cut.iter().eq(before) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Runs `strategy` over the whole of `market`.
pub fn run(
    strategy: &mut dyn Strategy,
    market: &Market,
    dealing: &Dealing,
) -> Result<Run, RunError> {
    let bars = market.start()..market.times().len();
    if bars.is_empty() {
        return Err(RunError::Empty);
    }
    if strategy.timeframe() != market.timeframe() {
        return Err(RunError::Timeframe {
            strategy: strategy.timeframe().name(),
            market: market.timeframe().name(),
        });
    }
    let index: BTreeMap<&str, usize> =
        market.stocks().iter().enumerate().map(|(i, s)| (s.symbol.as_str(), i)).collect();
    let mut account = Account {
        market,
        dealing,
        cash: dealing.cash,
        held: BTreeMap::new(),
        fills: Vec::new(),
        trades: Vec::new(),
        dividends: 0.0,
    };
    let mut waiting: BTreeMap<usize, f64> = BTreeMap::new();
    let (mut days, mut equity) = (Vec::new(), Vec::new());
    let mut decisions = Vec::new();
    let mut exposure = 0.0;
    for bar in bars.clone() {
        account.overnight(bar);
        for (&stock, qty) in &mut waiting {
            *qty *= market.split(stock, bar);
        }
        // Sales first: they pay for the purchases.
        let mut due: Vec<(usize, f64, f64)> = waiting
            .iter()
            .filter_map(|(&stock, &qty)| market.bar(stock, bar).map(|b| (stock, qty, b.open)))
            .collect();
        due.sort_by_key(|(_, qty, _)| *qty > 0.0);
        for (stock, qty, open) in due {
            waiting.remove(&stock);
            account.deal(stock, bar, qty, open, Cause::Decision);
        }
        account.close(bar);
        let worth = account.equity();
        if market.ends_day(bar) {
            days.push(market.days()[market.day_of(bar)]);
            equity.push(worth);
        }
        exposure += if worth > 0.0 { account.invested() / worth } else { 0.0 };

        let now = market.at(bar);
        let Some(choices) = strategy.decide(&now) else { continue };
        let members: std::collections::BTreeSet<usize> = now.members().collect();
        let mut prices: BTreeMap<String, f64> = BTreeMap::new();
        for choice in &choices {
            let last = index
                .get(choice.symbol.as_str())
                .filter(|i| members.contains(i) || account.held.contains_key(i))
                .and_then(|&i| market.bar(i, bar))
                .ok_or_else(|| RunError::Unknown(choice.symbol.clone()))?;
            prices.insert(choice.symbol.clone(), last.close);
        }
        let mut held = BTreeMap::new();
        for (&stock, holding) in &account.held {
            let symbol = &market.stocks()[stock].symbol;
            held.insert(symbol.clone(), holding.shares);
            prices.insert(symbol.clone(), holding.price);
        }
        // A new decision replaces the orders still waiting for a stock to trade.
        waiting = orders(&choices, &held, &prices, worth, dealing.shares)?
            .into_iter()
            .filter_map(|o| index.get(o.symbol.as_str()).map(|&i| (i, o.qty)))
            .collect();
        decisions.push(Decided { bar, choices });
    }
    let metrics = metrics(&account, &equity, exposure / bars.len() as f64);
    Ok(Run {
        strategy: strategy.name().to_owned(),
        settings: strategy.settings(),
        timeframe: strategy.timeframe().name().to_owned(),
        start: market.start(),
        times: market.times()[market.start()..].to_vec(),
        days,
        equity,
        decisions,
        fills: account.fills,
        trades: account.trades,
        metrics,
    })
}

fn metrics(account: &Account<'_>, equity: &[f64], exposure: f64) -> Metrics {
    let days = equity.len() as f64;
    let years = days / DAYS_A_YEAR;
    let cash = account.dealing.cash;
    let growth = equity.last().copied().unwrap_or(cash) / cash;
    let returns = stats::equity_returns(equity, cash);
    let mut peak = cash;
    let mut max_drawdown: f64 = 0.0;
    for &worth in equity {
        peak = peak.max(worth);
        max_drawdown = max_drawdown.min(worth / peak - 1.0);
    }
    let deviation = mean_and_deviation(&returns).map_or(0.0, |(_, deviation)| deviation);
    let trades = &account.trades;
    let traded: f64 = account.fills.iter().map(|f| f.qty.abs() * f.price).sum();
    let wins = trades.iter().filter(|t| t.profit > 0.0).count();
    Metrics {
        total_return: growth - 1.0,
        cagr: if growth > 0.0 { growth.powf(1.0 / years) - 1.0 } else { -1.0 },
        volatility: deviation * DAYS_A_YEAR.sqrt(),
        sharpe: stats::sharpe(&returns) * DAYS_A_YEAR.sqrt(),
        max_drawdown,
        trades: trades.len(),
        win_rate: if trades.is_empty() { 0.0 } else { wins as f64 / trades.len() as f64 },
        exposure,
        turnover: traded / years / (equity.iter().sum::<f64>() / days),
        fees: account.fills.iter().map(|f| f.fees).sum(),
        dividends: account.dividends,
    }
}
