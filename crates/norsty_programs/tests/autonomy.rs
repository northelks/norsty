//! The autonomous paper mode on the mocked Alpaca API (nothing reaches a real account): off
//! sends nothing; on, a program that passed every gate buys with its stop at the broker,
//! once; the gatekeeper blocks an opening; a live account is refused; a retired program's
//! position closes.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use norsty_alpaca::mock::MockAlpaca;
use norsty_alpaca::trading::{AlpacaTrading, Auth};
use norsty_orders::{AccountConf, Broker, Limits, OrderPath, Venue};
use norsty_programs::autonomy::{Switch, step};
use norsty_programs::gatekeeper::Gatekeeper;
use norsty_programs::{Gate, GateRow, Market, Outcome, Series, Store};
use serde_json::json;

const PNF_TREND: &str = include_str!("../../../strategies/pnf_trend.nrs");
const DAY: i64 = 86_400;
const START: i64 = 1_700_000_000;

/// AAPL ends long under pnf-trend (a double top after a decline, held); MSFT never trades.
struct Two {
    series: BTreeMap<String, Series>,
}

impl Two {
    fn new() -> Self {
        Self::with(3)
    }

    /// `per_box` bars a box: more bars stretch the same chart over more days.
    fn with(per_box: usize) -> Self {
        let make = |tokens: &str| {
            let columns = norsty_sim::market::parse(tokens).unwrap();
            let bars = norsty_sim::market::bars(&columns, 1.0, per_box);
            let times = (0..bars.len() as i64).map(|i| START + i * DAY).collect();
            Series { bars, times, splits: Vec::new() }
        };
        let series = BTreeMap::from([
            ("AAPL".to_owned(), make("O6 X4 O3 X5 O3 X6")),
            ("MSFT".to_owned(), make("X5 O3 X3 O3")),
            ("SPY".to_owned(), make("X6 O3 X6 O3 X6")),
        ]);
        Self { series }
    }

    fn end(&self) -> i64 {
        self.series["AAPL"].times.last().copied().unwrap() + DAY
    }
}

impl Market for Two {
    fn universe(&self) -> Result<Vec<String>, String> {
        Ok(self.series.keys().cloned().collect())
    }

    fn daily(&self, symbol: &str) -> Result<Series, String> {
        self.series.get(symbol).cloned().ok_or_else(|| format!("no {symbol}"))
    }
}

/// A store whose pnf-trend@1 passed every gate up to paper.
fn ready(worst_drawdown: f64, shadow_at_ms: i64) -> Store {
    let store = Store::in_memory().unwrap();
    store.submit(PNF_TREND, "writer", "trend", 1).unwrap();
    for gate in [
        Gate::Checker,
        Gate::Scenarios,
        Gate::Simulation,
        Gate::HeldOut,
        Gate::Emulator,
        Gate::Shadow,
    ] {
        let details = if gate == Gate::Simulation {
            json!({ "measure": { "max_drawdown": worst_drawdown } })
        } else {
            json!({})
        };
        let at_ms = if gate == Gate::Shadow { shadow_at_ms } else { 1 };
        store
            .record("pnf-trend", 1, &GateRow { gate, outcome: Outcome::Passed, at_ms, details })
            .unwrap();
    }
    store
        .record(
            "pnf-trend",
            1,
            &GateRow {
                gate: Gate::Paper,
                outcome: Outcome::Pending,
                at_ms: shadow_at_ms,
                details: json!({}),
            },
        )
        .unwrap();
    store
}

fn limits() -> Limits {
    Limits {
        max_order_value: 20_000.0,
        max_position_value: 20_000.0,
        max_daily_loss: 1_000.0,
        max_orders_per_minute: 30,
        allowed_symbols: vec!["AAPL".into(), "MSFT".into()],
    }
}

fn switch(on: bool) -> Switch {
    Switch {
        on,
        account: "paper".into(),
        capital: 30_000.0,
        symbols: vec!["AAPL".into(), "MSFT".into()],
        by: "user".into(),
        at_ms: 0,
    }
}

async fn desk(venue: Venue, dir: &std::path::Path) -> (MockAlpaca, OrderPath<AlpacaTrading>) {
    let mock = MockAlpaca::start().await.unwrap();
    let market = Two::new();
    let last = market.series["AAPL"].bars.last().unwrap().close;
    mock.set_price("AAPL", last);
    mock.set_price("MSFT", 100.0);
    let path = OrderPath::new(
        AccountConf::new(dir, "paper", venue, limits()),
        AlpacaTrading::new(&mock.url, Auth::None),
    )
    .unwrap();
    (mock, path)
}

#[tokio::test]
async fn off_sends_nothing_and_on_buys_once_with_the_programs_stop() {
    let dir = tempfile::tempdir().unwrap();
    let (_mock, path) = desk(Venue::Paper, dir.path()).await;
    let market = Two::new();
    let now = market.end() * 1000;
    let store = ready(0.05, now);
    let open = Gatekeeper::default();
    let off = step(&path, &market, &store, &open, &switch(false), dir.path(), now, 0.0).await;
    assert!(off.unwrap_err().contains("off"));
    assert!(path.broker().positions().await.unwrap().is_empty());

    let actions =
        step(&path, &market, &store, &open, &switch(true), dir.path(), now, 0.0).await.unwrap();
    let aapl = actions.iter().find(|a| a["symbol"] == "AAPL").expect("AAPL acted on");
    assert!(aapl["order"]["sent"].is_string(), "{actions:?}");
    let stop = aapl["stop"].as_f64().expect("the program's stop");
    assert!(
        !actions.iter().any(|a| a["symbol"] == "MSFT" && a["order"]["sent"].is_string()),
        "MSFT has no signal"
    );
    let positions = path.broker().positions().await.unwrap();
    assert_eq!(positions.len(), 1);
    let orders = path.broker().open_orders().await.unwrap();
    let at_broker = orders
        .iter()
        .flat_map(|o| std::iter::once(o).chain(o.legs.iter()))
        .any(|o| o.kind == "stop" && o.stop_price.is_some_and(|p| (p - stop).abs() < 0.01));
    assert!(at_broker, "the program's stop at the broker: {orders:?}");

    let again =
        step(&path, &market, &store, &open, &switch(true), dir.path(), now, 0.0).await.unwrap();
    assert!(
        !again.iter().any(|a| a["order"]["sent"].is_string()),
        "the same bar sends nothing twice: {again:?}"
    );
}

#[tokio::test]
async fn the_gatekeeper_blocks_an_opening_and_a_live_account_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (_mock, path) = desk(Venue::Paper, dir.path()).await;
    let market = Two::new();
    let now = market.end() * 1000;
    let store = ready(0.05, now);
    let blocked = Gatekeeper::new(HashMap::new(), BTreeSet::from(["AAPL".to_owned()]));
    let actions =
        step(&path, &market, &store, &blocked, &switch(true), dir.path(), now, 0.0).await.unwrap();
    assert!(
        actions.iter().any(|a| a["symbol"] == "AAPL" && a["blocked"].is_string()),
        "{actions:?}"
    );
    assert!(path.broker().positions().await.unwrap().is_empty());

    let live_dir = tempfile::tempdir().unwrap();
    let (_m, live) = desk(Venue::Live, live_dir.path()).await;
    let refused = step(
        &live,
        &market,
        &store,
        &Gatekeeper::default(),
        &switch(true),
        live_dir.path(),
        now,
        0.0,
    )
    .await;
    assert!(refused.unwrap_err().contains("paper only"));
}

#[tokio::test]
async fn a_retired_program_closes_its_position() {
    let dir = tempfile::tempdir().unwrap();
    let (_mock, path) = desk(Venue::Paper, dir.path()).await;
    let market = Two::with(6);
    let end = market.end() * 1000;
    // Ready for paper on day 100, its simulation "never" fell: any drawdown retires it once
    // it has twenty days of paper.
    let ready_ms = (START + 100 * DAY) * 1000;
    let store = ready(1e-9, ready_ms);
    let open = Gatekeeper::default();
    let first = step(
        &path,
        &market,
        &store,
        &open,
        &switch(true),
        dir.path(),
        (START + 115 * DAY) * 1000,
        0.0,
    )
    .await
    .unwrap();
    assert!(
        first.iter().any(|a| a["symbol"] == "AAPL" && a["order"]["sent"].is_string()),
        "{first:?}"
    );
    let second =
        step(&path, &market, &store, &open, &switch(true), dir.path(), end, 0.0).await.unwrap();
    assert!(second.iter().any(|a| a["retired"].is_string()), "{second:?}");
    let sold = second.iter().find(|a| a["symbol"] == "AAPL").unwrap();
    assert_eq!(sold["target"], 0.0, "{second:?}");
    assert!(sold["order"]["sent"].is_string(), "the retirement closes the position: {second:?}");
    let rows = store.gates("pnf-trend", 1).unwrap();
    assert!(rows.iter().any(|r| r.gate == Gate::Paper && r.outcome == Outcome::Failed));
}
