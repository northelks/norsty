//! Chapter 5 on synthetic closes (1 x 3 unless named).

use norsty_pnf::counts::{Basis, Count, Measure, clusters, find, retracements};
use norsty_pnf::patterns::{self, Rules, Side};
use norsty_pnf::{Chart, Method, ScaleKind, Series, build};
use proptest::prelude::*;

fn chart_of(closes: &[f64], box_size: f64, reversal: i64, scale: ScaleKind) -> Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, box_size, reversal, Method::Close, scale).unwrap()
}

fn counts(chart: &Chart) -> Vec<Count> {
    find(chart, &patterns::find(chart, &Rules::default()))
}

#[test]
fn vertical_count_off_a_bottom_through_its_life() {
    // O 19..10, X 11..17 (seven boxes), O 16..14, X up to 31.
    let c = chart_of(&[20.0, 10.0, 17.0, 14.0, 19.0, 31.0], 1.0, 3, ScaleKind::Fixed);
    let all = counts(&c);
    let v = all
        .iter()
        .find(|k| {
            matches!(k.measure, Measure::Vertical { basis: Basis::FirstMove }) && k.column == 1
        })
        .unwrap();
    assert_eq!((v.side, v.boxes, v.anchor, v.target), (Side::Buy, 7, 10, 31));
    // Established when the O column fixes its length, active above 17, achieved at 31.
    assert_eq!(v.established, 3);
    assert_eq!((v.entry, v.activated, v.achieved, v.negated), (18, Some(4), Some(5), None));
    // Stops: below the correction column (the first double-bottom sell) and below the anchor.
    assert_eq!(v.stops, [13, 9]);
    let [first, second] = v.reward_to_risk(&c.scale);
    assert!((first - 13.0 / 5.0).abs() < 1e-9 && (second - 13.0 / 9.0).abs() < 1e-9);
}

#[test]
fn a_count_below_its_anchor_is_negated() {
    let c = chart_of(&[20.0, 10.0, 17.0, 14.0, 9.0], 1.0, 3, ScaleKind::Fixed);
    let v = counts(&c).into_iter().find(|k| k.column == 1 && k.side == Side::Buy).unwrap();
    assert_eq!((v.activated, v.negated), (None, Some(4)));
}

#[test]
fn downside_vertical_count_mirrors() {
    let c = chart_of(&[10.0, 30.0, 24.0, 27.0, 20.0], 1.0, 3, ScaleKind::Fixed);
    let v = counts(&c).into_iter().find(|k| k.column == 1 && k.side == Side::Sell).unwrap();
    // O 29..24 is six boxes off the top at 30: 30 - 18 = 12.
    assert_eq!((v.boxes, v.anchor, v.target, v.entry), (6, 30, 12, 23));
}

#[test]
fn second_move_off_a_bottom_after_a_short_first() {
    // X 11..14 is short (four boxes), the next O stops at 11, one above the low: count the
    // second X too.
    let c = chart_of(&[20.0, 10.0, 14.0, 11.0, 22.0, 18.0], 1.0, 3, ScaleKind::Fixed);
    let second = counts(&c)
        .into_iter()
        .find(|k| matches!(k.measure, Measure::Vertical { basis: Basis::SecondMove }))
        .unwrap();
    assert_eq!((second.column, second.anchor, second.boxes), (3, 11, 11));
    assert_eq!(second.target, 44);
}

#[test]
fn horizontal_count_across_a_base() {
    // Wall O 29..20, congestion between 21 and 24, exit X from 22 through 30.
    let c = chart_of(&[30.0, 20.0, 24.0, 21.0, 24.0, 21.0, 30.0], 1.0, 3, ScaleKind::Fixed);
    let h: Vec<Count> = counts(&c)
        .into_iter()
        .filter(|k| matches!(k.measure, Measure::Horizontal { .. }))
        .collect();
    assert_eq!(h.len(), 1);
    let h = h[0];
    assert_eq!(h.measure, Measure::Horizontal { entry: 0 });
    assert_eq!((h.column, h.boxes, h.anchor, h.target, h.entry), (5, 6, 20, 38, 25));
    assert_eq!(h.activated, Some(h.established));
}

#[test]
fn one_box_count_across_the_busiest_row() {
    let c =
        chart_of(&[10.0, 13.0, 11.0, 13.0, 11.0, 13.0, 11.0, 14.0, 20.0], 1.0, 1, ScaleKind::Fixed);
    let all = counts(&c);
    let last = all.last().unwrap();
    assert_eq!(last.side, Side::Buy);
    let Measure::Row { row } = last.measure else { panic!("not a row count") };
    assert!((11..=13).contains(&row));
    assert_eq!(last.target, row + last.boxes);
}

#[test]
fn log_scale_counts_follow_the_log_rule() {
    let closes: Vec<f64> = [100.0, 80.0, 95.0, 88.0, 110.0, 100.0, 120.0].to_vec();
    let c = chart_of(&closes, 1.0, 3, ScaleKind::Pct);
    let all = counts(&c);
    assert!(!all.is_empty());
    for k in &all {
        let sign = match k.side {
            Side::Buy => 1.0,
            Side::Sell => -1.0,
        };
        let expected =
            (c.scale.price(k.anchor).ln() + sign * (k.boxes * 3) as f64 * 0.01f64.ln_1p()).exp();
        assert!((c.scale.price(k.target) - expected).abs() < 1e-6 * expected);
    }
}

#[test]
fn impossible_downside_count() {
    // A long fall on a big box projects below zero.
    let c = chart_of(&[10.0, 40.0, 10.0, 25.0, 5.0], 5.0, 3, ScaleKind::Fixed);
    assert!(counts(&c).iter().any(|k| k.side == Side::Sell && k.impossible(&c.scale)));
}

#[test]
fn clusters_and_retracements() {
    let c = chart_of(&[20.0, 10.0, 17.0, 14.0, 19.0], 1.0, 3, ScaleKind::Fixed);
    let mut a = counts(&c)[0];
    let mut b = a;
    a.target = 100;
    b.target = 102;
    b.column += 1;
    let groups = clusters(&c, &[a, b], a.established, 3.0);
    assert_eq!(groups.len(), 1);
    let r = retracements(100.0, 200.0);
    assert_eq!(r.map(|(_, p)| (p * 10.0).round() / 10.0), [161.8, 150.0, 138.2]);
}

proptest! {
    /// A count established before bar `n` is the same on the chart of the first `n` bars,
    /// with every stage known before `n`.
    #[test]
    fn counts_never_see_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        rev in 1i64..4,
        cut in 0.1f64..0.95,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let cut_at = |b: Option<usize>| b.filter(|&b| b < n);
        let key = |k: &Count| (k.measure, k.side, k.column, k.anchor, k.target, k.established,
            cut_at(k.activated), cut_at(k.achieved), cut_at(k.negated));
        let full = chart_of(&closes, 1.0, rev, ScaleKind::Fixed);
        let prefix = chart_of(&closes[..n], 1.0, rev, ScaleKind::Fixed);
        let mut known: Vec<_> = counts(&full).iter().filter(|k| k.established < n).map(key).collect();
        let mut seen: Vec<_> = counts(&prefix).iter().map(key).collect();
        known.sort_by_key(|k| format!("{k:?}"));
        seen.sort_by_key(|k| format!("{k:?}"));
        prop_assert_eq!(seen, known);
    }
}
