//! The chart studies against plain definitions written out the long way (each value from
//! its window, no running sums), and the builder's scale, kinds and box fills.

use norsty_pnf::construction::{Kind, Method, Scale, ScaleKind, Series, build};
use norsty_pnf::ta;
use proptest::prelude::*;

fn close(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() <= 1e-9 * (1.0 + a.abs().max(b.abs()))
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| close(*x, *y))
}

fn sma_slow(x: &[f64], n: usize) -> Vec<f64> {
    (0..x.len())
        .map(
            |i| if i + 1 >= n { x[i + 1 - n..=i].iter().sum::<f64>() / n as f64 } else { f64::NAN },
        )
        .collect()
}

fn ema_slow(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if x.len() < n {
        return out;
    }
    let k = 2.0 / (n as f64 + 1.0);
    out[n - 1] = x[..n].iter().sum::<f64>() / n as f64;
    for i in n..x.len() {
        out[i] = k * x[i] + (1.0 - k) * out[i - 1];
    }
    out
}

fn rsi_slow(x: &[f64], n: usize) -> Vec<f64> {
    let mut out = vec![f64::NAN; x.len()];
    if x.len() <= n {
        return out;
    }
    let d: Vec<f64> = (1..x.len()).map(|i| x[i] - x[i - 1]).collect();
    let mut g = d[..n].iter().map(|v| v.max(0.0)).sum::<f64>() / n as f64;
    let mut l = d[..n].iter().map(|v| (-v).max(0.0)).sum::<f64>() / n as f64;
    let rs = |g: f64, l: f64| if l == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + g / l) };
    out[n] = rs(g, l);
    for i in n + 1..x.len() {
        let v = d[i - 1];
        g = (g * (n as f64 - 1.0) + v.max(0.0)) / n as f64;
        l = (l * (n as f64 - 1.0) + (-v).max(0.0)) / n as f64;
        out[i] = rs(g, l);
    }
    out
}

fn tr(h: &[f64], l: &[f64], c: &[f64], i: usize) -> f64 {
    let pc = if i == 0 { c[0] } else { c[i - 1] };
    h[i].max(pc) - l[i].min(pc)
}

fn series() -> impl Strategy<Value = (Vec<f64>, Vec<f64>, Vec<f64>)> {
    prop::collection::vec((-3.0f64..3.0, 0.0f64..2.0, 0.0f64..2.0), 1..120).prop_map(|steps| {
        let mut p = 100.0;
        let (mut h, mut l, mut c) = (Vec::new(), Vec::new(), Vec::new());
        for (d, up, dn) in steps {
            p = (p + d).max(1.0);
            c.push(p);
            h.push(p + up);
            l.push((p - dn).max(0.5));
        }
        (h, l, c)
    })
}

proptest! {
    #[test]
    fn studies_match_their_definitions((h, l, c) in series(), n in 1usize..30, k in 0.5f64..3.0) {
        prop_assert!(same(&ta::sma(&c, n), &sma_slow(&c, n)));
        prop_assert!(same(&ta::ema(&c, n), &ema_slow(&c, n)));
        prop_assert!(same(&ta::rsi(&c, n), &rsi_slow(&c, n)));
        let atr_slow: Vec<f64> = (0..c.len()).map(|i| if i + 1 >= n { (i + 1 - n..=i).map(|j| tr(&h, &l, &c, j)).sum::<f64>() / n as f64 } else { f64::NAN }).collect();
        prop_assert!(same(&ta::atr(&h, &l, &c, n), &atr_slow));
        let (m, u, lo) = ta::bollinger(&c, n, k);
        let mid = sma_slow(&c, n);
        prop_assert!(same(&m, &mid));
        for i in 0..c.len() {
            if i + 1 >= n {
                let sd = (c[i + 1 - n..=i].iter().map(|v| (v - mid[i]).powi(2)).sum::<f64>() / n as f64).sqrt();
                prop_assert!(close(u[i], mid[i] + k * sd) && close(lo[i], mid[i] - k * sd));
            } else {
                prop_assert!(u[i].is_nan() && lo[i].is_nan());
            }
        }
        // Causal: the value at i is the same with the bars after i cut off.
        let cut = c.len() / 2;
        if cut > 0 {
            prop_assert!(same(&ta::sma(&c[..cut], n), &ta::sma(&c, n)[..cut]));
            prop_assert!(same(&ta::rsi(&c[..cut], n), &ta::rsi(&c, n)[..cut]));
        }
    }

    #[test]
    fn rsi_stays_in_range((_, _, c) in series(), n in 2usize..20) {
        for v in ta::rsi(&c, n).into_iter().filter(|v| !v.is_nan()) {
            prop_assert!((0.0..=100.0).contains(&v));
        }
    }

    #[test]
    fn nice_box_is_a_readable_step_not_above(v in 0.001f64..10_000.0) {
        let b = ta::nice_box_below(v);
        prop_assert!(b <= v * (1.0 + 1e-9) && b > v / 2.6);
        let p = 10f64.powf(b.log10().floor());
        let m = b / p;
        prop_assert!([1.0, 2.0, 2.5, 5.0].iter().any(|x| (x - m).abs() < 1e-9), "{b}");
    }

    #[test]
    fn fills_name_bars_inside_each_column((h, l, c) in series(), rev in 1i64..4, pct in any::<bool>()) {
        let ch = build(Series { close: &c, high: Some(&h), low: Some(&l), open: None }, 1.0, rev, Method::HighLow, if pct { ScaleKind::Pct } else { ScaleKind::Fixed }).unwrap();
        prop_assert_eq!(ch.fills.len(), ch.columns.len());
        for (col, f) in ch.columns.iter().zip(&ch.fills) {
            prop_assert_eq!(f.len() as i64, col.size());
            for &b in f {
                prop_assert!(b >= col.i0 && b <= col.i1, "box filled by bar {} outside {}..{}", b, col.i0, col.i1);
            }
        }
    }
}

#[test]
fn atr_box_examples() {
    assert_eq!(ta::atr_box(&[], &[], &[], 14, 1.0), None);
    assert_eq!(ta::atr_box(&[1.0], &[1.0], &[1.0], 14, 1.0), None);
    let h = [11.0, 12.0, 13.0];
    let l = [9.0, 10.0, 11.0];
    let c = [10.0, 11.0, 12.0];
    // True ranges of bars 1 and 2: 2 and 2; ATR 2 -> box 2.
    assert_eq!(ta::atr_box(&h, &l, &c, 14, 1.0), Some(2.0));
    assert_eq!(ta::atr_box(&h, &l, &c, 14, 0.5), Some(1.0));
    assert_eq!(ta::atr_box(&h, &l, &c, 1, 1.3), Some(2.5));
    assert_eq!(ta::atr_box(&[1.0, 1.0], &[1.0, 1.0], &[1.0, 1.0], 14, 1.0), None);
    // Two bars are enough: one true range.
    assert_eq!(ta::atr_box(&[11.0, 12.0], &[9.0, 10.0], &[10.0, 11.0], 14, 1.0), Some(2.0));
    // A gap down: the previous close over the high, the true range reaches it from the low.
    assert_eq!(ta::atr_box(&[10.0, 9.0], &[10.0, 7.4], &[10.0, 8.0], 14, 1.0), Some(2.5));
    // A gap up: the previous close under the low, the true range reaches it from the high.
    assert_eq!(ta::atr_box(&[10.0, 12.6], &[10.0, 11.0], &[10.0, 12.0], 14, 1.0), Some(2.5));
}

#[test]
fn scale_price_inverts_level() {
    for kind in [ScaleKind::Fixed, ScaleKind::Pct] {
        let s = Scale::new(kind, 2.0).unwrap();
        for lvl in [-3i64, 0, 1, 7, 40] {
            let p = s.price(lvl);
            assert!((s.level(p) - lvl as f64).abs() < 1e-9, "{kind:?} {lvl}");
        }
    }
    let fixed = Scale::new(ScaleKind::Fixed, 2.5).unwrap();
    assert!((fixed.price(4) - 10.0).abs() < 1e-12);
    let pct = Scale::new(ScaleKind::Pct, 10.0).unwrap();
    assert!((pct.price(2) - 1.21).abs() < 1e-9);
}

#[test]
fn kinds_and_methods_read_back() {
    for m in [Method::Close, Method::HighLow, Method::LowHigh, Method::Ohlc] {
        assert_eq!(Method::parse(m.as_str()), Some(m));
    }
    assert_eq!(Kind::X.as_str(), "X");
    assert_eq!(Kind::O.as_str(), "O");
    let ch = build(
        Series { close: &[100.0, 101.0, 102.0, 103.0, 104.0], ..Default::default() },
        1.0,
        3,
        Method::Close,
        ScaleKind::Fixed,
    )
    .unwrap();
    let c = ch.columns[0];
    assert!(c.is_x());
    assert_eq!(c.marks().len() as i64, c.size());
    assert!(c.marks().iter().all(|(_, k)| *k == Kind::X));
    // A one-step-back column: one O under an X column (1-box reversal).
    let osb = build(
        Series { close: &[10.0, 11.0, 10.0, 11.0, 12.0], ..Default::default() },
        1.0,
        1,
        Method::Close,
        ScaleKind::Fixed,
    )
    .unwrap();
    if let Some(o) = osb.columns.iter().find(|c| c.osb) {
        let m = o.marks();
        assert_ne!(m.first().unwrap().1, m.last().unwrap().1);
    }
}

#[test]
fn a_move_of_exactly_one_box_starts_the_first_column() {
    let up = build(
        Series { close: &[10.0, 11.0], ..Default::default() },
        1.0,
        3,
        Method::Close,
        ScaleKind::Fixed,
    )
    .unwrap();
    assert_eq!(up.columns.len(), 1);
    assert!(up.columns[0].is_x());
    assert_eq!((up.columns[0].lo, up.columns[0].hi), (10, 11));
    let down = build(
        Series { close: &[10.0, 9.0], ..Default::default() },
        1.0,
        3,
        Method::Close,
        ScaleKind::Fixed,
    )
    .unwrap();
    assert_eq!(down.columns.len(), 1);
    assert!(!down.columns[0].is_x());
    assert_eq!((down.columns[0].lo, down.columns[0].hi), (9, 10));
    // Less than a box: no column yet.
    let none = build(
        Series { close: &[10.0, 10.9], ..Default::default() },
        1.0,
        3,
        Method::Close,
        ScaleKind::Fixed,
    )
    .unwrap();
    assert!(none.columns.is_empty());
}

#[test]
fn ohlc_order_of_every_bar_shape() {
    use norsty_pnf::construction::ohlc_sequence as seq;
    let up = |o, h, l, c| [o, h, l, c];
    let dn = |o, h, l, c| [o, l, h, c];
    // Up close: the low came first; down close: the high came first.
    assert_eq!(seq(10.0, 12.0, 9.0, 11.0, true), dn(10.0, 12.0, 9.0, 11.0));
    assert_eq!(seq(10.0, 12.0, 9.0, 9.5, true), up(10.0, 12.0, 9.0, 9.5));
    // A doji: at the low, at the high, under and over the middle, exactly at it.
    assert_eq!(seq(9.0, 12.0, 9.0, 9.0, false), up(9.0, 12.0, 9.0, 9.0));
    assert_eq!(seq(12.0, 12.0, 9.0, 12.0, true), dn(12.0, 12.0, 9.0, 12.0));
    assert_eq!(seq(10.0, 12.0, 8.0, 10.0 - 0.5, true), up(10.0, 12.0, 8.0, 9.5));
    assert_eq!(seq(10.0, 12.0, 8.0, 10.0, true), up(10.0, 12.0, 8.0, 10.0));
    assert_eq!(seq(10.0, 12.0, 8.0, 10.0, false), dn(10.0, 12.0, 8.0, 10.0));
    assert_eq!(seq(11.0, 12.0, 8.0, 11.0, false), dn(11.0, 12.0, 8.0, 11.0));
    // Over the middle the high came first even when the column is rising.
    assert_eq!(seq(11.0, 12.0, 8.0, 11.0, true), dn(11.0, 12.0, 8.0, 11.0));
    // Under it the low came first even when the column is falling.
    assert_eq!(seq(9.0, 12.0, 8.0, 9.0, true), up(9.0, 12.0, 8.0, 9.0));
    assert_eq!(seq(9.0, 12.0, 8.0, 9.0, false), up(9.0, 12.0, 8.0, 9.0));
}

#[test]
fn a_mid_range_doji_follows_the_last_price() {
    // The second bar opens where the first closed: the column counts as rising, so its
    // high comes first and the first column is X.
    let o = [10.0, 10.0];
    let h = [10.0, 12.0];
    let l = [10.0, 8.0];
    let c = [10.0, 10.0];
    let ch = build(
        Series { close: &c, high: Some(&h), low: Some(&l), open: Some(&o) },
        1.0,
        1,
        Method::Ohlc,
        ScaleKind::Fixed,
    )
    .unwrap();
    assert!(ch.columns[0].is_x(), "{:?}", ch.columns);
}

#[test]
fn a_mid_range_doji_follows_the_column_once_there_is_one() {
    // An O column 16..20, then a doji closing exactly mid-range after a gap down. The
    // column falls, so the low comes first and extends it; the gap must not count as rising.
    let o = [20.0, 16.0, 15.5];
    let h = [20.0, 16.0, 19.5];
    let l = [20.0, 16.0, 11.5];
    let c = [20.0, 16.0, 15.5];
    let ch = build(
        Series { close: &c, high: Some(&h), low: Some(&l), open: Some(&o) },
        1.0,
        3,
        Method::Ohlc,
        ScaleKind::Fixed,
    )
    .unwrap();
    assert_eq!((ch.columns[0].kind, ch.columns[0].lo), (Kind::O, 12), "{:?}", ch.columns);
}

#[test]
fn ohlc_series_of_different_lengths_are_refused() {
    let r = build(
        Series {
            close: &[1.0, 2.0, 3.0],
            high: Some(&[1.0]),
            low: Some(&[1.0]),
            open: Some(&[1.0]),
        },
        1.0,
        3,
        Method::Ohlc,
        ScaleKind::Fixed,
    );
    assert_eq!(r.unwrap_err(), norsty_pnf::construction::BuildError::Lengths);
}

#[test]
fn one_step_back_marks() {
    use norsty_pnf::construction::Column;
    let x = Column { kind: Kind::X, lo: 5, hi: 7, i0: 0, i1: 1, osb: true };
    assert_eq!(x.marks(), vec![(5, Kind::O), (6, Kind::X), (7, Kind::X)]);
    let o = Column { kind: Kind::O, lo: 5, hi: 7, i0: 0, i1: 1, osb: true };
    assert_eq!(o.marks(), vec![(5, Kind::O), (6, Kind::O), (7, Kind::X)]);
    assert!(!o.is_x() && x.is_x());
}
