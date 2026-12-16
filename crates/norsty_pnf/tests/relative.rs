//! Relative strength read beside the price (ch. 7): its chart has lines, signals and counts.

use norsty_pnf::indicators::{chart, relative_strength};
use norsty_pnf::patterns::{Rules, Side};
use norsty_pnf::reading::read_with_relative;
use norsty_pnf::{Method, ScaleKind, Series, build};

/// A stock that rises faster than its benchmark, with swings: its RS chart trends up and
/// gives buys; the counts on it are RS targets.
#[test]
fn an_outperformer_reads_bullish_on_both_charts() {
    let benchmark: Vec<f64> =
        (0..400u32).map(|i| 100.0 + 5.0 * (f64::from(i) * 0.05).sin()).collect();
    let stock: Vec<f64> = (0..400u32)
        .map(|i| {
            let x = f64::from(i);
            benchmark[i as usize] * (1.0 + 0.002 * x) * (1.0 + 0.04 * (x * 0.21).sin())
        })
        .collect();
    let rs = relative_strength(&stock, &benchmark, 0);
    let relative = chart(&rs, 1.0, 3, ScaleKind::Pct).unwrap().unwrap();
    let series = Series { close: &stock, high: None, low: None, open: None };
    let price = build(series, 1.0, 3, Method::Close, ScaleKind::Pct).unwrap();
    let both = read_with_relative(&price, &relative, &Rules::default());
    assert_eq!(both.relative.side(), Some(Side::Buy), "{:?}", both.relative.last_signal);
    assert!(both.relative.events.iter().any(|e| e.side == Side::Buy));
    let rs_counts = both.relative.open_counts.len()
        + both.relative.achieved.len()
        + both.relative.negated.len();
    assert!(rs_counts > 0, "no count on the RS chart");
    assert_eq!(both.agree(), both.price.side() == Some(Side::Buy));
}
