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
        // The stops too: the first one was once read off the correction column's later end.
        let key = |k: &Count| (k.measure, k.side, k.column, k.anchor, k.target, k.stops, k.established,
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

/// A continuation triple top out of a congestion on a 1 x 3 chart: the busiest row's width
/// times three, from that row.
#[test]
fn de_villiers_taylor_counts_the_row_times_the_reversal() {
    use norsty_pnf::counts::de_villiers_taylor;
    use norsty_pnf::patterns::{Rules, find};
    let c =
        chart_of(&[10.0, 20.0, 16.0, 20.0, 16.0, 20.0, 16.0, 21.0, 40.0], 1.0, 3, ScaleKind::Fixed);
    let evs = find(&c, &Rules::default());
    let found = de_villiers_taylor(&c, &evs);
    let last = found.last().expect("a count");
    let Measure::RowTimesReversal { row } = last.measure else { panic!("{last:?}") };
    assert_eq!(last.target, row + last.boxes * 3, "{last:?}");
    assert!(last.boxes >= 4, "{last:?}");
    assert!(last.achieved.is_some(), "{last:?}");
}

#[test]
fn counts_read_the_trend_and_the_counter() {
    use norsty_pnf::counts::{opposing_at, record_at, trend_counts, unfulfilled_at};
    use norsty_pnf::patterns::Side;
    let mut p = 100.0f64;
    let closes: Vec<f64> = (0..400u32)
        .map(|i| {
            p = (p + 3.0 * (f64::from(i) * 0.19).sin() + 0.6 * (f64::from(i) * 1.3).cos()).max(5.0);
            p
        })
        .collect();
    let c = chart_of(&closes, 1.0, 3, ScaleKind::Fixed);
    let all = counts(&c);
    let last = closes.len() - 1;
    let record = record_at(&all, last);
    assert_eq!(record.met + record.negated + record.open, all.len());
    assert!(record.hit_rate().is_some());
    // The record only grows with time: a later bar knows at least as many decisions.
    let early = record_at(&all, last / 2);
    assert!(early.met <= record.met && early.negated <= record.negated);
    let (up, down) = opposing_at(&all, last);
    assert!(up.iter().all(|k| k.side == Side::Buy) && down.iter().all(|k| k.side == Side::Sell));
    let up_trend = trend_counts(&all, Side::Buy, 0, last);
    let down_trend = trend_counts(&all, Side::Sell, 0, last);
    // The same counts seen from the other trend swap roles.
    let achieved =
        |side: Side| all.iter().filter(|k| k.side == side && k.achieved.is_some()).count();
    let negated = |side: Side| all.iter().filter(|k| k.side == side && k.negated.is_some()).count();
    assert_eq!(up_trend.with_achieved, achieved(Side::Buy));
    assert_eq!(up_trend.against_achieved, achieved(Side::Sell));
    assert_eq!(down_trend.with_achieved, up_trend.against_achieved);
    assert_eq!(up_trend.against_negated, negated(Side::Sell));
    assert_eq!(up_trend.with_negated + up_trend.with_never_activated, negated(Side::Buy));
    for count in unfulfilled_at(&all, Side::Buy, last) {
        assert!(count.achieved.is_none_or(|a| a > last));
    }
}

/// The chapter's four rows for a 1-box count give targets the same way and close together.
#[test]
fn the_four_row_rules_agree_closely() {
    use norsty_pnf::counts::{RowRule, one_box_by};
    use norsty_pnf::patterns::{Rules, find};
    let c =
        chart_of(&[10.0, 13.0, 11.0, 13.0, 11.0, 13.0, 11.0, 14.0, 20.0], 1.0, 1, ScaleKind::Fixed);
    let evs = find(&c, &Rules::default());
    let targets: Vec<i64> =
        [RowRule::Busiest, RowRule::Middle, RowRule::Breakout, RowRule::BreakoutBase]
            .into_iter()
            .map(|rule| {
                let last = *one_box_by(&c, &evs, rule).last().expect("a count");
                assert_eq!(last.side, Side::Buy);
                let Measure::Row { row } = last.measure else { panic!("not a row count") };
                assert!((11..=13).contains(&row), "{rule:?}: row {row}");
                last.target
            })
            .collect();
    let (lo, hi) = (targets.iter().min().unwrap(), targets.iter().max().unwrap());
    assert!(hi - lo <= 3, "{targets:?}");
}

/// Reward over risk reads the same for a short as for the mirrored long.
#[test]
fn reward_to_risk_on_the_short_side() {
    use norsty_pnf::Scale;
    let c = chart_of(&[20.0, 10.0, 15.0, 12.0, 17.0, 14.0, 19.0], 1.0, 3, ScaleKind::Fixed);
    let scale = Scale::new(ScaleKind::Fixed, 1.0).unwrap();
    let long = counts(&c).into_iter().find(|k| k.side == Side::Buy).expect("an upside count");
    let mut short = long;
    short.side = Side::Sell;
    short.target = 2 * long.entry - long.target;
    short.stops = long.stops.map(|s| 2 * long.entry - s);
    assert_eq!(short.reward_to_risk(&scale), long.reward_to_risk(&scale));
}

/// A count with a life on given bars, for the readers of counts below.
fn life(
    side: Side,
    established: usize,
    activated: Option<usize>,
    achieved: Option<usize>,
    negated: Option<usize>,
) -> Count {
    Count {
        measure: Measure::Vertical { basis: Basis::FirstMove },
        side,
        column: 0,
        boxes: 3,
        anchor: 10,
        target: 19,
        entry: 13,
        stops: [11, 9],
        established,
        activated,
        achieved,
        negated,
    }
}

#[test]
fn a_count_is_open_from_its_establishment_to_the_bar_before_it_ends() {
    let met = life(Side::Buy, 5, Some(6), Some(9), None);
    assert!(!met.open_at(4));
    assert!(met.open_at(5) && met.open_at(8));
    assert!(!met.open_at(9), "achieved at 9: not open at 9");
    let failed = life(Side::Buy, 5, None, None, Some(7));
    assert!(failed.open_at(6) && !failed.open_at(7));
}

#[test]
fn the_record_decides_a_count_only_once_its_stage_is_known() {
    use norsty_pnf::counts::record_at;
    let counts = [
        life(Side::Buy, 1, Some(2), Some(4), None),
        life(Side::Buy, 1, None, None, Some(6)),
        life(Side::Sell, 2, None, None, None),
        life(Side::Buy, 9, None, None, None),
    ];
    let at = |bar| {
        let r = record_at(&counts, bar);
        (r.met, r.negated, r.open)
    };
    assert_eq!(at(3), (0, 0, 3));
    assert_eq!(at(4), (1, 0, 2));
    assert_eq!(at(6), (1, 1, 1));
    assert_eq!(at(9), (1, 1, 2));
    assert_eq!(record_at(&counts, 6).hit_rate(), Some(0.5));
    assert_eq!(record_at(&counts, 4).hit_rate(), Some(1.0));
    assert_eq!(record_at(&counts, 3).hit_rate(), None);
    let three_of_four = norsty_pnf::counts::Record { met: 3, negated: 1, open: 0 };
    assert_eq!(three_of_four.hit_rate(), Some(0.75));
}

#[test]
fn trend_counts_weigh_each_kind_of_life() {
    use norsty_pnf::counts::trend_counts;
    let counts = [
        // Its way: achieved, negated after activation, negated before it, still open.
        life(Side::Buy, 2, Some(3), Some(5), None),
        life(Side::Buy, 2, Some(3), None, Some(6)),
        life(Side::Buy, 3, None, None, Some(4)),
        life(Side::Buy, 3, None, None, None),
        // Against: achieved twice, negated once.
        life(Side::Sell, 2, Some(3), Some(4), None),
        life(Side::Sell, 2, Some(3), Some(7), None),
        life(Side::Sell, 2, None, None, Some(5)),
        // Before the period.
        life(Side::Buy, 0, Some(1), Some(1), None),
    ];
    let t = trend_counts(&counts, Side::Buy, 2, 7);
    assert_eq!(
        (
            t.with_achieved,
            t.with_negated,
            t.with_never_activated,
            t.against_achieved,
            t.against_negated
        ),
        (1, 1, 1, 2, 1)
    );
    assert_eq!(t.reinforcing(), 2);
    assert_eq!(t.weakening(), 4);
    // Read earlier, what came later does not count.
    let early = trend_counts(&counts, Side::Buy, 2, 5);
    assert_eq!(
        (
            early.with_achieved,
            early.with_negated,
            early.with_never_activated,
            early.against_achieved,
            early.against_negated
        ),
        (1, 0, 1, 1, 1)
    );
    // A count established after the reading bar is not in it.
    assert_eq!(trend_counts(&counts, Side::Buy, 2, 2).with_achieved, 0);
}

#[test]
fn unfulfilled_counts_are_those_its_way_not_yet_achieved() {
    use norsty_pnf::counts::unfulfilled_at;
    let counts = [
        life(Side::Buy, 2, Some(3), Some(5), None),
        life(Side::Buy, 2, None, None, Some(4)),
        life(Side::Buy, 8, None, None, None),
        life(Side::Sell, 2, None, None, None),
    ];
    let at = |bar| unfulfilled_at(&counts, Side::Buy, bar).len();
    assert_eq!(at(4), 2);
    assert_eq!(at(5), 1, "achieved at 5 is fulfilled at 5");
    assert_eq!(at(8), 2, "the one established at 8 is in at 8");
}

#[test]
fn opposing_counts_split_by_side_among_the_open() {
    use norsty_pnf::counts::opposing_at;
    let counts = [
        life(Side::Buy, 1, None, None, None),
        life(Side::Sell, 1, None, None, None),
        life(Side::Sell, 1, None, Some(2), None),
    ];
    let (up, down) = opposing_at(&counts, 3);
    assert_eq!((up.len(), down.len()), (1, 1));
}

#[test]
fn clusters_group_targets_close_in_price() {
    let chart = chart_of(&[10.0, 15.0, 12.0], 1.0, 3, ScaleKind::Fixed);
    let at = |target: i64| Count { target, ..life(Side::Buy, 1, None, None, None) };
    let price = |level: i64| chart.scale.price(level);
    let (a, b, c) = (at(100), at(102), at(110));
    assert!((price(102) - price(100)) / price(100) * 100.0 <= 3.0);
    let groups = clusters(&chart, &[c, a, b], 2, 3.0);
    assert_eq!(groups.len(), 1, "{groups:?}");
    assert_eq!(groups[0].iter().map(|c| c.target).collect::<Vec<_>>(), vec![100, 102]);
    assert!(clusters(&chart, &[a, b, c], 2, 1.0).is_empty(), "two percent apart is not within one");
    assert!(clusters(&chart, &[a, b], 0, 3.0).is_empty(), "not open before they are established");
    assert_eq!(
        clusters(&chart, &[a, at(101), b], 2, 1.5)[0].len(),
        3,
        "a chain of close targets is one cluster"
    );
}
