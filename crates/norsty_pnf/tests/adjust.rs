//! Splits: the explicit choice of prices.

use norsty_pnf::adjust::{Split, as_known_at, segments};
use norsty_pnf::patterns::{self, Rules, Side};
use norsty_pnf::{Method, ScaleKind, Series, build};

fn sells(prices: &[f64], scale: ScaleKind, box_size: f64) -> usize {
    let s = Series { close: prices, high: None, low: None, open: None };
    let chart = build(s, box_size, 3, Method::Close, scale).unwrap();
    patterns::find(&chart, &Rules::default()).iter().filter(|e| e.side == Side::Sell).count()
}

/// A steady rise through a 2-for-1 split at bar 6, as traded.
const RAW: [f64; 10] = [100.0, 102.0, 104.0, 106.0, 108.0, 110.0, 56.0, 57.0, 58.0, 59.0];
const SPLIT: [Split; 1] = [Split { bar: 6, ratio: 2.0 }];

#[test]
fn a_split_is_applied_only_once_known() {
    // Before the split's bar the reader sees the prices as traded.
    assert_eq!(as_known_at(&RAW, &SPLIT, 5), RAW[..6].to_vec());
    // From its bar on, earlier prices are halved.
    let seen = as_known_at(&RAW, &SPLIT, 7);
    assert_eq!(seen[0], 50.0);
    assert_eq!(seen[6..], [56.0, 57.0]);
}

#[test]
fn raw_prices_draw_a_crash_that_never_happened() {
    let column_of_os = |prices: &[f64]| {
        let s = Series { close: prices, high: None, low: None, open: None };
        let c = build(s, 1.0, 3, Method::Close, ScaleKind::Pct).unwrap();
        c.columns.iter().any(|col| !col.is_x())
    };
    // As traded, the halving draws a column of some seventy Os; adjusted, the rise goes on.
    assert!(column_of_os(&RAW));
    let adjusted = as_known_at(&RAW, &SPLIT, 9);
    assert!(!column_of_os(&adjusted));
    assert_eq!(sells(&adjusted, ScaleKind::Pct, 1.0), 0);
}

#[test]
fn segments_between_splits() {
    let splits = [Split { bar: 6, ratio: 2.0 }, Split { bar: 3, ratio: 0.5 }];
    assert_eq!(segments(&splits, 10), vec![(0, 2), (3, 5), (6, 9)]);
    assert_eq!(segments(&[], 4), vec![(0, 3)]);
    assert_eq!(segments(&[Split { bar: 0, ratio: 2.0 }], 4), vec![(0, 3)]);
}

#[test]
fn a_split_shifts_percentage_levels_by_a_fraction() {
    // ln(2) / ln(1.01) is not a whole number of 1% boxes, so the box edges move.
    let shift = 2f64.ln() / 0.01f64.ln_1p();
    assert!((shift - shift.round()).abs() > 0.1);
}
