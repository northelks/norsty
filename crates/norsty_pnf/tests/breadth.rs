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

fn walk(n: usize, seed: u64, drift: f64) -> Vec<f64> {
    let mut state = seed | 1;
    let mut price = 100.0f64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            price *= 1.0 + drift + step * 0.04;
            price
        })
        .collect()
}

/// A smaller box makes the members reverse more often: the line turns more.
#[test]
fn a_smaller_box_makes_bullish_percent_quicker() {
    use norsty_pnf::breadth::{Survivorship, marked_line};
    let members: Vec<Vec<f64>> = (1..30u64).map(|seed| walk(500, seed, 0.0)).collect();
    let turns = |box_pct: f64| {
        let index: Vec<Constituent> =
            members.iter().map(|m| Constituent::drawn(m, box_pct, 0, 499).unwrap()).collect();
        let bp = marked_line(&index, Measure::BullishPercent, 500, Survivorship::Biased);
        assert_eq!(bp.survivorship, Survivorship::Biased);
        bp.values
            .windows(2)
            .filter(|w| w[0].is_finite() && w[1].is_finite() && w[0] != w[1])
            .count()
    };
    assert!(turns(0.5) > turns(2.0), "{} {}", turns(0.5), turns(2.0));
}

#[test]
fn bullish_percent_as_its_own_chart() {
    use norsty_pnf::breadth::chart;
    let values: Vec<f64> = (0..200u32).map(|i| 50.0 + 30.0 * (f64::from(i) * 0.07).sin()).collect();
    let c = chart(&values, 2.0, 3).unwrap().unwrap();
    assert!(c.columns.len() >= 4, "{}", c.columns.len());
}

/// The index makes a new high while the line, between 30 and 70, stays under its last peak.
#[test]
fn a_new_high_without_breadth_is_a_divergence() {
    use norsty_pnf::breadth::divergences;
    let index: Vec<f64> = (0..60u32).map(|i| 100.0 + f64::from(i)).collect();
    // The line falls from 65 to 45 while the index keeps rising.
    let line: Vec<f64> = (0..60u32).map(|i| 65.0 - f64::from(i) / 3.0).collect();
    let found = divergences(&index, &line, 10);
    assert!(found.iter().any(|d| d.weak_rise), "{found:?}");
    // A line rising with the index shows none.
    let with: Vec<f64> = (0..60u32).map(|i| 40.0 + f64::from(i) / 3.0).collect();
    assert!(divergences(&index, &with, 10).is_empty());
}

/// Each part of the divergence rule on its own: exact bars, both sides, ties.
#[test]
fn divergences_follow_their_rule_exactly() {
    use norsty_pnf::breadth::divergences;
    // A fall: the index makes lower lows while the line rises: strength of a fall.
    let index: Vec<f64> = (0..30u32).map(|i| 200.0 - f64::from(i)).collect();
    let line: Vec<f64> = (0..30u32).map(|i| 40.0 + f64::from(i) / 2.0).collect();
    let found = divergences(&index, &line, 5);
    assert!(!found.is_empty() && found.iter().all(|d| !d.weak_rise), "{found:?}");
    // The first low is only remembered; each later one diverges from the one before.
    assert_eq!(found.first().map(|d| d.bar), Some(6));
    // The line flat: no divergence either way (equal is not lower, not higher).
    let flat = vec![50.0; 30];
    assert!(divergences(&index, &flat, 5).is_empty());
    let rising: Vec<f64> = (0..30u32).map(|i| 100.0 + f64::from(i)).collect();
    assert!(divergences(&rising, &flat, 5).is_empty());
    // An index that only equals its window's high makes no new high.
    let plateau = vec![100.0; 30];
    let falling: Vec<f64> = (0..30u32).map(|i| 65.0 - f64::from(i)).collect();
    assert!(divergences(&plateau, &falling, 5).is_empty());
    // Outside 30 to 70 the line warns of nothing.
    let low_line: Vec<f64> = (0..30u32).map(|i| 25.0 - f64::from(i) / 10.0).collect();
    assert!(divergences(&rising, &low_line, 5).is_empty());
}

#[test]
fn a_crossing_is_at_the_bar_that_reaches_the_level() {
    use norsty_pnf::breadth::crossings;
    let found = crossings(&[29.0, 30.0, 30.0, 29.9, 50.0]);
    let at: Vec<(usize, f64, bool)> = found.iter().map(|c| (c.bar, c.level, c.upward)).collect();
    assert_eq!(at, vec![(1, 30.0, true), (3, 30.0, false), (4, 30.0, true), (4, 50.0, true)]);
}
