//! Chapter 8 on synthetic series.

use norsty_pnf::optimise::{
    Dealing, Direction, Exit, Fill, Grid, Params, optimise, rolling, simulate,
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
    let dealing = Dealing { direction: Direction::Long, commission_pct: 0.0, fill: Fill::Close };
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
    let free = Dealing { direction: Direction::Long, commission_pct: 0.0, fill: Fill::Close };
    let paid = Dealing { commission_pct: 1.5, ..free };
    let a = simulate(close_only(&closes), &params(1.0, None), &free).unwrap();
    let b = simulate(close_only(&closes), &params(1.0, None), &paid).unwrap();
    let expected = (1.0 + a[0].net) * 0.985 / 1.015 - 1.0;
    assert!((b[0].net - expected).abs() < 1e-12);
}

#[test]
fn a_tight_stop_closes_before_the_signal() {
    let closes = climb();
    let dealing = Dealing { direction: Direction::Long, commission_pct: 0.0, fill: Fill::Close };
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
