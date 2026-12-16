//! The autonomous paper mode (plan R7). The user switches it on (`norsty autonomy on`, a
//! typed confirmation at a terminal: that is the user's start); then the trading agent runs
//! the programs that passed every gate on Alpaca paper without asking, by these rules:
//!
//! - At most [`MAX_PROGRAMS`] programs at once, the earliest through shadow first; the
//!   mode's capital split equally between them, and a program's share split over its
//!   `max-positions`.
//! - One program a ticker: a held ticker stays with its holder; a free one goes to the
//!   first program, in the order they passed the gates, that wants it.
//! - A program is retired when its drawdown since it went to paper passes [`RETIRE_AT`]
//!   times its worst in simulation (measured as the gates measure, on the paper period);
//!   its positions close, and it comes back only as a new version through every gate.
//! - The gatekeeper may block an opening; closing is never blocked.
//! - Every order goes through the order path: the halt (the kill switch), the hard limits,
//!   a stop at the broker on every entry, idempotent ids. Only paper and emulated accounts.
//!
//! The plan of each look replays the program over every bar known now, so after a sleep the
//! positions catch up with the bars that were missed before anything else.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use norsty_backtest::paper;
use norsty_orders::{Broker, OrderPath, Placed, Venue};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::gatekeeper::{Gatekeeper, Permission};
use crate::gates::{Gate, Market, Outcome, measure_since};
use crate::store::{GateRow, Store, Stored};

pub const MAX_PROGRAMS: usize = 3;
pub const RETIRE_AT: f64 = 1.5;
/// Days of paper before the drawdown rule can retire a program.
pub const RETIRE_AFTER_DAYS: i64 = 20;

/// The user's switch (`data/autonomy.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Switch {
    pub on: bool,
    /// The configured account (its venue must be paper).
    pub account: String,
    /// Dollars the mode may use, split between the programs.
    pub capital: f64,
    /// The tickers the mode trades.
    pub symbols: Vec<String>,
    /// Who set it and when.
    pub by: String,
    pub at_ms: i64,
}

#[must_use]
pub fn switch_path(data: &Path) -> PathBuf {
    data.join("autonomy.json")
}

/// The switch, when one was ever set.
#[must_use]
pub fn load_switch(data: &Path) -> Option<Switch> {
    std::fs::read(switch_path(data)).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

pub fn save_switch(data: &Path, switch: &Switch) -> std::io::Result<()> {
    let text = serde_json::to_vec_pretty(switch).map_err(std::io::Error::other)?;
    std::fs::write(switch_path(data), text)
}

/// Which program holds each ticker (`data/autonomy-owners.json`).
fn owners_path(data: &Path) -> PathBuf {
    data.join("autonomy-owners.json")
}

fn load_owners(data: &Path) -> BTreeMap<String, String> {
    std::fs::read(owners_path(data))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn save_owners(data: &Path, owners: &BTreeMap<String, String>) -> std::io::Result<()> {
    std::fs::write(
        owners_path(data),
        serde_json::to_vec_pretty(owners).map_err(std::io::Error::other)?,
    )
}

/// A program in the mode.
#[derive(Debug, Clone, PartialEq)]
pub struct Active {
    pub stored: Stored,
    pub program: norsty_dsl::Program,
    /// When it passed shadow (epoch ms): its paper period starts here.
    pub ready_ms: i64,
    /// Its worst drawdown in the simulation gate.
    pub worst_drawdown: f64,
}

/// The programs ready for paper (shadow passed, paper pending, not retired), the latest
/// version of each name, in the order they passed shadow, at most [`MAX_PROGRAMS`].
pub fn active(store: &Store) -> Result<Vec<Active>, String> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for stored in store.list().map_err(|e| e.to_string())? {
        if !seen.insert(stored.name.clone()) {
            continue;
        }
        let rows = store.gates(&stored.name, stored.version).map_err(|e| e.to_string())?;
        let shadow = rows.iter().find(|r| r.gate == Gate::Shadow && r.outcome == Outcome::Passed);
        let paper: Vec<&GateRow> = rows.iter().filter(|r| r.gate == Gate::Paper).collect();
        let ready = paper.last().is_some_and(|r| r.outcome == Outcome::Pending);
        let (Some(shadow), true) = (shadow, ready) else { continue };
        let worst = rows
            .iter()
            .find(|r| r.gate == Gate::Simulation)
            .and_then(|r| r.details["measure"]["max_drawdown"].as_f64())
            .unwrap_or(0.0);
        let Ok(program) = norsty_dsl::parse(&stored.source) else { continue };
        out.push(Active { stored, program, ready_ms: shadow.at_ms, worst_drawdown: worst });
    }
    out.sort_by_key(|a| a.ready_ms);
    out.truncate(MAX_PROGRAMS);
    Ok(out)
}

/// Why the mode did nothing.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Off {
    #[error("the autonomous paper mode is off: the user switches it on (norsty autonomy on)")]
    Off,
    #[error("the account {0} is not paper: the autonomous mode trades paper only")]
    NotPaper(String),
}

/// One look of the trading agent: retirements, then each ticker's plan through the order
/// path. What it did, one JSON object an action.
pub async fn step<B: Broker>(
    path: &OrderPath<B>,
    market: &dyn Market,
    store: &Store,
    gatekeeper: &Gatekeeper,
    switch: &Switch,
    data: &Path,
    now_ms: i64,
    day_pnl: f64,
) -> Result<Vec<Value>, String> {
    if !switch.on {
        return Err(Off::Off.to_string());
    }
    if !matches!(path.account.venue, Venue::Paper | Venue::Emu) {
        return Err(Off::NotPaper(path.account.name.clone()).to_string());
    }
    let mut actions = Vec::new();
    let actives = active(store)?;
    if actives.is_empty() {
        actions.push(json!({ "note": "no program has passed every gate yet" }));
        return Ok(actions);
    }
    // Retirements first: a retired program's tickers close below.
    let mut retired = std::collections::BTreeSet::new();
    for a in &actives {
        let since = a.ready_ms / 1000;
        if now_ms / 1000 - since < RETIRE_AFTER_DAYS * 86_400 {
            continue;
        }
        let m = measure_since(&a.program, market, since, now_ms / 1000)?;
        if m.max_drawdown > RETIRE_AT * a.worst_drawdown.max(1e-9) {
            let row = GateRow {
                gate: Gate::Paper,
                outcome: Outcome::Failed,
                at_ms: now_ms,
                details: json!({ "retired": true, "drawdown": m.max_drawdown, "worst_in_simulation": a.worst_drawdown }),
            };
            store.record(&a.stored.name, a.stored.version, &row).map_err(|e| e.to_string())?;
            actions.push(json!({ "retired": a.stored.id(), "drawdown": m.max_drawdown, "worst_in_simulation": a.worst_drawdown }));
            retired.insert(a.stored.id());
        }
    }
    let capital = switch.capital / actives.len() as f64;
    let mut owners = load_owners(data);
    let held: BTreeMap<String, f64> = path
        .broker()
        .positions()
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .map(|p| (p.symbol.to_uppercase(), p.qty))
        .collect();
    for symbol in &switch.symbols {
        let symbol = symbol.to_uppercase();
        let Ok(whole) = market.daily(&symbol) else { continue };
        let series = whole.window(i64::MIN, now_ms / 1000 + 1);
        let input = norsty_backtest::Input {
            bars: &series.bars,
            times: &series.times,
            splits: &series.splits,
        };
        let holder = owners.get(&symbol).cloned();
        // A holder that left the mode (retired earlier, or replaced by a newer version) is
        // brought back from the store only to close its ticker.
        let gone: Option<Active> = match &holder {
            Some(id) if !actives.iter().any(|a| &a.stored.id() == id) => {
                let (name, version) = id.split_once('@').unwrap_or((id.as_str(), "0"));
                let stored = store.get(name, version.parse().ok()).map_err(|e| e.to_string())?;
                stored.and_then(|stored| {
                    let program = norsty_dsl::parse(&stored.source).ok()?;
                    retired.insert(stored.id());
                    Some(Active { stored, program, ready_ms: 0, worst_drawdown: 0.0 })
                })
            }
            Some(_) | None => None,
        };
        // The holder keeps its ticker (a retired one to close it); a free ticker is offered in order.
        let order: Vec<&Active> = match &holder {
            Some(id) => {
                actives.iter().chain(gone.iter()).filter(|a| &a.stored.id() == id).collect()
            }
            None => actives.iter().filter(|a| !retired.contains(&a.stored.id())).collect(),
        };
        for a in order {
            let id = a.stored.id();
            let held_by_it = owners.values().filter(|v| **v == id).count();
            if holder.is_none() && held_by_it >= a.program.risk.max_positions as usize {
                continue;
            }
            let per_position = capital / f64::from(a.program.risk.max_positions);
            let Some(mut plan) = paper::plan(
                crate::relative::running(&a.program, market, &series.times),
                &symbol,
                input,
                per_position,
            )
            .map_err(|e| e.to_string())?
            else {
                continue;
            };
            if retired.contains(&id) {
                plan.target = 0.0;
                plan.shares = 0.0;
            }
            if holder.is_none() && plan.shares <= 0.0 {
                continue;
            }
            // An open position is not resized as the price moves: an order goes only on an
            // entry or an exit, never to chase a drift of whole shares.
            if plan.shares > 0.0 && held.get(&symbol).is_some_and(|q| *q > 0.0) {
                actions.push(json!({ "symbol": symbol, "program": id, "target": plan.target, "order": "held" }));
                break;
            }
            if plan.shares > 0.0 && holder.is_none() {
                let (permission, why) = gatekeeper.permission(&symbol, now_ms / 1000);
                if permission == Permission::Blocked {
                    actions.push(json!({ "symbol": symbol, "program": id, "blocked": why }));
                    break;
                }
            }
            let placed = paper::act(path, &id, &plan, day_pnl).await;
            let what = match &placed {
                Ok(None) => json!("held already"),
                Ok(Some(Placed::Sent(o))) => json!({ "sent": o.id, "side": o.side, "qty": o.qty }),
                Ok(Some(Placed::Existing(o))) => json!({ "existing": o.id }),
                Err(refusal) => json!({ "refused": refusal.to_string() }),
            };
            if placed.is_ok() {
                if plan.shares > 0.0 {
                    owners.insert(symbol.clone(), id.clone());
                } else {
                    owners.remove(&symbol);
                }
            }
            actions.push(json!({ "symbol": symbol, "program": id, "target": plan.target, "shares": plan.shares, "stop": plan.stop, "order": what }));
            break;
        }
    }
    save_owners(data, &owners).map_err(|e| e.to_string())?;
    Ok(actions)
}
