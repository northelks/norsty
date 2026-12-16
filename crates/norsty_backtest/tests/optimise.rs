//! Chapter 8 on synthetic series.

use norsty_backtest::optimise::{
    Dealing, Direction, Entry, Exit, Fill, Grid, Params, optimise, rolling, simulate,
};
use norsty_pnf::{Method, Series};

fn close_only(closes: &[f64]) -> Series<'_> {
    Series { close: closes, high: None, low: None, open: None }
}

/// A zigzag that climbs: up 10%, down 4%, repeated, then a slide.
fn climb() -> Vec<f64> {
    let mut p = 100.0;
    let mut out = vec![p];
    for _ in 0..8 {
        for _ in 0..10 {
            p *= 1.01;
            out.push(p);
        }
        for _ in 0..4 {
            p *= 0.99;
            out.push(p);
        }
    }
    for _ in 0..30 {
        p *= 0.99;
        out.push(p);
    }
    out
}

fn params(box_pct: f64, stop_pct: Option<f64>) -> Params {
    Params { box_pct, method: Method::Close, reversal: 3, stop_pct }
}

#[test]
fn the_book_grid() {
    let g = Grid::book();
    assert_eq!(g.boxes_pct.len(), 46);
    assert_eq!((g.boxes_pct[0], g.boxes_pct[45]), (0.5, 5.0));
    assert_eq!(g.points().len(), 92);
}

#[test]
fn a_long_trade_from_double_top_to_double_bottom() {
    let closes = climb();
    let dealing = Dealing {
        direction: Direction::Long,
        commission_pct: 0.0,
        fill: Fill::Close,
        entry: Entry::Basic,
    };
    let trades = simulate(close_only(&closes), &params(1.0, None), &dealing).unwrap();
    assert!(!trades.is_empty());
    for t in &trades {
        assert!(t.exit_bar > t.entry_bar);
        assert_eq!(t.exit_by, Exit::Signal);
        assert!((t.net - (closes[t.exit_bar] / closes[t.entry_bar] - 1.0)).abs() < 1e-12);
    }
}

#[test]
fn costs_are_charged_both_ways() {
    let closes = climb();
    let free = Dealing {
        direction: Direction::Long,
        commission_pct: 0.0,
        fill: Fill::Close,
        entry: Entry::Basic,
    };
    let paid = Dealing { commission_pct: 1.5, ..free };
    let a = simulate(close_only(&closes), &params(1.0, None), &free).unwrap();
    let b = simulate(close_only(&closes), &params(1.0, None), &paid).unwrap();
    let expected = (1.0 + a[0].net) * 0.985 / 1.015 - 1.0;
    assert!((b[0].net - expected).abs() < 1e-12);
}

#[test]
fn a_tight_stop_closes_before_the_signal() {
    let closes = climb();
    let dealing = Dealing {
        direction: Direction::Long,
        commission_pct: 0.0,
        fill: Fill::Close,
        entry: Entry::Basic,
    };
    let trades = simulate(close_only(&closes), &params(1.0, Some(2.0)), &dealing).unwrap();
    assert!(trades.iter().any(|t| t.exit_by == Exit::Stop));
}

#[test]
fn an_open_position_is_left_out() {
    // A single rise: a buy and no sell.
    let closes: Vec<f64> = (0..40).map(|i| 100.0 * 1.01f64.powi(i)).collect();
    let mut zig = vec![100.0, 104.0, 100.5];
    zig.extend(closes.iter().map(|c| c * 1.05));
    let trades = simulate(close_only(&zig), &params(1.0, None), &Dealing::book()).unwrap();
    assert!(trades.is_empty());
}

#[test]
fn optimise_ranks_and_rolling_sees_only_its_window() {
    let closes = climb();
    let grid = Grid {
        boxes_pct: vec![0.5, 1.0, 2.0],
        methods: vec![Method::Close],
        reversal: 3,
        stops_pct: vec![None],
    };
    let trials = optimise(close_only(&closes), &grid, &Dealing::book()).unwrap();
    assert_eq!(trials.len(), 3);
    assert!(trials.windows(2).all(|w| w[0].profit_pct >= w[1].profit_pct));
    let windows = rolling(close_only(&closes), &grid, &Dealing::book(), 60, 20).unwrap();
    assert!(!windows.is_empty());
    for w in &windows {
        assert_eq!(w.to - w.from + 1, 60);
        if let Some(best) = &w.best {
            assert!(best.trades.iter().all(|t| t.entry_bar >= w.from && t.exit_bar <= w.to));
        }
    }
}

/// Entries can be narrowed to the trader's pattern: triple tops only take fewer trades than
/// any basic signal, and every one opens on a triple or wider top.
#[test]
fn optimising_for_triple_tops_and_catapults() {
    use norsty_pnf::patterns::{Pattern, Rules, find};
    // A seeded walk that ranges and trends: many basic signals, some triple tops.
    let mut state: u64 = 0x2545_F491_4F6C_DD1D;
    let mut price = 100.0f64;
    let closes: Vec<f64> = (0..3000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            price *= 1.0 + step * 0.04;
            price
        })
        .collect();
    let series = close_only(&closes);
    let p = params(1.0, None);
    let any = Dealing {
        direction: Direction::Long,
        commission_pct: 0.0,
        fill: Fill::Close,
        entry: Entry::Basic,
    };
    let basic = simulate(series, &p, &any).unwrap();
    let triple = simulate(series, &p, &Dealing { entry: Entry::Triple, ..any }).unwrap();
    let catapult = simulate(series, &p, &Dealing { entry: Entry::Catapult, ..any }).unwrap();
    assert!(!basic.is_empty() && !triple.is_empty(), "{} {}", basic.len(), triple.len());
    assert!(triple.len() <= basic.len());
    let chart =
        norsty_pnf::build(series, 1.0, 3, Method::Close, norsty_pnf::ScaleKind::Pct).unwrap();
    let events = find(&chart, &Rules::default());
    for trade in &triple {
        assert!(events.iter().any(|e| e.bar == trade.entry_bar
            && matches!(e.pattern, Pattern::Triple | Pattern::Multiple { .. })));
    }
    for trade in &catapult {
        assert!(events.iter().any(|e| e.bar == trade.entry_bar && e.pattern == Pattern::Catapult));
    }
}

fn free(fill: Fill, direction: Direction) -> Dealing {
    Dealing { direction, commission_pct: 0.0, fill, entry: Entry::Basic }
}

/// The book's middle of the bar is the middle of its high and low; the next open is the
/// following bar's open, and a trade whose exit has no next bar is left out.
#[test]
fn each_fill_deals_at_its_price() {
    let closes = climb();
    let high: Vec<f64> = closes.iter().map(|c| c * 1.02).collect();
    let low: Vec<f64> = closes.iter().map(|c| c * 0.97).collect();
    let open: Vec<f64> = closes.iter().map(|c| c * 1.005).collect();
    let series = Series { close: &closes, high: Some(&high), low: Some(&low), open: Some(&open) };
    let mid = simulate(series, &params(1.0, None), &free(Fill::Mid, Direction::Long)).unwrap();
    assert!(!mid.is_empty());
    for t in &mid {
        let at = |bar: usize| (high[bar] + low[bar]) / 2.0;
        assert!((t.entry - at(t.entry_bar)).abs() < 1e-9 && (t.exit - at(t.exit_bar)).abs() < 1e-9);
        assert!((t.net - (t.exit / t.entry - 1.0)).abs() < 1e-12);
    }
    let next =
        simulate(series, &params(1.0, None), &free(Fill::NextOpen, Direction::Long)).unwrap();
    // A trade's bars are those of its fills (the backtest's), the bar after each signal.
    for t in &next {
        assert!((t.entry - open[t.entry_bar]).abs() < 1e-9);
        assert!((t.exit - open[t.exit_bar]).abs() < 1e-9);
    }
    // Cut the series at the last exit's signal bar: that trade has no next open to deal at.
    if let Some(last) = next.last() {
        let n = last.exit_bar;
        let cut = Series { close: &closes[..n], high: None, low: None, open: Some(&open[..n]) };
        let fewer =
            simulate(cut, &params(1.0, None), &free(Fill::NextOpen, Direction::Long)).unwrap();
        assert_eq!(fewer.len(), next.len() - 1);
    }
}

/// Swings of about 12% each way, rising and falling in turn, for trades both ways.
fn waves() -> Vec<f64> {
    let mut p = 100.0;
    let mut out = vec![p];
    for wave in 0..12 {
        let step = if wave % 2 == 0 { 1.01 } else { 0.99 };
        for _ in 0..12 {
            p *= step;
            out.push(p);
        }
        for _ in 0..4 {
            p /= step;
            out.push(p);
        }
        for _ in 0..8 {
            p *= step;
            out.push(p);
        }
    }
    out
}

/// A short opens on a sell and gains when the price falls; a long never opens on a sell.
#[test]
fn a_short_trades_the_other_way() {
    let closes = waves();
    let shorts =
        simulate(close_only(&closes), &params(1.0, None), &free(Fill::Close, Direction::Short))
            .unwrap();
    let longs =
        simulate(close_only(&closes), &params(1.0, None), &free(Fill::Close, Direction::Long))
            .unwrap();
    assert!(!shorts.is_empty());
    // The account's return: what the short gave back over what it took in.
    for t in &shorts {
        assert!((t.net - (1.0 - closes[t.exit_bar] / closes[t.entry_bar])).abs() < 1e-12);
    }
    let short_entries: Vec<usize> = shorts.iter().map(|t| t.entry_bar).collect();
    assert!(longs.iter().all(|t| !short_entries.contains(&t.entry_bar)));
}

/// A trial's profit compounds its trades.
#[test]
fn a_trials_profit_compounds_its_trades() {
    let closes = waves();
    let grid = Grid {
        boxes_pct: vec![1.0],
        methods: vec![Method::Close],
        reversal: 3,
        stops_pct: vec![None],
    };
    let trial = &optimise(close_only(&closes), &grid, &Dealing::book()).unwrap()[0];
    let compounded = (trial.trades.iter().map(|t| 1.0 + t.net).product::<f64>() - 1.0) * 100.0;
    assert!(trial.trades.len() >= 2);
    assert!((trial.profit_pct - compounded).abs() < 1e-9);
}

/// Windows end every `every` bars from the first full one; their trades are in the whole
/// series' bars.
#[test]
fn rolling_windows_step_and_shift() {
    let closes = climb();
    let grid = Grid {
        boxes_pct: vec![1.0],
        methods: vec![Method::Close],
        reversal: 3,
        stops_pct: vec![None],
    };
    let windows =
        rolling(close_only(&closes), &grid, &free(Fill::Close, Direction::Long), 60, 20).unwrap();
    let n = closes.len();
    assert_eq!(windows.len(), (n - 60) / 20 + 1);
    for (i, w) in windows.iter().enumerate() {
        assert_eq!((w.from, w.to), (i * 20, i * 20 + 59));
        let alone = &closes[w.from..=w.to];
        let own =
            simulate(close_only(alone), &params(1.0, None), &free(Fill::Close, Direction::Long))
                .unwrap();
        let shifted: Vec<(usize, usize)> =
            own.iter().map(|t| (t.entry_bar + w.from, t.exit_bar + w.from)).collect();
        let got: Vec<(usize, usize)> = w.best.as_ref().map_or_else(Vec::new, |b| {
            b.trades.iter().map(|t| (t.entry_bar, t.exit_bar)).collect()
        });
        assert_eq!(got, shifted);
    }
    assert!(rolling(close_only(&closes), &grid, &Dealing::book(), 0, 20).unwrap().is_empty());
    assert!(rolling(close_only(&closes), &grid, &Dealing::book(), 60, 0).unwrap().is_empty());
    assert!(
        rolling(close_only(&closes[..50]), &grid, &Dealing::book(), 60, 20).unwrap().is_empty()
    );
    assert_eq!(
        rolling(close_only(&closes[..60]), &grid, &Dealing::book(), 60, 20).unwrap().len(),
        1
    );
}
