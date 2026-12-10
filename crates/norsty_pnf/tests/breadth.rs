//! Chapter 9 on synthetic constituents.

use norsty_pnf::breadth::{Constituent, Measure, Zone, crossings, line, zone};
use norsty_pnf::patterns::{self, Rules};
use norsty_pnf::trendlines::main_lines;
use norsty_pnf::{Method, ScaleKind, Series, build};

fn member(closes: &[f64], from: usize, to: usize) -> Constituent {
    let s = Series { close: closes, high: None, low: None, open: None };
    let chart = build(s, 1.0, 3, Method::Close, ScaleKind::Fixed).unwrap();
    let events = patterns::find(&chart, &Rules::default());
    let mains = main_lines(&chart, &events);
    Constituent { chart, events, mains, member_from: from, member_to: to }
}

/// A buy at bar 3 (the X breaks 15 at 16).
const BUY: [f64; 6] = [10.0, 15.0, 12.0, 16.0, 16.0, 16.0];
/// A sell at bar 3 (the O breaks 15 at 14).
const SELL: [f64; 6] = [20.0, 15.0, 18.0, 14.0, 14.0, 14.0];

#[test]
fn bullish_percent_counts_the_last_signal() {
    let index = [member(&BUY, 0, 5), member(&SELL, 0, 5)];
    let bp = line(&index, Measure::BullishPercent, 6);
    // No signals before bar 3; then one buy out of two.
    assert!(bp[2].is_nan());
    assert_eq!(bp[3], 50.0);
}

#[test]
fn membership_bounds_the_count() {
    let index = [member(&BUY, 0, 5), member(&SELL, 0, 3)];
    let bp = line(&index, Measure::BullishPercent, 6);
    assert_eq!((bp[3], bp[4]), (50.0, 100.0));
}

#[test]
fn x_column_percent_follows_the_current_column() {
    let index = [member(&BUY, 0, 5), member(&SELL, 0, 5)];
    let x = line(&index, Measure::XColumnPercent, 6);
    // Bar 0: the buy's chart opens an X column and the sell's an O column.
    assert_eq!(x[1], 50.0);
    assert_eq!(x[5], 50.0);
}

#[test]
fn bullish_trend_percent_uses_the_standing_line() {
    let index = [member(&BUY, 0, 5)];
    let t = line(&index, Measure::BullishTrendPercent, 6);
    assert_eq!(t[5], 100.0);
}

#[test]
fn zones_and_crossings() {
    assert_eq!(
        (zone(75.0), zone(70.0), zone(55.0), zone(31.0), zone(10.0)),
        (Zone::Overbought, Zone::Overbought, Zone::Bull, Zone::Bear, Zone::Oversold)
    );
    let c = crossings(&[25.0, f64::NAN, 55.0, 72.0, 48.0]);
    let seen: Vec<(usize, f64, bool)> = c.iter().map(|x| (x.bar, x.level, x.upward)).collect();
    assert_eq!(
        seen,
        vec![(2, 30.0, true), (2, 50.0, true), (3, 70.0, true), (4, 50.0, false), (4, 70.0, false)]
    );
}
