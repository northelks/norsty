//! The trading agent: `norsty run trade`. Every look it reads the user's switch; while the
//! paper mode is on and the market is open it keeps the account at the strategy's newest
//! decision through [`Session`]: the halt, the limits, a stop under every position. Off, it
//! sends nothing. On a halted account it only cancels what Stop could not and keeps the
//! stops. What it did goes to the journal.

use std::path::Path;
use std::time::Duration;

use crate::api::Api;
use crate::api::paper::{Due, Session, due, load_switch};
use norsty_agents::lfn::Capability;
use norsty_agents::runtime::clock::Pace;
use norsty_agents::runtime::{Priority, Runtime, Spawn};
use norsty_alpaca::orders::OrderPath;
use norsty_data::Store;
use norsty_proto::paper::Switch;
use serde_json::{Value, json};

/// A decision and what it was made for: read once a day, not at every look.
struct Today {
    day: jiff::civil::Date,
    strategy: String,
    group: usize,
    due: Due,
}

/// What `switch` asks to hold today.
fn decide(api: &Api, switch: &Switch, now: jiff::Timestamp) -> anyhow::Result<Today> {
    let day = norsty_market::time::ny_date(now.as_second());
    let market = api.paper_market(switch.group, day)?;
    let due = due(&switch.strategy, &market)?
        .ok_or_else(|| anyhow::anyhow!("{} has decided nothing yet", switch.strategy))?;
    let have = norsty_market::time::ny_date(due.through);
    let want = Store::open(api.data()).calendar()?.last_closed(now.as_second());
    anyhow::ensure!(
        want.is_some_and(|want| have >= want),
        "the store's prices end on {have}: run norsty ingest daily first"
    );
    Ok(Today { day, strategy: switch.strategy.clone(), group: switch.group, due })
}

/// What the agent keeps between its looks.
#[derive(Default)]
struct Kept {
    today: Option<Today>,
    /// The account whose journal was checked against the broker since the start.
    reconciled: Option<String>,
}

/// One look: what is worth a line now, and what was done.
async fn look(
    api: &Api,
    switch: &Switch,
    now_ms: i64,
    kept: &mut Kept,
) -> anyhow::Result<(Value, Vec<Value>)> {
    let off = || (json!({ "trader": "paper trading is off: nothing sent" }), Vec::new());
    let accounts = api.broker_accounts()?;
    let account = norsty_alpaca::orders::accounts::find(&accounts, &switch.account)
        .map_err(anyhow::Error::msg)?
        .clone();
    if !switch.on && norsty_alpaca::orders::accounts::halted(&account).is_none() {
        return Ok(off());
    }
    let broker =
        api.paper_broker()?.ok_or_else(|| anyhow::anyhow!("no keys of the paper account"))?;
    let path = OrderPath::new(account, broker)?;
    if kept.reconciled.as_ref() != Some(&path.account.name) {
        let found = path.reconcile().await?;
        println!("{}", json!({ "reconciled": found }));
        kept.reconciled = Some(path.account.name.clone());
    }
    let mut session = Session::open(&path)?;
    if let Some(why) = path.halted() {
        return Ok((json!({ "trader": "halted", "why": why }), session.halted().await?));
    }
    let on = json!({ "trader": "on", "strategy": switch.strategy });
    if !path.broker().market_open().await? {
        return Ok((on, Vec::new()));
    }
    let now = jiff::Timestamp::from_millisecond(now_ms)?;
    let day = norsty_market::time::ny_date(now.as_second());
    let known = kept
        .today
        .as_ref()
        .is_some_and(|k| (k.day, &k.strategy, k.group) == (day, &switch.strategy, switch.group));
    if !known {
        let (api, switch) = (api.clone(), switch.clone());
        // Reads the store and replays the strategy: off the runtime's threads.
        kept.today = Some(tokio::task::spawn_blocking(move || decide(&api, &switch, now)).await??);
    }
    let Some(today) = &kept.today else { return Ok((on, Vec::new())) };
    let day_pnl = norsty_alpaca::orders::limits::day_pnl_or_worst(path.broker().day_pnl().await);
    Ok((on, session.look(&today.due, switch.capital, day_pnl).await?))
}

pub fn trade(rt: &Runtime, every: Duration, data: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        rt.clock().pace() == Pace::Live,
        "the trading agent runs live only: a run on history trades nothing"
    );
    let api = crate::agents::study::api_over(data);
    let spec = Spawn::new("trader", "trade", Priority::Trading).with(Capability::ProposeOrder);
    rt.spawn(spec, None, move |ctx| async move {
        let mut kept = Kept::default();
        let mut said = Value::Null;
        while !ctx.terminating() {
            let state = match &load_switch(api.data()) {
                None => json!({ "trader": "paper trading is off: nothing sent" }),
                Some(switch) => match look(&api, switch, ctx.runtime().now(), &mut kept).await {
                    Ok((state, done)) => {
                        for action in done {
                            println!("{action}");
                            ctx.propose_order(action).await.map_err(|e| e.to_string())?;
                        }
                        state
                    }
                    Err(e) => json!({ "trader": format!("{e:#}") }),
                },
            };
            // A look a minute: its state is worth a line when it changes.
            if state != said {
                println!("{state}");
                said = state;
            }
            ctx.sleep(every).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    Ok(())
}
