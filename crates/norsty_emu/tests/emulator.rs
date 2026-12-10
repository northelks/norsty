//! The emulated accounts as the app reads them: fills, partial fills, brackets, closes at a limit,
//! the account rules and limits, splits and dividends, the story, balances.

use std::collections::BTreeMap;
use std::sync::Arc;

use norsty_core::clock::SimClock;
use norsty_emu::emulator::{Actions, Emulator, NoActions, OrderIn, closing_limit};
use norsty_emu::{Ledger, Quote, Side};
use serde_json::{Map, Value, json};

const V: &str = "alpaca_live_emu";

/// New York time on a day of November 2026 (the 17th is a Tuesday).
fn ts(h: i8, m: i8, day: i8) -> i64 {
    norsty_core::time::ny_at(jiff::civil::date(2026, 11, day), h, m)
}

fn q(bid: f64, ask: f64, t: i64) -> Quote {
    Quote { bid, ask, last: (bid + ask) / 2.0, t_ms: t * 1000, ..Default::default() }
}

struct Setup {
    emu: Emulator,
    clock: SimClock,
    dir: tempfile::TempDir,
}

fn setup_with(actions: Arc<dyn Actions>) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let clock = SimClock::at(ts(10, 0, 17));
    let led = Ledger::open(&dir.path().join("events.db"), Arc::new(clock.clone())).unwrap();
    let emu = Emulator::new(led, dir.path(), actions);
    Setup { emu, clock, dir }
}

fn setup() -> Setup {
    setup_with(Arc::new(NoActions))
}

impl Setup {
    fn at(&self, h: i8, m: i8, day: i8) {
        self.clock.set(ts(h, m, day));
    }

    fn submit(&mut self, o: OrderIn) -> Result<Value, String> {
        self.emu.submit(V, o).map_err(|e| e.to_string())
    }

    fn buy(&mut self, sym: &str, qty: f64) -> Value {
        self.submit(OrderIn::market(sym, "buy", qty, "user")).unwrap()
    }

    fn tick(&mut self, sym: &str, quote: Quote) -> usize {
        let now = self.clock_ms();
        self.emu.tick(&BTreeMap::from([(sym.to_string(), quote)]), now, None, &[]).unwrap().len()
    }

    fn clock_ms(&self) -> i64 {
        use norsty_core::clock::Clock;
        self.clock.now_ms()
    }

    fn order(&self, v: &Value) -> Value {
        self.emu.order(v["id"].as_str().unwrap()).unwrap()
    }

    fn account(&mut self, v: Value) {
        let m: Map<String, Value> = serde_json::from_value(v).unwrap();
        self.emu.set_account(V, m).unwrap();
    }
}

fn limit(sym: &str, side: &str, qty: f64, px: f64) -> OrderIn {
    let mut o = OrderIn::market(sym, side, qty, "user");
    o.kind = "limit".into();
    o.limit_price = Some(px);
    o
}

#[test]
fn market_buy_fills_at_the_ask_with_slippage() {
    let mut s = setup();
    let o = s.buy("AAPL", 10.0);
    assert_eq!(o["status"], "new");
    assert_eq!(o["created_by"], "user");
    assert_eq!(o["managed_by"], "user");
    s.at(10, 1, 17);
    assert_eq!(s.tick("AAPL", q(99.9, 100.0, ts(10, 1, 17))), 1);
    let f = s.order(&o);
    assert_eq!(f["status"], "filled");
    // One basis point and a tenth of the spread's share.
    let px = f["fill_price"].as_f64().unwrap();
    assert!((100.0..100.03).contains(&px), "{px}");
    assert_eq!(s.emu.position_qty(V, "AAPL"), 10.0);
    assert_eq!(f["costs"]["fill"]["source"], "alpaca");
    assert!(f["costs"]["fill"]["latency_ms"].as_i64().unwrap() >= 300);
}

#[test]
fn cash_and_close_at_a_limit_near_the_market() {
    let mut s = setup();
    s.buy("AAPL", 10.0);
    s.at(10, 1, 17);
    s.tick("AAPL", q(100.0, 100.0, ts(10, 1, 17)));
    let cash = s.emu.cash(V);
    assert!((cash - (100_000.0 - 10.0 * 100.01 - 0.01)).abs() < 0.006, "{cash}");
    s.at(10, 2, 17);
    let c = s.emu.close(V, "AAPL", "user", Some(&q(120.0, 120.1, ts(10, 2, 17)))).unwrap();
    // Five basis points under the bid, down to the cent: never a market order.
    assert_eq!((c["type"].as_str(), c["limit_price"].as_f64()), (Some("limit"), Some(119.94)));
    assert_eq!(c["role"], "exit");
    s.at(10, 3, 17);
    s.tick("AAPL", q(121.0, 121.0, ts(10, 3, 17)));
    assert!(s.emu.positions(V, &BTreeMap::new()).is_empty());
    assert!(s.emu.cash(V) > 100_000.0);
    let e = s.emu.close(V, "AAPL", "user", None).unwrap_err().to_string();
    assert!(e.contains("no AAPL position"), "{e}");
    let quote = q(50.0, 50.02, 0);
    assert_eq!(closing_limit(Side::Buy, Some(&quote)), Some(50.05));
    assert_eq!(closing_limit(Side::Sell, None), None);
}

#[test]
fn partial_fills_are_child_rows() {
    let mut s = setup();
    let o = s.buy("AMD", 300.0);
    s.at(10, 1, 17);
    let one = Quote { volume: Some(1000.0), ..q(99.9, 100.0, ts(10, 1, 17)) };
    s.tick("AMD", one);
    assert_eq!(s.order(&o)["status"], "partially_filled");
    assert_eq!(s.order(&o)["qty"], 200.0);
    assert_eq!(s.emu.position_qty(V, "AMD"), 100.0);
    let all = s.emu.orders(Some(V), "all", 10);
    assert_eq!(all.len(), 2);
    let kid = all.iter().find(|r| r["status"] == "filled").unwrap();
    assert_eq!((kid["qty"].as_f64(), kid["parent_id"].as_str()), (Some(100.0), o["id"].as_str()));
    s.at(10, 2, 17);
    s.tick("AMD", Quote { volume: Some(5000.0), ..q(99.9, 100.0, ts(10, 2, 17)) });
    assert_eq!(s.order(&o)["status"], "filled");
    assert_eq!(s.emu.position_qty(V, "AMD"), 300.0);
    assert_eq!(s.emu.history(Some(V), 10).len(), 2);
    let story = s.emu.story(V, "amd").unwrap();
    let kinds: Vec<&str> = story.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["placed", "partial", "filled"]);
    assert!(story[1]["text"].as_str().unwrap().starts_with("buy 100 of 300 filled at"));
    assert!(story[1]["text"].as_str().unwrap().contains("10.0% of the minute's volume"));
}

#[test]
fn a_bracket_is_one_cancels_the_other() {
    let mut s = setup();
    let mut o = OrderIn::market("NVDA", "buy", 5.0, "agent:t");
    o.take_profit = Some(110.0);
    o.stop_loss = Some(95.0);
    s.submit(o).unwrap();
    s.at(10, 1, 17);
    s.tick("NVDA", q(100.0, 100.0, ts(10, 1, 17)));
    let p = &s.emu.positions(V, &BTreeMap::new())[0];
    assert_eq!((p["take_profit"].as_f64(), p["stop_loss"].as_f64()), (Some(110.0), Some(95.0)));
    assert_eq!(p["created_by"], "agent:t");
    s.at(10, 2, 17);
    s.tick("NVDA", q(111.0, 111.1, ts(10, 2, 17)));
    assert!(s.emu.positions(V, &BTreeMap::new()).is_empty());
    assert!(s.emu.orders(Some(V), "open", 10).is_empty());
    let story = s.emu.story(V, "NVDA").unwrap();
    assert!(story.iter().any(|e| e["text"] == "the other side of the bracket filled"));
    assert!(story.iter().any(|e| e["text"].as_str().unwrap().starts_with("stop loss: sell 5")));
}

#[test]
fn venues_and_assets() {
    let mut s = setup();
    let e = s.emu.submit("alpaca_live", OrderIn::market("AAPL", "buy", 1.0, "u")).unwrap_err();
    assert!(e.to_string().contains("not an emulated account"));
    let e = s.submit(OrderIn::market("EURUSD", "buy", 1000.0, "u")).unwrap_err();
    assert!(e.contains("currency pairs are not traded"));
    let mut x = limit("AAPL", "buy", 1.0, 100.0);
    x.extended = true;
    x.tif = "gtc".into();
    assert!(s.submit(x).unwrap_err().contains("limit DAY"));
}

#[test]
fn shorts_need_2000_and_a_margin_account() {
    let mut s = setup();
    s.account(json!({"cash": 1500}));
    assert!(s.submit(OrderIn::market("AAPL", "sell", 1.0, "u")).unwrap_err().contains("$2,000"));
    s.account(json!({"cash": 50000, "type": "cash"}));
    let e = s.submit(OrderIn::market("AAPL", "sell", 1.0, "u")).unwrap_err();
    assert!(e.contains("cash account cannot sell short"));
}

#[test]
fn a_hard_to_borrow_stock_is_not_shorted() {
    let mut s = setup();
    std::fs::create_dir_all(s.dir.path().join("emu")).unwrap();
    std::fs::write(s.dir.path().join("emu/borrow.json"), r#"{"at": 1, "etb": ["AAPL"]}"#).unwrap();
    let e = s.submit(OrderIn::market("GME", "sell", 10.0, "u")).unwrap_err();
    assert!(e.contains("GME is not easy to borrow"));
    s.submit(OrderIn::market("AAPL", "sell", 10.0, "u")).unwrap();
}

#[test]
fn a_cash_account_spends_settled_cash_only() {
    let mut s = setup();
    s.account(json!({"cash": 10000, "type": "cash"}));
    s.buy("AAPL", 90.0);
    s.at(10, 1, 17);
    s.tick("AAPL", q(100.0, 100.0, ts(10, 1, 17)));
    s.at(10, 2, 17);
    s.submit(OrderIn::market("AAPL", "sell", 90.0, "u")).unwrap();
    s.at(10, 3, 17);
    s.tick("AAPL", q(100.0, 100.0, ts(10, 3, 17)));
    s.at(10, 4, 17);
    assert!(s.submit(limit("MSFT", "buy", 20.0, 100.0)).unwrap_err().contains("settled cash"));
    s.at(10, 0, 18);
    s.submit(limit("MSFT", "buy", 20.0, 100.0)).unwrap();
}

#[test]
fn buying_power_is_4x_from_2000_else_1x() {
    let mut s = setup();
    s.account(json!({"cash": 3000}));
    assert_eq!(s.emu.buying_power(V), 12_000.0);
    s.submit(limit("AAPL", "buy", 100.0, 100.0)).unwrap();
    assert!(s.submit(limit("MSFT", "buy", 30.0, 100.0)).unwrap_err().contains("buying power"));
    s.submit(limit("MSFT", "buy", 19.0, 100.0)).unwrap();
    let mut s = setup();
    s.account(json!({"cash": 100}));
    assert!(s.submit(limit("AAPL", "buy", 2.0, 100.0)).unwrap_err().contains("1x"));
    s.submit(limit("AAPL", "buy", 0.9, 100.0)).unwrap();
}

#[test]
fn account_limits_stop_entries_not_exits() {
    let mut s = setup();
    s.account(json!({"max_order_usd": 5000, "max_positions": 1, "max_day_loss": 50}));
    let e = s.submit(limit("AAPL", "buy", 100.0, 100.0)).unwrap_err();
    assert_eq!(e, "the order is worth $10,000: the limit is $5,000");
    s.buy("AAPL", 10.0);
    s.at(10, 1, 17);
    s.tick("AAPL", q(100.0, 100.0, ts(10, 1, 17)));
    assert!(
        s.submit(limit("MSFT", "buy", 10.0, 100.0)).unwrap_err().contains("positions are open")
    );
    s.at(10, 3, 17);
    s.emu.close(V, "AAPL", "user", Some(&q(90.0, 90.0, ts(10, 3, 17)))).unwrap();
    s.at(10, 4, 17);
    s.tick("AAPL", q(90.0, 90.0, ts(10, 4, 17)));
    assert!(s.emu.positions(V, &BTreeMap::new()).is_empty());
    assert!(s.emu.day_pl(V) < -50.0);
    s.at(10, 5, 17);
    assert!(s.submit(limit("MSFT", "buy", 10.0, 100.0)).unwrap_err().contains("today's loss"));
    s.at(10, 0, 18);
    s.submit(limit("MSFT", "buy", 10.0, 100.0)).unwrap();
}

struct Split4Div;

impl Actions for Split4Div {
    fn splits(&self, _: &str) -> Vec<(f64, f64)> {
        vec![(ts(0, 0, 18) as f64, 4.0)]
    }
    fn dividends(&self, _: &str) -> Vec<(f64, f64)> {
        vec![(ts(0, 0, 19) as f64, 0.25)]
    }
}

#[test]
fn splits_and_dividends_reach_the_position_and_cash() {
    let mut s = setup_with(Arc::new(Split4Div));
    s.buy("AAPL", 10.0);
    s.at(10, 1, 17);
    s.tick("AAPL", q(400.0, 400.0, ts(10, 1, 17)));
    let before = s.emu.cash(V);
    s.at(12, 0, 19);
    let p = &s.emu.positions(V, &BTreeMap::new())[0];
    assert_eq!(p["qty"], 40.0);
    assert!((p["avg_entry_price"].as_f64().unwrap() - 100.01).abs() < 0.01);
    assert_eq!(s.emu.position_qty(V, "AAPL"), 40.0);
    let d = &s.emu.dividend_list(V)[0];
    assert_eq!((d["shares"].as_f64(), d["amount"].as_f64()), (Some(40.0), Some(10.0)));
    assert_eq!(s.emu.cash(V), before + 10.0);
}

#[test]
fn an_unknown_role_is_refused() {
    let mut s = setup();
    let mut o = OrderIn::market("AAPL", "buy", 1.0, "user");
    o.role = "entyr".into();
    assert!(s.submit(o).unwrap_err().contains("role"));
}

#[test]
fn summaries_and_the_manager() {
    let mut s = setup();
    s.buy("AAPL", 10.0);
    s.at(10, 1, 17);
    s.tick("AAPL", q(100.0, 100.0, ts(10, 1, 17)));
    s.emu.set_manager(V, "aapl", "agent:bob").unwrap();
    let marks = BTreeMap::from([("AAPL".to_string(), 110.0)]);
    let p = &s.emu.positions(V, &marks)[0];
    assert_eq!(p["managed_by"], "agent:bob");
    assert_eq!(p["market_value"], 1100.0);
    let sum = s.emu.summary(V, &marks);
    assert_eq!((sum["fills"].as_u64(), sum["positions"].as_u64()), (Some(1), Some(1)));
    assert!((sum["pl"].as_f64().unwrap() - 99.89).abs() < 0.02, "{sum}");
    let b = s.emu.balance(V, &marks, &|_| Some(105.0));
    assert_eq!(b["day_pl"], 50.0);
    assert_eq!(b["name"], "Alpaca live · emulated");
    // The balance and the rules read one buying power (margin: 4x the equity).
    assert_eq!(b["buying_power"].as_f64(), Some(s.emu.buying_power(V)));
    let a = s.emu.account_view(V);
    assert_eq!((a["type"].as_str(), a["cash"].as_f64()), (Some("margin"), Some(100_000.0)));
    s.emu.set_start_cash(V, 50_000.0).unwrap();
    assert_eq!(s.emu.summary(V, &marks)["start_cash"], 50_000.0);
    let story = s.emu.story(V, "AAPL").unwrap();
    assert_eq!(story.last().unwrap()["text"], "managed by agent:bob");
}
