//! The P&F builder on arbitrary prices: it must not panic, its columns must follow the
//! rules (alternating kinds outside one-step-back columns, a reversal column at least `reversal` boxes, bars in order),
//! and the chart built bar by bar must equal the chart built in one go.
//! `cargo +nightly fuzz run pnf` from the repository root.

#![no_main]

use libfuzzer_sys::fuzz_target;
use norsty_pnf::{Bar, Live, Method, ScaleKind, Series, build};

fuzz_target!(|data: &[u8]| {
    if data.len() < 3 {
        return;
    }
    let reversal = i64::from(data[0] % 4) + 1;
    let (scale, box_size) =
        if data[1] % 2 == 0 { (ScaleKind::Pct, 1.0) } else { (ScaleKind::Fixed, 0.5) };
    let closes: Vec<f64> = data[2..].iter().map(|b| 10.0 + f64::from(*b) / 4.0).collect();
    let series = Series { close: &closes, high: None, low: None, open: None };
    let Ok(chart) = build(series, box_size, reversal, Method::Close, scale) else { return };
    for pair in chart.columns.windows(2) {
        // A one-step-back column of a 1-box chart turns its kind in place.
        if !pair[1].osb {
            assert_ne!(pair[0].kind, pair[1].kind, "kinds alternate");
        }
        assert!(pair[1].size() >= reversal, "a reversal column has at least the reversal");
        assert!(pair[0].i1 <= pair[1].i0, "bars in order");
    }
    for column in &chart.columns {
        assert!(column.lo <= column.hi && column.i0 <= column.i1);
    }
    let Ok(mut live) = Live::new(box_size, reversal, Method::Close, scale) else { return };
    for &c in &closes {
        live.push(Bar { open: c, high: c, low: c, close: c });
    }
    assert_eq!(live.chart().columns, chart.columns, "bar by bar equals one go");
});
