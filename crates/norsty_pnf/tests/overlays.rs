//! Chapter 10 on synthetic closes (1 x 3).

use norsty_pnf::overlays::{
    Average, bollinger, centres, column_average, crossovers, filtered, parabolic, price_activity,
    squeezes, volume_at_price,
};
use norsty_pnf::patterns::{self, Rules, Side};
use norsty_pnf::{Chart, Method, ScaleKind, Series, build};

fn series(closes: &[f64]) -> Series<'_> {
    Series { close: closes, high: None, low: None, open: None }
}

fn chart(closes: &[f64]) -> Chart {
    build(series(closes), 1.0, 3, Method::Close, ScaleKind::Fixed).unwrap()
}

/// A climb in 5-up 3-down swings, then a fall in 5-down 3-up swings.
fn up_then_down() -> Vec<f64> {
    let mut v = vec![10.0];
    let mut p = 10.0;
    for _ in 0..6 {
        p += 5.0;
        v.push(p);
        p -= 3.0;
        v.push(p);
    }
    for _ in 0..6 {
        p -= 5.0;
        v.push(p);
        p += 3.0;
        v.push(p);
    }
    v
}

#[test]
fn centres_and_averages_run_over_columns() {
    let c = chart(&[10.0, 20.0, 14.0, 22.0]);
    // X 10..20 has its centre at 15.
    assert_eq!(centres(&c)[0], 15.0);
    let sma = column_average(&c, 2, Average::Simple);
    assert!(sma[0].is_nan());
    assert_eq!(sma[1], (15.0 + 16.5) / 2.0);
}

#[test]
fn a_crossover_is_known_when_its_column_is_complete() {
    let c = chart(&up_then_down());
    let switches = crossovers(&c, 2, 4, Average::Simple);
    let down = switches.iter().find(|s| s.side == Side::Sell).unwrap();
    assert_eq!(down.bar, c.columns[down.column + 1].i0);
}

#[test]
fn parabolic_switches_down_after_the_top() {
    let c = chart(&up_then_down());
    let switches = parabolic(&c, 0.02, 0.2);
    let first_sell = switches.iter().find(|s| s.side == Side::Sell).unwrap();
    // The top is at 28; the switch comes in the fall, not in the climb.
    assert!(c.columns[first_sell.column].lo < 28);
    assert!(first_sell.column >= 12);
}

#[test]
fn the_switch_lets_through_the_next_signal_its_way() {
    let c = chart(&up_then_down());
    let events = patterns::find(&c, &Rules::default());
    let switches = parabolic(&c, 0.02, 0.2);
    let taken = filtered(&events, &switches);
    for e in &taken {
        let s = switches.iter().rev().find(|s| s.bar <= e.bar).unwrap();
        assert_eq!(s.side, e.side);
    }
    assert!(taken.iter().any(|e| e.side == Side::Sell));
}

#[test]
fn bands_and_squeezes() {
    let mut v = up_then_down();
    // A tight range at the end narrows the bands.
    for _ in 0..8 {
        v.push(v[v.len() - 1] + 3.0);
        v.push(v[v.len() - 1] - 3.0);
    }
    let c = chart(&v);
    let bands = bollinger(&c, 5, 2.0);
    assert!(bands[3].is_none() && bands[4].is_some());
    let b = bands[4].unwrap();
    assert!(b.lower < b.middle && b.middle < b.upper && b.width_boxes > 0.0);
    assert!(!squeezes(&bands).is_empty());
}

#[test]
fn activity_counts_marks_known_by_the_bar() {
    let closes = [10.0, 13.0, 10.0, 13.0];
    let c = chart(&closes);
    let all = price_activity(&c, 3);
    // Levels 11 and 12 are crossed by all three columns.
    assert_eq!(all.get(&11), Some(&3));
    let early = price_activity(&c, 1);
    assert_eq!(early.get(&11), Some(&1));
    let volume = [100.0, 50.0, 25.0, 10.0];
    let vap = volume_at_price(&c, series(&closes), &volume, 3);
    assert_eq!((vap.get(&10), vap.get(&13)), (Some(&125.0), Some(&60.0)));
}

proptest::proptest! {
    /// Switches known before bar `n` on the whole chart are the switches of the chart of the
    /// first `n` bars.
    #[test]
    fn switches_never_see_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        cut in 0.1f64..0.95,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let (full, prefix) = (chart(&closes), chart(&closes[..n]));
        let known = |s: Vec<norsty_pnf::overlays::Switch>| s.into_iter().filter(|s| s.bar < n).collect::<Vec<_>>();
        proptest::prop_assert_eq!(known(parabolic(&prefix, 0.02, 0.2)), known(parabolic(&full, 0.02, 0.2)));
        proptest::prop_assert_eq!(
            known(crossovers(&prefix, 3, 5, Average::Exponential)),
            known(crossovers(&full, 3, 5, Average::Exponential))
        );
    }
}

/// A gap of several boxes in one bar adds marks no price traded; the traded histogram leaves
/// them out.
#[test]
fn gaps_are_left_out_of_traded_activity() {
    use norsty_pnf::overlays::{price_activity, price_activity_traded};
    let closes = [10.0, 11.0, 12.0, 18.0, 17.0, 14.0];
    let series = Series { close: &closes, high: None, low: None, open: None };
    let chart = build(series, 1.0, 1, Method::Close, ScaleKind::Fixed).unwrap();
    let last = closes.len() - 1;
    let all = price_activity(&chart, last);
    let traded = price_activity_traded(&chart, series, last);
    // 13..17 were filled by the jump from 12 to 18 on the way up: in the plain histogram,
    // not in the traded one (the way down traded 17 and passed 15, 16 in one bar).
    assert!(all.get(&15).copied().unwrap_or(0) > traded.get(&15).copied().unwrap_or(0));
    assert_eq!(traded.get(&11), all.get(&11));
}

/// The parabolic works the same on 1-box charts; a larger acceleration factor switches more
/// often.
#[test]
fn the_parabolic_on_one_box_charts_and_its_factor() {
    use norsty_pnf::overlays::parabolic;
    let closes: Vec<f64> = (0..600u32)
        .map(|i| 100.0 + 15.0 * (f64::from(i) * 0.03).sin() + 4.0 * (f64::from(i) * 0.4).sin())
        .collect();
    let series = Series { close: &closes, high: None, low: None, open: None };
    let chart = build(series, 1.0, 1, Method::Close, ScaleKind::Fixed).unwrap();
    let slow = parabolic(&chart, 0.01, 0.2);
    let fast = parabolic(&chart, 0.05, 0.2);
    assert!(!slow.is_empty());
    assert!(fast.len() >= slow.len(), "{} {}", fast.len(), slow.len());
}

#[test]
fn a_parabolic_sell_above_the_support_only_closes_a_long() {
    use norsty_pnf::overlays::{Switch, switch_stance};
    use norsty_pnf::patterns::Side;
    use norsty_pnf::trendlines::{Line, Stance, Trend};
    let bull = Line { trend: Trend::Bull, column: 0, level: 9, drawn: 3, broken: None, touches: 0 };
    let sell = Switch { side: Side::Sell, column: 5, bar: 10 };
    assert_eq!(switch_stance(&sell, &[bull]), Stance::CloseLong);
    let buy = Switch { side: Side::Buy, column: 5, bar: 10 };
    assert_eq!(switch_stance(&buy, &[bull]), Stance::OpenLong);
    assert_eq!(switch_stance(&sell, &[]), Stance::OpenShort);
}
