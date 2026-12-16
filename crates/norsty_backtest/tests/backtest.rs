//! The backtest and the event study on synthetic bars.

use norsty_backtest::{Config, Fees, FillAt, Input, Shares, run, study};
use norsty_pnf::adjust::Split;
use norsty_pnf::patterns::{self, Event, Pattern, Rules, Side};
use norsty_pnf::{Bar, Method, ScaleKind, Series, build};
use norsty_strategy::{ChartSpec, Ctx, Strategy};

fn bar(c: f64) -> Bar {
    Bar { open: c, high: c, low: c, close: c }
}

/// Long on basic buys, flat on basic sells, on a 1 x 3 points chart.
struct Follow;

impl Strategy for Follow {
    fn name(&self) -> &str {
        "follow"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Fixed }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        if !matches!(event.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. }) {
            return;
        }
        ctx.target(match event.side {
            Side::Buy => 1.0,
            Side::Sell => 0.0,
        });
    }
}

fn free() -> Config {
    Config {
        cash: 1000.0,
        slippage_bps: 0.0,
        fill_at: FillAt::NextOpen,
        shares: Shares::Fractional,
        fees: Fees::None,
        bars_per_year: 252.0,
        trace: norsty_strategy::Trace::Off,
    }
}

#[test]
fn a_decision_fills_at_the_next_open() {
    // Buy known at bar 3 (16 breaks 15), filled at bar 4's open (18); sell known at bar 6
    // (11 breaks 12), filled at bar 7 (11).
    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 14.0, 11.0, 11.0];
    let bars: Vec<Bar> = closes.map(bar).to_vec();
    let times = vec![0; bars.len()];
    let r = run(Follow, Input { bars: &bars, times: &times, splits: &[] }, &free()).unwrap();
    let fills: Vec<(usize, f64)> = r.fills.iter().map(|f| (f.bar, f.price)).collect();
    assert_eq!(fills, vec![(4, 18.0), (7, 11.0)]);
    assert_eq!(r.trades.len(), 1);
    let t = r.trades[0];
    assert!((t.ret - (11.0 / 18.0 - 1.0)).abs() < 1e-9);
    assert!((r.metrics.total_return - t.ret).abs() < 1e-9);
    assert_eq!(r.equity.len(), bars.len());
}

#[test]
fn fees_and_slippage_cost_money() {
    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 14.0, 11.0, 11.0];
    let bars: Vec<Bar> = closes.map(bar).to_vec();
    let times = vec![1_780_000_000; bars.len()];
    let paid = Config { slippage_bps: 10.0, fees: Fees::Alpaca, ..free() };
    let a = run(Follow, Input { bars: &bars, times: &times, splits: &[] }, &free()).unwrap();
    let b = run(Follow, Input { bars: &bars, times: &times, splits: &[] }, &paid).unwrap();
    assert!(b.metrics.total_return < a.metrics.total_return);
    assert!(b.metrics.fees > 0.0);
}

#[test]
fn a_split_keeps_the_position_and_the_chart() {
    // A long position through a 2-for-1 split: as traded the price halves, but the shares
    // double and the chart, rebuilt on adjusted history, sees no fall and gives no sell.
    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 19.0, 9.6, 9.8, 10.0];
    let bars: Vec<Bar> = closes.map(bar).to_vec();
    let times = vec![0; bars.len()];
    let splits = [Split { bar: 6, ratio: 2.0 }];
    let r = run(Follow, Input { bars: &bars, times: &times, splits: &splits }, &free()).unwrap();
    assert_eq!(r.fills.len(), 1, "no sell from the split");
    let value_before = r.equity[5];
    let value_after = r.equity[6];
    assert!((value_after / value_before - 9.6 * 2.0 / 19.0).abs() < 1e-9);
}

#[test]
fn the_event_study_measures_from_the_known_bar() {
    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 20.0, 22.0];
    let s = Series { close: &closes, high: None, low: None, open: None };
    let chart = build(s, 1.0, 3, Method::Close, ScaleKind::Fixed).unwrap();
    let evs = patterns::find(&chart, &Rules::default());
    let groups = study::events(&evs, &closes, 2, 0.0);
    let (key, outcomes) = groups.iter().next().unwrap();
    assert_eq!((key.pattern.as_str(), key.side.as_str()), ("Double", "Buy"));
    // Known at bar 3 (16), two bars later 20: +25%.
    assert!((outcomes[0].ret - 0.25).abs() < 1e-9);
    let s = study::summarise(outcomes);
    assert_eq!((s.n, s.hit_rate), (1, 1.0));
}

mod honest {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// A run on the first n bars makes exactly the decisions and fills the whole run made
        /// before n: nothing depends on bars that had not closed.
        #[test]
        fn a_prefix_run_agrees(steps in prop::collection::vec(-3i32..=3, 5..120), cut in 1usize..120) {
            let mut p = 50.0f64;
            let closes: Vec<f64> = steps.iter().map(|s| { p = (p + f64::from(*s)).max(5.0); p }).collect();
            let bars: Vec<Bar> = closes.iter().map(|c| bar(*c)).collect();
            let times = vec![0; bars.len()];
            let n = cut.min(bars.len());
            let whole = run(Follow, Input { bars: &bars, times: &times, splits: &[] }, &free()).unwrap();
            let part = run(Follow, Input { bars: &bars[..n], times: &times[..n], splits: &[] }, &free()).unwrap();
            let before: Vec<_> = whole.decisions.iter().filter(|d| d.bar < n).copied().collect();
            prop_assert_eq!(part.decisions, before);
            let fills: Vec<_> = whole.fills.iter().filter(|f| f.bar < n).copied().collect();
            prop_assert_eq!(part.fills, fills);
            prop_assert_eq!(&part.equity[..], &whole.equity[..n]);
        }
    }
}

#[test]
fn the_ledger_only_grows() {
    use norsty_backtest::ledger::{self, Trial};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trials.jsonl");
    assert!(ledger::load(&path).unwrap().is_empty());
    let trial = |params: &str| Trial {
        family: "follow/box".into(),
        symbol: "TEST".into(),
        params: params.into(),
        at: 0,
        bars: 10,
        sharpe: 0.1,
        total_return: 0.0,
        trades: 1,
        world: "history".into(),
        lineage: None,
        identity: None,
        near: None,
    };
    ledger::append(&path, &[trial("box=1")]).unwrap();
    ledger::append(&path, &[trial("box=2")]).unwrap();
    assert_eq!(ledger::load(&path).unwrap().len(), 2);
    // An old line without a world or a lineage still reads, as history.
    std::fs::write(&path, r#"{"family":"f","symbol":"S","params":"","at":0,"bars":1,"sharpe":0.0,"total_return":0.0,"trades":0}"#).unwrap();
    assert_eq!(ledger::load(&path).unwrap()[0].world, "history");
}

#[test]
fn a_line_of_versions_is_one_family() {
    use norsty_backtest::ledger::{Trial, family};
    let t = |family: &str, lineage: Option<&str>| Trial {
        family: family.into(),
        symbol: "S".into(),
        params: String::new(),
        at: 0,
        bars: 1,
        sharpe: 0.0,
        total_return: 0.0,
        trades: 0,
        world: "history".into(),
        lineage: lineage.map(str::to_owned),
        identity: None,
        near: None,
    };
    let trials = [t("v1", None), t("v2", Some("v1")), t("v3", Some("v2")), t("other", None)];
    assert_eq!(family(&trials, "v3").len(), 3);
    assert_eq!(family(&trials, "v1").len(), 3);
    assert_eq!(family(&trials, "other").len(), 1);
}

#[test]
fn the_emulator_agrees_with_the_backtest() {
    use norsty_backtest::emu::{self, Venue};
    use norsty_core::clock::SimClock;
    use norsty_emu::emulator::{Emulator, NoActions};
    use std::sync::Arc;

    // Daily bars from Monday 2026-11-02 on, weekdays only.
    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 14.0, 11.0, 11.0, 13.0, 16.0, 17.0];
    let bars: Vec<Bar> = closes.map(bar).to_vec();
    let mut times = Vec::new();
    let mut day = jiff::civil::date(2026, 11, 2);
    while times.len() < bars.len() {
        if day.weekday().to_monday_one_offset() <= 5 {
            times.push(norsty_core::time::ny_midnight(day));
        }
        day = day.tomorrow().unwrap();
    }
    let dir = tempfile::tempdir().unwrap();
    let clock = SimClock::at(times[0]);
    let ledger =
        norsty_emu::Ledger::open(&dir.path().join("events.db"), Arc::new(clock.clone())).unwrap();
    let mut emulator = Emulator::new(ledger, dir.path(), Arc::new(NoActions));
    let cash = emulator.cash("alpaca_live_emu");
    let input = Input { bars: &bars, times: &times, splits: &[] };
    let config =
        Config { cash, slippage_bps: 0.0, shares: Shares::Whole, fees: Fees::Alpaca, ..free() };
    let backtest = run(Follow, input, &config).unwrap();
    let venue =
        Venue { emulator: &mut emulator, clock: &clock, venue: "alpaca_live_emu", symbol: "TEST" };
    let emulated = emu::run(Follow, input, venue, Shares::Whole).unwrap();
    assert_eq!(emulated.decisions, backtest.decisions);
    let filled = emulated.sent.iter().filter(|s| s.outcome.is_ok()).count();
    assert_eq!(filled, backtest.fills.len(), "{:?}", emulated.sent);
    let (a, b) = (backtest.equity.last().unwrap(), emulated.equity.last().unwrap());
    // The emulator adds its own slippage model on top of the fees; the backtest here has none.
    assert!((a - b).abs() / a < 0.005, "backtest {a}, emulator {b}");
}

#[test]
fn the_emulator_carries_a_position_through_a_split() {
    use norsty_backtest::emu::{self, SplitActions, Venue};
    use norsty_core::clock::SimClock;
    use norsty_emu::emulator::Emulator;
    use std::sync::Arc;

    let closes = [10.0, 15.0, 12.0, 16.0, 18.0, 19.0, 9.6, 9.8, 10.0];
    let bars: Vec<Bar> = closes.map(bar).to_vec();
    let mut times = Vec::new();
    let mut day = jiff::civil::date(2026, 11, 2);
    while times.len() < bars.len() {
        if day.weekday().to_monday_one_offset() <= 5 {
            times.push(norsty_core::time::ny_midnight(day));
        }
        day = day.tomorrow().unwrap();
    }
    let splits = [Split { bar: 6, ratio: 2.0 }];
    let input = Input { bars: &bars, times: &times, splits: &splits };
    let dir = tempfile::tempdir().unwrap();
    let clock = SimClock::at(times[0]);
    let ledger =
        norsty_emu::Ledger::open(&dir.path().join("events.db"), Arc::new(clock.clone())).unwrap();
    let actions = Arc::new(SplitActions::new("TEST", input));
    let mut emulator = Emulator::new(ledger, dir.path(), actions);
    let venue =
        Venue { emulator: &mut emulator, clock: &clock, venue: "alpaca_live_emu", symbol: "TEST" };
    let r = emu::run(Follow, input, venue, Shares::Whole).unwrap();
    assert_eq!(r.sent.len(), 1, "no sell from the split: {:?}", r.sent);
    // The position doubles with the split, so equity moves with the adjusted price only.
    let ratio = r.equity[6] / r.equity[5];
    assert!((ratio - 9.6 * 2.0 / 19.0).abs() < 0.02, "{ratio}");
}
