//! Paper trading of the strategies in Rust. After each close the strategy's newest decision
//! becomes a plan by the same [`orders`] the backtest uses; while the market is open
//! [`Session::look`] sends the plan through the order path of a paper account: sales first,
//! then purchases, each once however often it looks. The switch is the user's alone.
//!
//! Where it differs from the test: every purchase carries a stop at the broker
//! ([`FAR_STOP`] below the price, the order path demands one), the capital is a fixed sum,
//! and orders go out after the open rather than at it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use norsty_alpaca::orders::limits::LimitHit;
use norsty_alpaca::orders::path::Intent;
use norsty_alpaca::orders::{
    AccountConf, Broker, Limits, OrderPath, Placed, Refusal, Side, Venue, accounts,
};
use norsty_backtest::Shares;
use norsty_backtest::ledger;
use norsty_backtest::market::Market;
use norsty_backtest::portfolio::{Strategy, decisions, orders, sees_no_future};
use norsty_backtest::strategies::{Wanted, by_name, known};
use norsty_market::bars::Tf;
use norsty_proto::paper::{OrderState, PaperStatus, Plan, PlannedOrder, Switch};
use norsty_proto::strategies::Choice;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::api::backtests::{family, group_market};
use crate::api::{Api, paths};

/// How far under the price the stop at the broker stands: a guard against a disaster, far
/// enough not to be the strategy's exit.
pub const FAR_STOP: f64 = 0.35;
/// The broker's failures on one order before it is given up.
const TRIES: u32 = 5;
/// The decisions are replayed from this many days back, so a yearly one is among them.
const REPLAYED_DAYS: i64 = 400;

/// Where the switch is kept.
#[must_use]
pub fn switch_path(data: &Path) -> PathBuf {
    data.join("paper.json")
}

/// The switch, `None` when never set or not readable (which counts as off).
#[must_use]
pub fn load_switch(data: &Path) -> Option<Switch> {
    std::fs::read(switch_path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

fn write_json<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Whole or not at all: a crash in the middle must not lose which positions are ours.
    let part = path.with_extension("part");
    std::fs::write(&part, serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?)?;
    std::fs::rename(part, path)
}

pub fn save_switch(data: &Path, switch: &Switch) -> std::io::Result<()> {
    write_json(&switch_path(data), switch)
}

/// What a plan would buy with an empty account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Purchase {
    pub symbol: String,
    pub qty: f64,
    pub price: f64,
}

/// What a strategy wants now, with the closes its orders are counted at.
#[derive(Debug, Clone, PartialEq)]
pub struct Due {
    pub strategy: String,
    pub settings: String,
    pub decided: i64,
    pub choices: Vec<Choice>,
    prices: BTreeMap<String, f64>,
    /// The market's last day.
    pub through: i64,
}

impl Due {
    /// The orders that would build the portfolio in an account that holds nothing.
    pub fn from_nothing(&self, capital: f64) -> anyhow::Result<Vec<Purchase>> {
        let wanted = orders(&self.choices, &BTreeMap::new(), &self.prices, capital, Shares::Whole)?;
        Ok(wanted
            .into_iter()
            .map(|o| Purchase { price: self.prices[&o.symbol], symbol: o.symbol, qty: o.qty })
            .collect())
    }
}

/// The strategy named `name`, if it is one paper trading can follow: a plan is made once a
/// day, after the close.
fn daily(name: &str) -> anyhow::Result<Box<dyn Strategy>> {
    anyhow::ensure!(
        known(name)?.functions.is_empty(),
        "{name} asks function agents: such a strategy runs on history only so far"
    );
    let strategy = by_name(name, &Wanted::default())?;
    anyhow::ensure!(
        strategy.timeframe() == Tf::D1,
        "{name} decides on {} bars: only daily strategies trade on paper so far",
        strategy.timeframe().name()
    );
    Ok(strategy)
}

/// The newest decision of the strategy named `name` on `market`, `None` before its first.
pub fn due(name: &str, market: &Market) -> anyhow::Result<Option<Due>> {
    let mut strategy = daily(name)?;
    let Some(last) = market.times().len().checked_sub(1) else { return Ok(None) };
    let Some(decided) = decisions(strategy.as_mut(), market).pop() else { return Ok(None) };
    let prices = market
        .stocks()
        .iter()
        .enumerate()
        .filter_map(|(i, stock)| Some((stock.symbol.clone(), market.bar(i, last)?.close)))
        .collect();
    Ok(Some(Due {
        strategy: name.to_owned(),
        settings: strategy.settings(),
        decided: market.times()[decided.bar],
        choices: decided.choices,
        prices,
        through: market.times()[last],
    }))
}

/// What is kept of an account's paper trading.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Kept {
    /// The symbols the strategies bought; positions of anyone else are never touched.
    ours: BTreeSet<String>,
    plan: Option<Plan>,
}

/// The demo's emulated account.
#[must_use]
pub fn demo_account(data: &Path) -> AccountConf {
    AccountConf::new(&paths::demo_session(data), "demo", Venue::Emu, Limits::emu())
}

fn kept_path(account: &AccountConf) -> PathBuf {
    account.dir.join("portfolio.json")
}

fn load_kept(account: &AccountConf) -> anyhow::Result<Kept> {
    match std::fs::read(kept_path(account)) {
        Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(e) => Err(e.into()),
    }
}

fn cents(price: f64) -> f64 {
    (price * 100.0).round() / 100.0
}

/// Paper trading on one account.
#[derive(Debug)]
pub struct Session<'a, B: Broker> {
    path: &'a OrderPath<B>,
    kept: Kept,
}

impl<'a, B: Broker> Session<'a, B> {
    /// Refuses an account that is not paper (or the demo's emulated one).
    pub fn open(path: &'a OrderPath<B>) -> anyhow::Result<Self> {
        match path.account.venue {
            Venue::Paper | Venue::Emu => {}
            Venue::Live => anyhow::bail!("the account {} is live: paper only", path.account.name),
        }
        Ok(Self { path, kept: load_kept(&path.account)? })
    }

    fn save(&self) -> std::io::Result<()> {
        write_json(&kept_path(&self.path.account), &self.kept)
    }

    /// One look while the market is open: a new decision becomes a plan, what waits is sent,
    /// and every position of ours has its stop. Returns what was done.
    pub async fn look(
        &mut self,
        due: &Due,
        capital: f64,
        day_pnl: f64,
    ) -> anyhow::Result<Vec<Value>> {
        if self.path.halted().is_some() {
            return self.halted().await;
        }
        let known = self.kept.plan.as_ref().is_some_and(|plan| {
            (plan.decided, &plan.strategy, &plan.settings)
                == (due.decided, &due.strategy, &due.settings)
        });
        if !known {
            self.make_plan(due, capital).await?;
        }
        let mut done = Vec::new();
        let sent = self.send(day_pnl, &mut done).await;
        // A refused or failed order leaves its position without the stop taken off for it.
        self.guard(&mut done).await?;
        sent?;
        Ok(done)
    }

    /// One look at a halted account: a purchase that Stop could not cancel is cancelled, and
    /// every position of ours still has its stop. Nothing is bought or sold.
    pub async fn halted(&mut self) -> anyhow::Result<Vec<Value>> {
        let cancelled = self.path.cancel_purchases().await;
        let mut done: Vec<Value> =
            cancelled.iter().flatten().map(|id| json!({ "cancelled": id })).collect();
        self.mark_cancelled()?;
        self.guard(&mut done).await?;
        cancelled?;
        Ok(done)
    }

    /// Stop cancels from its own process: the plan learns it from the account's journal.
    fn mark_cancelled(&mut self) -> anyhow::Result<()> {
        let Some(plan) = &mut self.kept.plan else { return Ok(()) };
        let cancelled = accounts::cancelled_by_halt(&self.path.account)?;
        let mut changed = false;
        for order in &mut plan.orders {
            if matches!(&order.state, OrderState::Sent { id } if cancelled.contains(id)) {
                order.state = OrderState::Refused { why: "cancelled by Stop".to_owned() };
                changed = true;
            }
        }
        if changed {
            self.save()?;
        }
        Ok(())
    }

    async fn make_plan(&mut self, due: &Due, capital: f64) -> anyhow::Result<()> {
        let positions = self.path.broker().positions().await?;
        let at_broker: BTreeMap<String, (f64, f64)> = positions
            .into_iter()
            .map(|p| (p.symbol.to_uppercase(), (p.qty, p.avg_price)))
            .collect();
        self.kept.ours.retain(|symbol| at_broker.contains_key(symbol));
        let ours = &self.kept.ours;
        // A stock out of the group has no close here: its cost stands in, only to sell it.
        let mut prices = due.prices.clone();
        let mut held = BTreeMap::new();
        for symbol in ours {
            let (qty, cost) = at_broker[symbol];
            held.insert(symbol.clone(), qty);
            prices.entry(symbol.clone()).or_insert(cost);
        }
        let foreign = |c: &&Choice| at_broker.contains_key(&c.symbol) && !ours.contains(&c.symbol);
        let mine: Vec<Choice> = due.choices.iter().filter(|c| !foreign(c)).cloned().collect();
        let mut planned: Vec<PlannedOrder> = orders(&mine, &held, &prices, capital, Shares::Whole)?
            .into_iter()
            .map(|order| {
                let price = prices[&order.symbol];
                PlannedOrder {
                    stop: (order.qty > 0.0).then(|| cents(price * (1.0 - FAR_STOP))),
                    symbol: order.symbol,
                    qty: order.qty,
                    price,
                    state: OrderState::Waiting { tries: 0 },
                }
            })
            .collect();
        planned.extend(due.choices.iter().filter(foreign).filter(|c| c.weight > 0.0).map(|c| {
            PlannedOrder {
                symbol: c.symbol.clone(),
                qty: 0.0,
                price: prices.get(&c.symbol).copied().unwrap_or(0.0),
                stop: None,
                state: OrderState::Refused { why: "held already".to_owned() },
            }
        }));
        // Ours from before the send: a crash after it must not make the shares a stranger's.
        self.kept.ours.extend(planned.iter().filter(|o| o.qty > 0.0).map(|o| o.symbol.clone()));
        self.kept.plan = Some(Plan {
            strategy: due.strategy.clone(),
            settings: due.settings.clone(),
            decided: due.decided,
            choices: due.choices.clone(),
            orders: planned,
        });
        self.save()?;
        Ok(())
    }

    async fn send(&mut self, day_pnl: f64, done: &mut Vec<Value>) -> anyhow::Result<()> {
        let Some(mut plan) = self.kept.plan.clone() else { return Ok(()) };
        let waits = |o: &PlannedOrder| matches!(o.state, OrderState::Waiting { .. });
        for i in 0..plan.orders.len() {
            if !waits(&plan.orders[i]) {
                continue;
            }
            // The purchases are paid for by the sales.
            if plan.orders[i].qty > 0.0 && plan.orders.iter().any(|o| o.qty < 0.0 && waits(o)) {
                break;
            }
            let order = &plan.orders[i];
            let intent = Intent {
                strategy: format!("{} {}", plan.strategy, plan.settings),
                key: format!("{}:{}", order.symbol, plan.decided),
                symbol: order.symbol.clone(),
                side: if order.qty > 0.0 { Side::Buy } else { Side::Sell },
                qty: order.qty.abs(),
                price: order.price,
                stop_loss: order.stop,
            };
            let placed = match self.path.release(&order.symbol).await {
                Ok(_) => self.path.place(&intent, day_pnl).await,
                Err(refusal) => Err(refusal),
            };
            let (state, go_on) = after(placed, &order.state);
            done.push(json!({ "symbol": order.symbol, "qty": order.qty, "order": state }));
            plan.orders[i].state = state;
            self.kept.plan = Some(plan.clone());
            self.save()?;
            if !go_on {
                break;
            }
        }
        Ok(())
    }

    /// Puts the stop back under every position of ours that lacks one for all its shares.
    async fn guard(&self, done: &mut Vec<Value>) -> anyhow::Result<()> {
        let open = self.path.broker().open_orders().await?;
        for position in self.path.broker().positions().await? {
            let symbol = position.symbol.to_uppercase();
            if !self.kept.ours.contains(&symbol) || position.qty <= 0.0 {
                continue;
            }
            let on_it = || {
                open.iter()
                    .flat_map(|o| o.flat())
                    .filter(|o| o.open() && o.symbol.eq_ignore_ascii_case(&symbol))
            };
            // An order still filling changes the size: its turn is the next look.
            if on_it().any(|o| !o.is_stop()) {
                continue;
            }
            let covered: f64 = on_it().map(|o| o.qty).sum();
            if (covered - position.qty).abs() < 1e-9 {
                continue;
            }
            let stop = cents(position.price.min(position.avg_price) * (1.0 - FAR_STOP));
            self.path.release(&symbol).await?;
            let set = self.path.protect(&position, stop).await?;
            done.push(json!({ "symbol": symbol, "stop": stop, "id": set.id }));
        }
        Ok(())
    }
}

/// What an order's sending means for it, and whether the next one may go now.
fn after(placed: Result<Placed, Refusal>, before: &OrderState) -> (OrderState, bool) {
    let refusal = match placed {
        Ok(Placed::Sent(o) | Placed::Existing(o)) => return (OrderState::Sent { id: o.id }, true),
        Err(refusal) => refusal,
    };
    match &refusal {
        // These pass by themselves: the minute, the day, the user's word.
        Refusal::Limit(LimitHit::Rate { .. } | LimitHit::DailyLoss { .. })
        | Refusal::Halted(..) => (before.clone(), false),
        Refusal::Broker(_) | Refusal::Journal(_) => {
            let tries = match before {
                OrderState::Waiting { tries } => tries + 1,
                OrderState::Sent { .. } | OrderState::Refused { .. } => TRIES,
            };
            if tries < TRIES {
                (OrderState::Waiting { tries }, false)
            } else {
                (OrderState::Refused { why: refusal.to_string() }, true)
            }
        }
        Refusal::Limit(
            LimitHit::Symbol(_)
            | LimitHit::OrderValue { .. }
            | LimitHit::PositionValue { .. }
            | LimitHit::Nonsense,
        )
        | Refusal::Live(_)
        | Refusal::NoStop
        | Refusal::Other(_) => (OrderState::Refused { why: refusal.to_string() }, true),
    }
}

impl Api {
    /// The market a paper strategy decides on: its group up to yesterday's close. Only the
    /// decision is read from it, so it is no look at the held-out period.
    pub fn paper_market(&self, group: usize, today: jiff::civil::Date) -> anyhow::Result<Market> {
        let from = today.checked_sub(jiff::Span::new().days(REPLAYED_DAYS))?.to_string();
        group_market(self.data(), group, &from, Some(&today.to_string()))
    }

    /// The two conditions before paper: the strategy sees no future, and its run over the
    /// history is in the ledger with the same settings and group. A weak result does not stop it.
    pub fn ready_for_paper(&self, name: &str, group: usize, market: &Market) -> anyhow::Result<()> {
        let settings = daily(name)?.settings();
        let trials = ledger::load(&paths::trials(self.data()))?;
        let (family, symbol) = (family(name), format!("top{group}"));
        anyhow::ensure!(
            trials.iter().any(|t| t.family == family
                && t.params == settings
                && t.symbol == symbol
                && t.world == "history"),
            "{name} ({settings}) has no finished run on {group} stocks: norsty strategy test {name} --group {group}"
        );
        let fresh = || by_name(name, &Wanted::default()).expect("the name was found above");
        anyhow::ensure!(
            sees_no_future(&fresh, market)?,
            "{name} decides otherwise when the later days are cut off: it reads the future"
        );
        Ok(())
    }

    /// `paper.status`.
    pub fn paper_status(&self) -> anyhow::Result<PaperStatus> {
        if norsty_data::demo::is_demo(self.data()) {
            // The demo's feed trades by itself: there is no switch of the user's.
            let account = demo_account(self.data());
            return Ok(PaperStatus { switch: None, plan: load_kept(&account)?.plan });
        }
        let switch = load_switch(self.data());
        let accounts = self.accounts()?;
        let plan = switch
            .as_ref()
            .and_then(|s| accounts.iter().find(|a| a.name == s.account))
            .map(load_kept)
            .transpose()?
            .and_then(|kept| kept.plan);
        Ok(PaperStatus { switch, plan })
    }
}
