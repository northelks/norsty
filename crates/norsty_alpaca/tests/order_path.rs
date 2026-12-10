//! The order path against the mocked Alpaca API (the order-path exception to
//! no-tests-for-now): limits, the halt, the typed confirmation, idempotence after a lost
//! answer and a restart, reconciliation, stops and trailing, the clock, two accounts.
//! Nothing here reaches a real paper or live account.

use norsty_alpaca::mock::MockAlpaca;
use norsty_alpaca::trading::{AlpacaTrading, Auth};
use norsty_orders::invariants;
use norsty_orders::path::{Intent, halt_file};
use norsty_orders::{
    AccountConf, Broker, Limits, OrderPath, OrderRequest, Placed, Refusal, Side, Venue,
};

fn limits() -> Limits {
    Limits {
        max_order_value: 5_000.0,
        max_position_value: 8_000.0,
        max_daily_loss: 300.0,
        max_orders_per_minute: 10,
        allowed_symbols: vec!["AAPL".into(), "MSFT".into()],
    }
}

struct Desk {
    mock: MockAlpaca,
    path: OrderPath<AlpacaTrading>,
    _dir: tempfile::TempDir,
}

async fn desk_with(name: &str, venue: Venue, l: Limits) -> Desk {
    let dir = tempfile::tempdir().unwrap();
    let mock = MockAlpaca::start().await.unwrap();
    mock.set_price("AAPL", 100.0);
    mock.set_price("MSFT", 400.0);
    let path = open(&mock, dir.path(), name, venue, l);
    Desk { mock, path, _dir: dir }
}

async fn desk() -> Desk {
    desk_with("main", Venue::Emu, limits()).await
}

fn open(
    mock: &MockAlpaca,
    data: &std::path::Path,
    name: &str,
    venue: Venue,
    l: Limits,
) -> OrderPath<AlpacaTrading> {
    OrderPath::new(
        AccountConf::new(data, name, venue, l),
        AlpacaTrading::new(&mock.url, Auth::None),
    )
    .unwrap()
}

/// A fresh path over the same account folder and broker (a restart of the daemon).
fn restart(d: &Desk) -> OrderPath<AlpacaTrading> {
    OrderPath::new(d.path.account.clone(), AlpacaTrading::new(&d.mock.url, Auth::None)).unwrap()
}

fn buy(key: &str, qty: f64, stop: Option<f64>) -> Intent {
    Intent {
        strategy: "b1".into(),
        key: key.into(),
        symbol: "AAPL".into(),
        side: Side::Buy,
        qty,
        price: 100.0,
        limit_price: None,
        stop_loss: stop,
        take_profit: None,
        trace_id: None,
    }
}

fn sell(key: &str, qty: f64) -> Intent {
    Intent { side: Side::Sell, stop_loss: None, ..buy(key, qty, None) }
}

async fn broken(d: &Desk) -> Vec<String> {
    invariants::check(
        &d.path.journal().entries(),
        &d.mock.all_orders(),
        &d.path.broker().positions().await.unwrap(),
    )
}

fn submits(d: &Desk) -> usize {
    d.mock.state.lock().submits
}

// ---- limits ----

#[tokio::test]
async fn a_fresh_account_trades_nothing() {
    let d = desk_with("main", Venue::Emu, Limits::default()).await;
    let r = d.path.place(&buy("t1", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Limit(_))), "{r:?}");
    assert_eq!(submits(&d), 0);
}

#[tokio::test]
async fn limits_refuse_before_the_broker() {
    let d = desk().await;
    let mut tsla = buy("s", 1.0, Some(95.0));
    tsla.symbol = "TSLA".into();
    for (it, pnl, what) in [
        (tsla, 0.0, "symbol"),
        (buy("v", 60.0, Some(95.0)), 0.0, "order value"),
        (buy("l", 1.0, Some(95.0)), -300.0, "daily loss"),
        (Intent { qty: f64::NAN, ..buy("n", 1.0, Some(95.0)) }, 0.0, "nonsense"),
    ] {
        let r = d.path.place(&it, pnl).await;
        assert!(matches!(r, Err(Refusal::Limit(_))), "{what}: {r:?}");
    }
    // The position limit counts what is already held.
    d.mock.put_position("AAPL", 45.0, 100.0);
    let r = d.path.place(&buy("p", 40.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Limit(_))), "position: {r:?}");
    assert_eq!(submits(&d), 0);
}

#[tokio::test]
async fn an_opening_order_needs_its_stop() {
    let d = desk().await;
    let r = d.path.place(&buy("t1", 1.0, None), 0.0).await;
    assert!(matches!(r, Err(Refusal::NoStop)), "{r:?}");
    assert_eq!(submits(&d), 0);
}

#[tokio::test]
async fn the_loss_limit_never_blocks_a_reduction() {
    let d = desk().await;
    d.mock.put_position("AAPL", 10.0, 100.0);
    let r = d.path.place(&sell("cut", 10.0), -1_000.0).await.unwrap();
    assert!(matches!(r, Placed::Sent(_)));
    // Closing a short is a reduction too (a buy with no stop, past the loss limit).
    d.mock.put_position("MSFT", -3.0, 400.0);
    let mut cover = buy("cover", 3.0, None);
    cover.symbol = "MSFT".into();
    cover.price = 400.0;
    let r = d.path.place(&cover, -1_000.0).await.unwrap();
    assert!(matches!(r, Placed::Sent(_)));
    // Selling more than is held opens a short: that needs a stop.
    d.mock.put_position("AAPL", 2.0, 100.0);
    let r = d.path.place(&sell("flip", 5.0), 0.0).await;
    assert!(matches!(r, Err(Refusal::NoStop)), "{r:?}");
}

#[tokio::test]
async fn a_full_close_cancels_the_positions_exits_first() {
    let d = desk().await;
    let mut it = buy("t1", 10.0, Some(95.0));
    it.take_profit = Some(110.0);
    d.path.place(&it, 0.0).await.unwrap();
    d.path.place(&sell("out", 10.0), 0.0).await.unwrap();
    assert!(!d.mock.state.lock().positions.contains_key("AAPL"), "sold once, flat");
    let open: Vec<_> =
        d.mock.all_orders().into_iter().flat_map(|o| o.legs).filter(|l| l.open()).collect();
    assert!(open.is_empty(), "the stop and the target are cancelled: {open:?}");
}

#[tokio::test]
async fn orders_a_minute_survive_a_restart() {
    let d = desk_with("main", Venue::Emu, Limits { max_orders_per_minute: 2, ..limits() }).await;
    d.path.place(&buy("a", 1.0, Some(95.0)), 0.0).await.unwrap();
    d.path.place(&buy("b", 1.0, Some(95.0)), 0.0).await.unwrap();
    let r = d.path.place(&buy("c", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Limit(_))), "{r:?}");
    let again = restart(&d);
    let r = again.place(&buy("c", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Limit(_))), "after a restart: {r:?}");
    assert_eq!(submits(&d), 2);
}

// ---- stops at the broker ----

#[tokio::test]
async fn entries_go_with_their_stop() {
    let d = desk().await;
    let mut it = buy("t1", 10.0, Some(95.0));
    it.take_profit = Some(110.0);
    let Placed::Sent(o) = d.path.place(&it, 0.0).await.unwrap() else { panic!() };
    assert_eq!(o.class, "bracket");
    assert!(o.legs.iter().any(|l| l.kind == "stop" && l.stop_price == Some(95.0)));
    // Only a stop: OTO.
    let Placed::Sent(o) = d.path.place(&buy("t2", 5.0, Some(94.0)), 0.0).await.unwrap() else {
        panic!()
    };
    assert_eq!(o.class, "oto");
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
}

#[tokio::test]
async fn trailing_moves_only_in_the_positions_favour() {
    let d = desk().await;
    d.path.place(&buy("t1", 10.0, Some(95.0)), 0.0).await.unwrap();
    assert!(d.path.trail("AAPL", 97.0).await.unwrap());
    assert!(!d.path.trail("AAPL", 96.0).await.unwrap(), "a long's stop never moves down");
    let stops: Vec<_> = d
        .mock
        .all_orders()
        .into_iter()
        .flat_map(|o| o.legs)
        .filter(|l| l.kind == "stop" && l.open())
        .collect();
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].stop_price, Some(97.0));
    assert!(matches!(d.path.trail("MSFT", 390.0).await, Err(Refusal::Other(_))));
    assert!(broken(&d).await.is_empty());
}

#[tokio::test]
async fn a_short_trails_down() {
    let d = desk().await;
    let mut it = sell("s1", 5.0);
    it.stop_loss = Some(105.0);
    d.path.place(&it, 0.0).await.unwrap();
    assert!(!d.path.trail("AAPL", 106.0).await.unwrap());
    assert!(d.path.trail("AAPL", 103.0).await.unwrap());
}

#[tokio::test]
async fn a_bare_position_is_found_and_protected() {
    let d = desk().await;
    d.mock.put_position("MSFT", 4.0, 400.0);
    assert!(!broken(&d).await.is_empty(), "the invariant sees a position without a stop");
    let r = d.path.reconcile().await.unwrap();
    assert_eq!(r.unprotected, vec!["MSFT".to_string()]);
    let p = d.path.broker().positions().await.unwrap().remove(0);
    let o = d.path.protect(&p, 380.0).await.unwrap();
    assert_eq!(o.kind, "stop");
    // Protecting twice sends nothing new.
    let n = submits(&d);
    d.path.protect(&p, 380.0).await.unwrap();
    assert_eq!(submits(&d), n);
    assert!(d.path.reconcile().await.unwrap().unprotected.is_empty());
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
}

#[tokio::test]
async fn a_trailing_stop_protects_a_position() {
    let d = desk().await;
    d.mock.put_position("MSFT", 4.0, 400.0);
    let mut trailing = OrderRequest::market("nrs-trailing", "MSFT", Side::Sell, 4.0);
    trailing.trail_percent = Some(5.0);
    d.path.broker().submit(&trailing).await.unwrap();
    assert!(d.path.reconcile().await.unwrap().unprotected.is_empty());
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
}

// ---- the halt ----

#[tokio::test]
async fn the_halt_stops_entries_and_keeps_stops() {
    let d = desk().await;
    d.path.place(&buy("filled", 10.0, Some(95.0)), 0.0).await.unwrap();
    let mut waiting = buy("waiting", 5.0, Some(90.0));
    waiting.limit_price = Some(92.0);
    let Placed::Sent(w) = d.path.place(&waiting, 0.0).await.unwrap() else { panic!() };
    let cancelled = d.path.halt("drawdown").await.unwrap();
    assert_eq!(cancelled, vec![w.id.clone()], "only the unfilled entry is cancelled");
    let n = submits(&d);
    let r = d.path.place(&buy("after", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Halted(..))), "{r:?}");
    assert_eq!(submits(&d), n);
    // The filled position keeps its stop.
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
    // Resuming needs the exact words.
    assert!(d.path.resume("resume").is_err());
    assert!(d.path.halted().is_some());
    d.path.resume("RESUME main").unwrap();
    assert!(d.path.halted().is_none());
    d.path.place(&buy("after", 1.0, Some(95.0)), 0.0).await.unwrap();
    assert!(broken(&d).await.is_empty());
}

#[tokio::test]
async fn one_order_the_broker_cannot_cancel_does_not_stop_the_halt() {
    let d = desk().await;
    let mut first = buy("first", 5.0, Some(90.0));
    first.limit_price = Some(92.0);
    let Placed::Sent(f) = d.path.place(&first, 0.0).await.unwrap() else { panic!() };
    let mut second = buy("second", 5.0, Some(90.0));
    second.limit_price = Some(91.0);
    let Placed::Sent(s) = d.path.place(&second, 0.0).await.unwrap() else { panic!() };
    d.mock.state.lock().refuse_cancel.push(f.id.clone());
    let r = d.path.halt("drawdown").await;
    assert!(matches!(&r, Err(Refusal::Other(why)) if why.contains(&f.id)), "{r:?}");
    let open: Vec<String> =
        d.path.broker().open_orders().await.unwrap().into_iter().map(|o| o.id).collect();
    assert!(!open.contains(&s.id), "the second entry is cancelled: {open:?}");
    assert!(d.path.halted().is_some());
}

#[tokio::test]
async fn a_halt_written_with_the_daemon_down_holds() {
    let d = desk().await;
    halt_file(&d.path.account, "norsty halt").unwrap();
    let again = restart(&d);
    let r = again.place(&buy("t1", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Halted(_, ref why)) if why == "norsty halt"), "{r:?}");
    assert_eq!(submits(&d), 0);
}

// ---- idempotence ----

#[tokio::test]
async fn a_lost_answer_never_sends_twice() {
    let d = desk().await;
    d.mock.state.lock().lose_next_answer = true;
    let r = d.path.place(&buy("t1", 10.0, Some(95.0)), 0.0).await.unwrap();
    assert!(matches!(r, Placed::Existing(_)), "found by its client id: {r:?}");
    // A retry of the same intent, and the same intent after a restart.
    let r = d.path.place(&buy("t1", 10.0, Some(95.0)), 0.0).await.unwrap();
    assert!(matches!(r, Placed::Existing(_)));
    let r = restart(&d).place(&buy("t1", 10.0, Some(95.0)), 0.0).await.unwrap();
    assert!(matches!(r, Placed::Existing(_)));
    assert_eq!(submits(&d), 1);
    assert_eq!(d.mock.state.lock().positions["AAPL"].0, 10.0);
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
}

#[tokio::test]
async fn a_broker_that_is_down_refuses_and_reconciles_to_lost() {
    let d = desk().await;
    d.mock.state.lock().down = true;
    let r = d.path.place(&buy("t1", 1.0, Some(95.0)), 0.0).await;
    assert!(matches!(r, Err(Refusal::Broker(_))), "{r:?}");
    d.mock.state.lock().down = false;
    // The intent was written before the send; the broker never got it: lost, not resent.
    // (`place` failed at its first lookup, before writing; write the intent by hand.)
    let d2 = desk().await;
    let it = buy("t2", 1.0, Some(95.0));
    let cid = norsty_orders::ids::client_id("main", &it.strategy, &it.key);
    d2.path
        .journal()
        .write(
            "intent",
            0,
            serde_json::json!({"client_id": cid, "key": it.key, "strategy": it.strategy}),
        )
        .unwrap();
    let r = restart(&d2).reconcile().await.unwrap();
    assert_eq!(r.lost, vec![cid.clone()]);
    assert_eq!(submits(&d2), 0, "reconciliation never sends an entry");
}

// ---- reconciliation ----

#[tokio::test]
async fn reconciliation_after_a_crash_between_intent_and_answer() {
    let d = desk().await;
    // A crash after the send: the broker has the order, the journal only the intent.
    let it = buy("t1", 3.0, Some(95.0));
    let cid = norsty_orders::ids::client_id("main", &it.strategy, &it.key);
    d.path
        .journal()
        .write(
            "intent",
            0,
            serde_json::json!({"client_id": cid, "key": it.key, "strategy": it.strategy}),
        )
        .unwrap();
    let req = OrderRequest {
        client_id: cid.clone(),
        symbol: "AAPL".into(),
        side: Side::Buy,
        qty: 3.0,
        limit_price: None,
        stop_price: None,
        stop_loss: Some(95.0),
        take_profit: Some(110.0),
        trail_percent: None,
        class: None,
        time_in_force: None,
    };
    d.path.broker().submit(&req).await.unwrap();
    // Someone else's order, and one of ours the journal never saw.
    let mut foreign = req.clone();
    foreign.client_id = "by-hand-1".into();
    foreign.symbol = "MSFT".into();
    foreign.limit_price = Some(300.0);
    foreign.take_profit = None;
    let f = d.path.broker().submit(&foreign).await.unwrap();
    let mut stray = foreign.clone();
    stray.client_id = norsty_orders::ids::client_id("main", "b1", "stray");
    let s = d.path.broker().submit(&stray).await.unwrap();

    let again = restart(&d);
    let r = again.reconcile().await.unwrap();
    assert_eq!(r.recovered, vec![cid.clone()]);
    assert!(r.lost.is_empty());
    assert_eq!(r.adopted, vec![s.client_id.clone()]);
    assert_eq!(r.foreign, vec![f.id.clone()], "a bracket's legs are not foreign");
    assert!(r.unprotected.is_empty());
    // A second pass finds nothing new and the intent is never resent.
    let r = again.reconcile().await.unwrap();
    assert!(r.recovered.is_empty() && r.adopted.is_empty());
    let n = submits(&d);
    assert!(matches!(again.place(&it, 0.0).await.unwrap(), Placed::Existing(_)));
    assert_eq!(submits(&d), n);
    assert!(broken(&d).await.is_empty(), "{:?}", broken(&d).await);
}

// ---- live: the confirmation and the clock ----

#[tokio::test]
async fn live_needs_the_typed_confirmation_and_the_clock() {
    let d = desk_with("live1", Venue::Live, limits()).await;
    let it = buy("t1", 1.0, Some(95.0));
    assert!(matches!(d.path.place(&it, 0.0).await, Err(Refusal::NotConfirmed(..))));
    assert!(d.path.confirm_live("b1", "live live1 b1").is_err());
    assert_eq!(d.path.confirmation_text("b1"), "LIVE live1 b1");
    d.path.confirm_live("b1", "LIVE live1 b1").unwrap();
    assert!(matches!(d.path.place(&it, 0.0).await, Err(Refusal::Clock(_))));
    d.mock.state.lock().clock_offset_ms = 5_000;
    assert!(matches!(d.path.check_clock().await, Err(Refusal::Clock(_))));
    assert!(matches!(d.path.place(&it, 0.0).await, Err(Refusal::Clock(_))));
    d.mock.state.lock().clock_offset_ms = 300;
    d.path.check_clock().await.unwrap();
    assert!(matches!(d.path.place(&it, 0.0).await.unwrap(), Placed::Sent(_)));
    // Another version is not covered by this confirmation.
    let other = Intent { strategy: "b2".into(), ..buy("t2", 1.0, Some(95.0)) };
    assert!(matches!(d.path.place(&other, 0.0).await, Err(Refusal::NotConfirmed(..))));
    // The clock check goes stale after an hour.
    let start = norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock);
    let later = restart(&d).with_now(move || start + 2 * 3_600_000);
    assert!(matches!(later.place(&it, 0.0).await, Err(Refusal::Clock(_))));
    assert_eq!(submits(&d), 1);
}

// ---- named accounts ----

#[tokio::test]
async fn two_accounts_have_their_own_halt_and_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mock = MockAlpaca::start().await.unwrap();
    mock.set_price("AAPL", 100.0);
    let a = open(&mock, dir.path(), "a", Venue::Emu, limits());
    let b = open(
        &mock,
        dir.path(),
        "b",
        Venue::Paper,
        Limits { allowed_symbols: vec!["MSFT".into()], ..limits() },
    );
    a.halt("a only").await.unwrap();
    assert!(matches!(a.place(&buy("t1", 1.0, Some(95.0)), 0.0).await, Err(Refusal::Halted(..))));
    let mut m = buy("t1", 1.0, Some(380.0));
    m.symbol = "MSFT".into();
    m.price = 400.0;
    assert!(matches!(b.place(&m, 0.0).await.unwrap(), Placed::Sent(_)));
    // b's limits are its own: AAPL is not allowed there.
    assert!(matches!(b.place(&buy("t2", 1.0, Some(95.0)), 0.0).await, Err(Refusal::Limit(_))));
    assert_ne!(
        norsty_orders::ids::client_id("a", "b1", "t1"),
        norsty_orders::ids::client_id("b", "b1", "t1")
    );
}
