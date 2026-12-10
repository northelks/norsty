//! Chapter 7 on synthetic series.

use norsty_pnf::indicators::{chart, momentum, obv, range_box, relative_strength};
use norsty_pnf::{Kind, ScaleKind};

#[test]
fn relative_strength_starts_at_100() {
    let stock = [10.0, 11.0, 12.1];
    let index = [100.0, 100.0, 110.0];
    let rs = relative_strength(&stock, &index, 0);
    assert_eq!(rs[0], 100.0);
    assert!((rs[1] - 110.0).abs() < 1e-9);
    assert!((rs[2] - 110.0).abs() < 1e-9);
    assert!(relative_strength(&stock, &[0.0, 1.0, 1.0], 0)[0].is_nan());
}

#[test]
fn obv_adds_on_up_closes() {
    let close = [10.0, 11.0, 10.5, 10.5, 12.0];
    let volume = [100.0, 200.0, 50.0, 70.0, 30.0];
    assert_eq!(obv(&close, &volume), vec![0.0, 200.0, 150.0, 150.0, 180.0]);
}

#[test]
fn obv_box_is_a_share_of_the_range_so_far() {
    let line = [0.0, 1000.0, 500.0, 5000.0];
    assert_eq!(range_box(&line, 2, 1.0), Some(10.0));
    assert_eq!(range_box(&line, 3, 1.0), Some(50.0));
    assert_eq!(range_box(&line, 0, 1.0), None);
}

#[test]
fn momentum_is_a_percentage_change() {
    let m = momentum(&[100.0, 110.0, 121.0], 1);
    assert!(m[0].is_nan());
    assert!((m[1] - 10.0).abs() < 1e-9 && (m[2] - 10.0).abs() < 1e-9);
}

#[test]
fn indicator_chart_keeps_the_price_bars() {
    // Two warm-up bars, then an oscillator that rises from 40 to 60 and falls back to 50.
    let values = [f64::NAN, f64::NAN, 40.0, 50.0, 60.0, f64::NAN, 50.0];
    let c = chart(&values, 1.0, 3, ScaleKind::Fixed).unwrap().unwrap();
    assert_eq!(c.columns[0].kind, Kind::X);
    assert_eq!(c.columns[0].i0, 2);
    assert_eq!(c.columns.last().unwrap().kind, Kind::O);
    assert_eq!(c.columns.last().unwrap().i1, 6);
    assert!(c.fills.iter().flatten().all(|&b| (2..7).contains(&b)));
    assert!(chart(&[f64::NAN], 1.0, 3, ScaleKind::Fixed).unwrap().is_none());
}
