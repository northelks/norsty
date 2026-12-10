//! The event-sourced emulator: fills, brackets, corporate actions, replay, invariants.

use std::collections::BTreeMap;
use std::sync::Arc;

use norsty_core::clock::SimClock;
use norsty_emu::book::Status;
use norsty_emu::ledger::market;
use norsty_emu::{Book, Ledger, Quote, Side};
use proptest::prelude::*;

const V: &str = "alpaca_live_emu";
// 2026-11-18 10:00 New York (a Wednesday).
const T0: i64 = 1_795_532_400;

fn setup() -> (Ledger, SimClock, tempfile::TempDir) {
    let d = tempfile::tempdir().unwrap();
    let clock = SimClock::at(T0);
    let mut l = Ledger::open(&d.path().join("events.db"), Arc::new(clock.clone())).unwrap();
    l.rules.max_participation = 1.0;
    (l, clock, d)
}

fn quote(clock: &SimClock, px: f64) -> BTreeMap<String, Quote> {
    clock.advance_ms(1000);
    BTreeMap::from([(
        "AAPL".to_string(),
        Quote {
            bid: px - 0.01,
            ask: px + 0.01,
            last: px,
            t_ms: clock.now_ms_pub(),
            volume: None,
            range: None,
            ..Default::default()
        },
    )])
}

trait NowPub {
    fn now_ms_pub(&self) -> i64;
}
impl NowPub for SimClock {
    fn now_ms_pub(&self) -> i64 {
        norsty_core::Clock::now_ms(self)
    }
}

#[test]
fn bracket_fills_and_the_other_side_cancels() {
    let (mut l, clock, _d) = setup();
    let mut spec = market(V, "aapl", Side::Buy, 10.0, "test");
    spec.take_profit = Some(110.0);
    spec.stop_loss = Some(95.0);
    let o = l.submit(spec, Some(100.0)).unwrap();
    assert_eq!(o.spec.symbol, "AAPL");
    let fills = l.tick(&quote(&clock, 100.0)).unwrap();
    assert_eq!(fills.len(), 1);
    let b = l.book();
    assert_eq!(b.position_qty(V, "AAPL"), 10.0);
    assert_eq!(b.guards(V, "AAPL"), (Some(110.0), Some(95.0)));
    // The stop is hit: the take profit is canceled.
    l.tick(&quote(&clock, 94.0)).unwrap();
    let b = l.book();
    assert_eq!(b.position_qty(V, "AAPL"), 0.0);
    assert_eq!(b.open_orders(V).count(), 0);
    let tp = b.orders.values().find(|o| o.spec.role == norsty_emu::Role::Tp).unwrap();
    assert_eq!(tp.status, Status::Canceled);
    // Lost about 6 a share plus costs and slippage.
    assert!(b.cash(V) < 100_000.0 - 60.0 && b.cash(V) > 100_000.0 - 70.0, "{}", b.cash(V));
}

#[test]
fn an_empty_side_of_the_quote_neither_fills_at_zero_nor_hits_a_stop() {
    let (mut l, clock, _d) = setup();
    let mut spec = market(V, "AAPL", Side::Buy, 10.0, "test");
    spec.stop_loss = Some(95.0);
    l.submit(spec, Some(100.0)).unwrap();
    l.tick(&quote(&clock, 100.0)).unwrap();
    clock.advance_ms(1000);
    let no_bid = Quote {
        bid: 0.0,
        ask: 100.01,
        last: 100.0,
        t_ms: clock.now_ms_pub(),
        ..Default::default()
    };
    l.tick(&BTreeMap::from([("AAPL".to_string(), no_bid)])).unwrap();
    assert_eq!(l.book().position_qty(V, "AAPL"), 10.0, "the stop at 95 is not hit");
    l.submit(market(V, "AAPL", Side::Buy, 1.0, "test"), Some(100.0)).unwrap();
    clock.advance_ms(1000);
    let no_ask =
        Quote { bid: 99.99, ask: 0.0, last: 100.0, t_ms: clock.now_ms_pub(), ..Default::default() };
    l.tick(&BTreeMap::from([("AAPL".to_string(), no_ask)])).unwrap();
    let last = l.book().orders.values().last().unwrap();
    assert!(last.fill_price().is_some_and(|p| p >= 100.0), "{:?}", last.fill_price());
}

#[test]
fn replay_any_moment_and_reopen() {
    let (mut l, clock, d) = setup();
    l.submit(market(V, "AAPL", Side::Buy, 5.0, "t"), Some(100.0)).unwrap();
    l.tick(&quote(&clock, 100.0)).unwrap();
    let mid = clock.now_ms_pub();
    clock.advance_ms(1000);
    l.split("AAPL", 4.0).unwrap();
    l.dividend("AAPL", 0.25).unwrap();
    assert_eq!(l.book().position_qty(V, "AAPL"), 20.0);
    assert_eq!(
        l.history(100).unwrap().last().unwrap().kind,
        norsty_emu::EventKind::Dividend {
            venue: V.into(),
            symbol: "AAPL".into(),
            per_share: 0.25,
            qty: 20.0,
            amount: "5.00".parse().unwrap(),
        }
    );
    // The past: before the split the position was 5 shares.
    assert_eq!(l.replay(mid).unwrap().position_qty(V, "AAPL"), 5.0);
    let now = l.book().clone();
    drop(l);
    let again = Ledger::open(&d.path().join("events.db"), Arc::new(clock)).unwrap();
    assert_eq!(again.book(), &now);
    assert_eq!(again.story(V, "AAPL").unwrap().len(), 4);
}

#[test]
fn rules_refuse() {
    let (mut l, clock, _d) = setup();
    assert!(l.submit(market("alpaca_live", "AAPL", Side::Buy, 1.0, "t"), Some(1.0)).is_err());
    assert!(l.submit(market(V, "AAPL", Side::Buy, 0.0, "t"), Some(1.0)).is_err());
    // 4x of 100k is the most.
    assert!(l.submit(market(V, "AAPL", Side::Buy, 5000.0, "t"), Some(100.0)).is_err());
    let o = l.submit(market(V, "AAPL", Side::Buy, 3000.0, "t"), Some(100.0)).unwrap();
    // A day order placed at 10:00 expires at 16:00.
    clock.set(T0 + 7 * 3600);
    l.tick(&BTreeMap::new()).unwrap();
    assert_eq!(l.book().orders[&o.id].status, Status::Expired);
}

#[test]
fn a_quote_from_before_the_order_does_not_fill() {
    let (mut l, clock, _d) = setup();
    let q = quote(&clock, 100.0);
    clock.advance_ms(1000);
    l.submit(market(V, "AAPL", Side::Buy, 1.0, "t"), Some(100.0)).unwrap();
    assert!(l.tick(&q).unwrap().is_empty());
}

proptest! {
    // Each append is an fsync'd transaction: a few dozen cases are plenty.
    #![proptest_config(ProptestConfig::with_cases(24))]

    /// Equity = cash + positions at the marks, and the book from the log equals the book
    /// kept as it went, after any sequence of orders and prices.
    #[test]
    fn equity_is_cash_plus_positions(steps in prop::collection::vec((any::<bool>(), 1u32..50, 50.0f64..150.0), 1..30)) {
        let (mut l, clock, _d) = setup();
        let mut last = 100.0;
        for (buy, qty, px) in steps {
            let side = if buy { Side::Buy } else { Side::Sell };
            let _ = l.submit(market(V, "AAPL", side, f64::from(qty), "p"), Some(px));
            l.tick(&quote(&clock, px)).unwrap();
            last = px;
        }
        let b = l.book();
        let marks = BTreeMap::from([("AAPL".to_string(), last)]);
        let held: f64 = b.open_positions(V).map(|p| p.qty * last).sum();
        prop_assert!((b.equity(V, &marks) - (b.cash(V) + held)).abs() < 0.011);
        let replayed = Book::replay(&l.history(usize::MAX).unwrap());
        prop_assert_eq!(&replayed, b);
    }
}
