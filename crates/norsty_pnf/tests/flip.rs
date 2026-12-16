//! Chapter 6's flip as a metamorphic test: the chart of a mirrored series is the mirror of
//! the chart, and every fact read from it is the mirror of the original fact.

use norsty_pnf::construction::{Chart, Scale};
use norsty_pnf::flip::{self, Mirror};
use norsty_pnf::patterns::{Rules, Side, find};
use norsty_pnf::{Method, ScaleKind, Series, build, counts, overlays, reading, stops, trendlines};
use proptest::prelude::*;

/// Bars as box levels: closes half a box off the grid, highs and lows a quarter, so no
/// price sits on a box boundary where rounding could tip it either way.
#[derive(Debug, Clone)]
struct Levels {
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
}

fn levels(steps: &[(i64, i64, i64, i64)]) -> Levels {
    let mut c = 0i64;
    let mut out = Levels { open: vec![], high: vec![], low: vec![], close: vec![] };
    for &(step, up, down, open) in steps {
        c += step;
        let (close, high, low) = (c as f64 + 0.5, (c + up) as f64 + 0.75, (c - down) as f64 + 0.25);
        // The open somewhere inside the bar, never equal to the close.
        let open = (close + open as f64 + 0.25).clamp(low, high);
        out.open.push(open);
        out.high.push(high);
        out.low.push(low);
        out.close.push(close);
    }
    out
}

fn prices(scale: &Scale, base: i64, l: &[f64]) -> Vec<f64> {
    l.iter()
        .map(|&x| match scale.kind {
            ScaleKind::Fixed => (x + base as f64) * scale.box_size,
            ScaleKind::Pct => ((x + base as f64) * (scale.box_size / 100.0).ln_1p()).exp(),
        })
        .collect()
}

struct Pair {
    chart: Chart,
    flipped: Chart,
    pivot: i64,
}

fn pair(steps: &[(i64, i64, i64, i64)], kind: ScaleKind, reversal: i64, method: Method) -> Pair {
    let scale = match kind {
        ScaleKind::Fixed => Scale::new(kind, 1.0).unwrap(),
        ScaleKind::Pct => Scale::new(kind, 2.0).unwrap(),
    };
    let base = 200;
    let pivot = 2 * base;
    let l = levels(steps);
    let (o, h, lo, c) = (
        prices(&scale, base, &l.open),
        prices(&scale, base, &l.high),
        prices(&scale, base, &l.low),
        prices(&scale, base, &l.close),
    );
    let f = flip::bars(&scale, pivot, &o, &h, &lo, &c);
    let series = Series { close: &c, high: Some(&h), low: Some(&lo), open: Some(&o) };
    let flipped_series =
        Series { close: &f.close, high: Some(&f.high), low: Some(&f.low), open: Some(&f.open) };
    Pair {
        chart: build(series, scale.box_size, reversal, method, kind).unwrap(),
        flipped: build(flipped_series, scale.box_size, reversal, method, kind).unwrap(),
        pivot,
    }
}

fn method_of(i: usize) -> Method {
    [Method::Close, Method::HighLow, Method::LowHigh, Method::Ohlc][i]
}

fn scale_of(fixed: bool) -> ScaleKind {
    if fixed { ScaleKind::Fixed } else { ScaleKind::Pct }
}

fn bars() -> impl Strategy<Value = Vec<(i64, i64, i64, i64)>> {
    proptest::collection::vec((-4i64..=4, 1i64..3, 1i64..3, -2i64..2), 5..200)
}

proptest! {
    #[test]
    fn flipped_chart_is_the_mirror(steps in bars(), rev in 1i64..4, m in 0usize..4, fixed: bool) {
        let p = pair(&steps, scale_of(fixed), rev, method_of(m));
        prop_assert_eq!(p.flipped, p.chart.mirror(p.pivot));
    }

    #[test]
    fn flipped_patterns_lines_and_counts_mirror(
        steps in bars(), rev in 1i64..4, m in 0usize..4, fixed: bool,
    ) {
        let p = pair(&steps, scale_of(fixed), rev, method_of(m));
        let rules = Rules::default();
        let events = find(&p.chart, &rules);
        let flipped_events = find(&p.flipped, &rules);
        prop_assert_eq!(&flipped_events, &events.mirror(p.pivot));

        let mains = trendlines::main_lines(&p.chart, &events);
        let flipped_mains = trendlines::main_lines(&p.flipped, &flipped_events);
        prop_assert_eq!(&flipped_mains, &mains.mirror(p.pivot));
        prop_assert_eq!(
            trendlines::internal_lines(&p.flipped, &flipped_mains),
            trendlines::internal_lines(&p.chart, &mains).mirror(p.pivot)
        );
        for (e, f) in events.iter().zip(&flipped_events) {
            prop_assert_eq!(trendlines::stance(f, &flipped_mains), trendlines::stance(e, &mains).mirror(p.pivot));
        }

        prop_assert_eq!(
            counts::find(&p.flipped, &flipped_events),
            counts::find(&p.chart, &events).mirror(p.pivot)
        );
        prop_assert_eq!(
            stops::low_risk_entries(&p.flipped, &flipped_mains),
            stops::low_risk_entries(&p.chart, &mains).mirror(p.pivot)
        );
        for k in 0..p.chart.columns.len() {
            for side in [Side::Buy, Side::Sell] {
                prop_assert_eq!(
                    stops::signal_stop(&p.flipped, k, side.opposite()),
                    stops::signal_stop(&p.chart, k, side).map(|l| p.pivot - l)
                );
            }
        }
        prop_assert_eq!(reading::read(&p.flipped, &rules), reading::read(&p.chart, &rules).mirror(p.pivot));
    }

    /// The parabolic and the column averages work on prices; on a fixed scale a flip is a
    /// linear map of prices, so their switches mirror too.
    #[test]
    fn flipped_overlays_mirror(steps in bars(), rev in 1i64..4, m in 0usize..4) {
        let p = pair(&steps, ScaleKind::Fixed, rev, method_of(m));
        prop_assert_eq!(
            overlays::parabolic(&p.flipped, 0.02, 0.2),
            overlays::parabolic(&p.chart, 0.02, 0.2).mirror(p.pivot)
        );
        prop_assert_eq!(
            overlays::crossovers(&p.flipped, 3, 10, overlays::Average::Simple),
            overlays::crossovers(&p.chart, 3, 10, overlays::Average::Simple).mirror(p.pivot)
        );
    }
}

/// Every fact of `steps` checked against its flip, as the property tests do.
fn assert_mirrors(steps: &[(i64, i64, i64, i64)], kind: ScaleKind, reversal: i64, method: Method) {
    let p = pair(steps, kind, reversal, method);
    assert_eq!(p.flipped, p.chart.mirror(p.pivot), "chart");
    let rules = Rules::default();
    let (events, flipped_events) = (find(&p.chart, &rules), find(&p.flipped, &rules));
    assert_eq!(flipped_events, events.mirror(p.pivot), "events");
    assert_eq!(
        counts::find(&p.flipped, &flipped_events),
        counts::find(&p.chart, &events).mirror(p.pivot),
        "counts"
    );
    assert_eq!(
        overlays::crossovers(&p.flipped, 3, 10, overlays::Average::Simple),
        overlays::crossovers(&p.chart, 3, 10, overlays::Average::Simple).mirror(p.pivot),
        "crossovers"
    );
}

/// A first bar that moves a box both ways opened an X column whatever the move.
#[test]
fn an_outside_first_bar_favours_neither_side() {
    let steps = [(0, 1, 1, 0), (0, 2, 2, 0), (0, 1, 1, 0), (0, 1, 1, 0), (0, 1, 1, 0)];
    assert_mirrors(&steps, ScaleKind::Pct, 1, Method::HighLow);
}

/// A 1-box count across rows crossed equally often took the lower row, so a sell's
/// count sat one box off its mirror.
#[test]
fn one_box_count_row_ties_go_to_the_far_end() {
    let steps =
        [(0, 1, 1, 0), (-4, 1, 2, 0), (1, 1, 1, 0), (-2, 1, 1, 0), (1, 1, 1, 0), (1, 2, 1, 0)];
    assert_mirrors(&steps, ScaleKind::Pct, 1, Method::HighLow);
}

/// Semi-catapults of one bar were ordered by level upward, so a sell's boxes came out in
/// the wrong order and their contexts with them.
#[test]
fn semi_catapults_of_one_bar_follow_the_fill() {
    let steps = [
        (0, 1, 1, 0),
        (0, 1, 1, 0),
        (0, 1, 1, 0),
        (0, 1, 1, 0),
        (0, 1, 1, 0),
        (2, 1, 1, 0),
        (-2, 1, 1, 0),
        (-4, 1, 1, 0),
        (2, 2, 1, 0),
        (0, 1, 1, 0),
        (1, 1, 1, 0),
        (2, 2, 1, 0),
    ];
    assert_mirrors(&steps, ScaleKind::Pct, 1, Method::HighLow);
}

/// Equal averages counted as the fast one below: a sell switch out of a tie.
#[test]
fn equal_averages_do_not_cross() {
    let steps = [
        (0, 1, 1, 0),
        (0, 1, 2, 0),
        (4, 1, 1, 0),
        (3, 1, 1, 0),
        (3, 1, 1, 0),
        (-2, 1, 1, 0),
        (-3, 1, 1, 0),
        (-4, 1, 1, 0),
        (1, 1, 1, 0),
        (-4, 1, 2, 0),
        (2, 2, 1, 0),
        (0, 1, 2, 0),
        (2, 1, 1, 0),
        (-2, 1, 2, 0),
        (4, 1, 1, 0),
        (-1, 1, 2, 0),
        (0, 2, 1, 0),
        (0, 1, 1, 0),
    ];
    assert_mirrors(&steps, ScaleKind::Fixed, 1, Method::HighLow);
}
