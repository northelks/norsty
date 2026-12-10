//! Chapter 6 on synthetic closes (1 x 3 unless named).

use norsty_pnf::params::{gaps, pct_box, volatility_box};
use norsty_pnf::patterns::{self, Rules, Side};
use norsty_pnf::stops::{
    Breach, Trail, column_change_reversal, low_risk_entries, signal_stop, trailing,
};
use norsty_pnf::trendlines::main_lines;
use norsty_pnf::{Chart, Method, ScaleKind, Series, build};

fn series(closes: &[f64]) -> Series<'_> {
    Series { close: closes, high: None, low: None, open: None }
}

fn chart(closes: &[f64], box_size: f64, scale: ScaleKind) -> Chart {
    build(series(closes), box_size, 3, Method::Close, scale).unwrap()
}

#[test]
fn signal_stop_is_a_box_below_the_last_o_column() {
    let c = chart(&[20.0, 10.0, 15.0, 12.0, 16.0], 1.0, ScaleKind::Fixed);
    assert_eq!(signal_stop(&c, 3, Side::Buy), Some(11));
    assert_eq!(signal_stop(&c, 2, Side::Sell), Some(16));
    assert_eq!(signal_stop(&c, 1, Side::Sell), None);
}

#[test]
fn percent_trailing_stop_steps_with_new_highs_and_breaks() {
    // X to 50, O back to 47, X to 55 (new high), O to 49: 10% below 55 is 49.5.
    let c = chart(&[40.0, 50.0, 47.0, 55.0, 49.0], 1.0, ScaleKind::Fixed);
    let t = trailing(&c, 0, Side::Buy, Trail::Percent(10.0), Breach::AnyBox, &|_| 0.0);
    let prices: Vec<f64> = t.steps.iter().map(|s| (s.price * 10.0).round() / 10.0).collect();
    // One step per new high box: 40 to 50, then 51 to 55.
    assert_eq!(prices.first(), Some(&36.0));
    assert_eq!(prices.last(), Some(&49.5));
    assert_eq!(prices.len(), 16);
    assert_eq!(t.breached, Some((3, 4)));
}

#[test]
fn centre_breach_waits_for_half_the_column() {
    // The O column 54..49 has its centre at 51.5, above the stop at 49.5: no breach yet.
    let c = chart(&[40.0, 50.0, 47.0, 55.0, 49.0], 1.0, ScaleKind::Fixed);
    let t = trailing(&c, 0, Side::Buy, Trail::Percent(10.0), Breach::ColumnCentre, &|_| 0.0);
    assert_eq!(t.breached, None);
    // Down to 44 the centre (49) is past it.
    let c = chart(&[40.0, 50.0, 47.0, 55.0, 49.0, 44.0], 1.0, ScaleKind::Fixed);
    let t = trailing(&c, 0, Side::Buy, Trail::Percent(10.0), Breach::ColumnCentre, &|_| 0.0);
    assert_eq!(t.breached, Some((3, 5)));
}

#[test]
fn distance_stop_uses_the_value_at_the_bar() {
    let c = chart(&[40.0, 50.0, 47.0, 55.0, 49.0], 1.0, ScaleKind::Fixed);
    let t = trailing(&c, 0, Side::Buy, Trail::Distance(2.0), Breach::AnyBox, &|bar| {
        if bar < 2 { 5.0 } else { 3.0 }
    });
    // The high at 50 came at bar 1 (twice 5 behind), the high at 55 at bar 3 (twice 3).
    let prices: Vec<f64> = t.steps.iter().map(|s| s.price).collect();
    assert_eq!((prices.first(), prices.last()), (Some(&30.0), Some(&49.0)));
}

#[test]
fn short_trailing_stop_mirrors() {
    let c = chart(&[60.0, 50.0, 53.0, 45.0, 51.0], 1.0, ScaleKind::Fixed);
    let t = trailing(&c, 0, Side::Sell, Trail::Percent(10.0), Breach::AnyBox, &|_| 0.0);
    assert!((t.steps.last().unwrap().price - 49.5).abs() < 1e-9);
    assert_eq!(t.breached.map(|b| b.0), Some(3));
}

#[test]
fn column_change_stop_reversal() {
    // Three 2% boxes down lose about 5.8%; five lose about 9.6%, six pass 10%.
    assert_eq!(column_change_reversal(10.0, 2.0), 6);
    assert_eq!(column_change_reversal(5.0, 1.0), 6);
}

#[test]
fn low_risk_entry_off_a_higher_base_in_an_uptrend() {
    // A bull line from 10, then a base at 14 above the base at 12: entry where the X turns.
    let c = chart(&[20.0, 10.0, 15.0, 12.0, 18.0, 14.0, 19.0], 1.0, ScaleKind::Fixed);
    let mains = main_lines(&c, &patterns::find(&c, &Rules::default()));
    let entries = low_risk_entries(&c, &mains);
    let e = entries.iter().find(|e| e.column == 5).unwrap();
    assert_eq!((e.side, e.entry, e.stop), (Side::Buy, 17, 11));
}

#[test]
fn box_sizes() {
    assert_eq!(pct_box(5230.0, 1.0), Some(50.0));
    assert_eq!(pct_box(0.0, 1.0), None);
    // A steady true range of 2 over the last bars, factor 0.5: a box of 1.
    let close: Vec<f64> = (0..30).map(|i| 100.0 + f64::from(i % 2) * 2.0).collect();
    let b = volatility_box(series(&close), 29, 14, 0.5);
    assert_eq!(b, Some(1.0));
}

#[test]
fn gaps_are_boxes_no_bar_traded() {
    // A close-only jump from 10.5 to 14.5 skips the boxes 11, 12 and 13.
    let closes = [10.5, 14.5];
    let c = chart(&closes, 1.0, ScaleKind::Fixed);
    let g = gaps(&c, series(&closes));
    assert_eq!(g[0].levels, vec![11, 12, 13]);
    assert_eq!(g[0].min_bars, 1);
}

proptest::proptest! {
    /// A trailing stop on the chart of the first `n` bars has the steps known before `n`
    /// and is breached there exactly when the whole chart's breach came before `n`.
    #[test]
    fn trailing_never_sees_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        cut in 0.1f64..0.95,
        centre in proptest::bool::ANY,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let breach = if centre { Breach::ColumnCentre } else { Breach::AnyBox };
        let run = |c: &Chart| trailing(c, 0, Side::Buy, Trail::Percent(5.0), breach, &|_| 0.0);
        let full = run(&chart(&closes, 1.0, ScaleKind::Fixed));
        let prefix = run(&chart(&closes[..n], 1.0, ScaleKind::Fixed));
        let known: Vec<_> = full.steps.iter().filter(|s| s.bar < n && full.breached.is_none_or(|b| s.column < b.0 || b.1 >= n)).copied().collect();
        proptest::prop_assert_eq!(&prefix.steps, &known);
        proptest::prop_assert_eq!(prefix.breached, full.breached.filter(|b| b.1 < n));
    }
}
