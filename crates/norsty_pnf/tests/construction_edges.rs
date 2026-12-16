//! Edges of construction that mutation testing found untested (plan C9): the first column
//! of a bar that moves a box both ways, and the Lab's columns as prices.

use norsty_pnf::construction::price_columns;
use norsty_pnf::{Kind, Method, ScaleKind, Series, build};

/// A first bar, then one that moves `up` boxes up and `down` boxes down from it (a points
/// box of 1).
fn first_column(up: f64, down: f64) -> Option<Kind> {
    let (high, low) = ([100.0, 100.0 + up], [100.0, 100.0 - down]);
    let close = [100.0, 100.0];
    let s = Series { close: &close, high: Some(&high), low: Some(&low), open: None };
    let chart = build(s, 1.0, 3, Method::HighLow, ScaleKind::Fixed).unwrap();
    chart.columns.first().map(|c| c.kind)
}

#[test]
fn a_bar_moving_both_ways_opens_its_larger_move() {
    assert_eq!(first_column(3.0, 1.5), Some(Kind::X));
    assert_eq!(first_column(1.5, 3.0), Some(Kind::O));
    assert_eq!(first_column(2.0, 2.0), None, "a tie waits for the next bar");
    assert_eq!(first_column(2.0, 0.5), Some(Kind::X), "one way only");
    assert_eq!(first_column(0.5, 2.0), Some(Kind::O));
    assert_eq!(first_column(0.5, 0.5), None, "no whole box either way");
}

#[test]
fn price_columns_are_the_last_columns_in_prices() {
    // Up 10%, down 10%, up 10% by 1% steps: three columns on a 1% box.
    let mut close = vec![100.0f64];
    for step in [1.01f64; 10].iter().chain(&[0.99; 10]).chain(&[1.01; 10]) {
        close.push(close.last().unwrap() * step);
    }
    let all = price_columns(&close, &close, &close, 1.0, 3, 10);
    let s = Series { close: &close, high: Some(&close), low: Some(&close), open: None };
    let chart = build(s, 1.0, 3, Method::HighLow, ScaleKind::Pct).unwrap();
    assert_eq!(all.len(), chart.columns.len());
    assert!(all.len() >= 3);
    for ((x, lo, hi), c) in all.iter().zip(&chart.columns) {
        assert_eq!(*x, c.is_x());
        assert!((lo - chart.scale.price(c.lo)).abs() < 1e-9);
        assert!((hi - chart.scale.price(c.hi)).abs() < 1e-9);
        assert!(lo < hi);
    }
    let two = price_columns(&close, &close, &close, 1.0, 3, 2);
    assert_eq!(two, all[all.len() - 2..].to_vec(), "the last two");
    assert!(price_columns(&close, &close, &close, -1.0, 3, 2).is_empty(), "a bad box");
}

mod congestion {
    use norsty_pnf::patterns::{Lean, congestion};
    use norsty_pnf::{Chart, Column, Kind, Method, Scale, ScaleKind};

    /// A chart of hand-made columns on a points box of 1.
    fn chart(columns: &[(Kind, i64, i64)]) -> Chart {
        Chart {
            scale: Scale::new(ScaleKind::Fixed, 1.0).unwrap(),
            reversal: 1,
            method: Method::Close,
            columns: columns
                .iter()
                .enumerate()
                .map(|(i, &(kind, lo, hi))| Column { kind, lo, hi, i0: i, i1: i, osb: false })
                .collect(),
            fills: Vec::new(),
        }
    }

    #[test]
    fn the_busiest_of_equal_rows_is_the_lowest() {
        let c = chart(&[(Kind::X, 0, 1), (Kind::O, 0, 1)]);
        let g = congestion(&c, 0, 1);
        assert_eq!(g.busiest, 0);
        assert!((g.centre - 0.5).abs() < 1e-12);
        assert_eq!(g.lean, Lean::Neither);
    }

    #[test]
    fn a_congestion_of_one_row_is_centred() {
        let c = chart(&[(Kind::X, 5, 5), (Kind::O, 5, 5)]);
        let g = congestion(&c, 0, 1);
        assert_eq!((g.lo, g.hi), (5, 5));
        assert!((g.centre - 0.5).abs() < 1e-12, "{}", g.centre);
    }

    #[test]
    fn a_third_of_the_way_up_leans_nowhere() {
        // Marks averaging level 1 of 0..3: exactly a third, not yet accumulation.
        let low = chart(&[(Kind::X, 0, 3), (Kind::O, 0, 0), (Kind::X, 0, 0)]);
        let g = congestion(&low, 0, 2);
        assert!((g.centre - 1.0 / 3.0).abs() < 1e-12);
        assert_eq!(g.lean, Lean::Neither);
        // Averaging level 2: exactly two thirds, not yet distribution.
        let high = chart(&[(Kind::X, 0, 3), (Kind::O, 3, 3), (Kind::X, 3, 3)]);
        let g = congestion(&high, 0, 2);
        assert!((g.centre - 2.0 / 3.0).abs() < 1e-12);
        assert_eq!(g.lean, Lean::Neither);
        // Below and above them, the leans.
        let lower = chart(&[(Kind::X, 0, 3), (Kind::O, 0, 0), (Kind::X, 0, 0), (Kind::O, 0, 0)]);
        assert_eq!(congestion(&lower, 0, 3).lean, Lean::Accumulation);
        let higher = chart(&[(Kind::X, 0, 3), (Kind::O, 3, 3), (Kind::X, 3, 3), (Kind::O, 3, 3)]);
        assert_eq!(congestion(&higher, 0, 3).lean, Lean::Distribution);
    }
}
