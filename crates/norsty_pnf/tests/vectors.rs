//! The shared vectors: every method and scale builds the expected columns.

use norsty_pnf::construction::{Method, ScaleKind, Series, build};
use proptest::prelude::*;
use serde_json::Value;

fn load(name: &str) -> Value {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata").join(name);
    serde_json::from_slice(&std::fs::read(p).unwrap()).unwrap()
}

fn floats(v: &Value) -> Vec<f64> {
    v.as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect()
}

#[test]
fn construction_vectors() {
    let v = load("pnf_vectors.json");
    let (c, h, l) = (floats(&v["close"]), floats(&v["high"]), floats(&v["low"]));
    for case in v["cases"].as_array().unwrap() {
        let bx = case["box"].as_f64().unwrap();
        let s = Series { close: &c, high: Some(&h), low: Some(&l), open: None };
        let ch = build(
            s,
            bx,
            case["reversal"].as_i64().unwrap(),
            Method::parse(case["method"].as_str().unwrap()).unwrap(),
            ScaleKind::Fixed,
        )
        .unwrap();
        let got: Vec<(String, i64, i64, bool)> = ch
            .columns
            .iter()
            .map(|k| {
                let p = |lvl: i64| (lvl as f64 * bx).round() as i64;
                (k.kind.as_str().to_string(), p(k.lo), p(k.hi), k.osb)
            })
            .collect();
        let want: Vec<(String, i64, i64, bool)> = case["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|k| {
                (
                    k[0].as_str().unwrap().into(),
                    k[1].as_i64().unwrap(),
                    k[2].as_i64().unwrap(),
                    k[3].as_bool().unwrap(),
                )
            })
            .collect();
        assert_eq!(got, want, "{}", case["name"]);
    }
}

#[test]
fn every_method_and_scale_matches_the_vectors() {
    let v = load("pnf_builder_vectors.json");
    let (o, h, l, c) = (floats(&v["o"]), floats(&v["h"]), floats(&v["l"]), floats(&v["c"]));
    for case in v["cases"].as_array().unwrap() {
        let s = Series { close: &c, high: Some(&h), low: Some(&l), open: Some(&o) };
        let scale = if case["scale"] == "pct" { ScaleKind::Pct } else { ScaleKind::Fixed };
        let ch = build(
            s,
            case["box"].as_f64().unwrap(),
            case["reversal"].as_i64().unwrap(),
            Method::parse(case["method"].as_str().unwrap()).unwrap(),
            scale,
        )
        .unwrap();
        let got: Vec<Value> = ch
            .columns
            .iter()
            .map(|k| serde_json::json!([k.kind.as_str(), k.lo, k.hi, k.osb, k.i0, k.i1]))
            .collect();
        assert_eq!(
            Value::Array(got),
            case["columns"],
            "{} {} {} x{}",
            case["method"],
            case["scale"],
            case["box"],
            case["reversal"]
        );
    }
}

proptest! {
    /// Columns alternate X and O (on 1-box charts a one-step-back column may follow one of
    /// its kind), a column is at least `reversal` boxes
    /// after the first, and bars only move forward.
    #[test]
    fn columns_alternate(steps in prop::collection::vec(-3.0f64..3.0, 2..300), rev in 1i64..4) {
        let mut p = 100.0;
        let close: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let ch = build(Series { close: &close, ..Default::default() }, 1.0, rev, Method::Close, ScaleKind::Fixed).unwrap();
        for w in ch.columns.windows(2) {
            if rev > 1 || !(w[0].osb || w[1].osb) { prop_assert_ne!(w[0].kind, w[1].kind); }
            prop_assert!(w[1].i0 >= w[0].i1);
            if rev > 1 { prop_assert!(w[1].size() >= rev); }
        }
        // A prefix of the prices never sees a column the whole series does not have.
        let k = close.len() / 2;
        let pre = build(Series { close: &close[..k], ..Default::default() }, 1.0, rev, Method::Close, ScaleKind::Fixed).unwrap();
        if let Some(n) = pre.columns.len().checked_sub(1) {
            for (a, b) in pre.columns[..n].iter().zip(&ch.columns) {
                prop_assert_eq!(a, b);
            }
        }
    }
}

proptest! {
    /// A chart kept bar by bar is the chart built from the whole series, for every method,
    /// box and reversal; and the pencil chart of a bar is the chart after pushing it.
    #[test]
    fn live_equals_build(
        steps in proptest::collection::vec((-3.0f64..3.0, 0.0f64..2.0, 0.0f64..2.0, -1.0f64..1.0), 2..120),
        bx in 0.4f64..3.0,
        rev in 1i64..5,
        method in 0usize..4,
        pct in any::<bool>(),
    ) {
        let (mut o, mut h, mut l, mut c) = (vec![], vec![], vec![], vec![]);
        let mut p = 100.0f64;
        for (d, up, down, open) in &steps {
            let close = (p + d).max(1.0);
            let opened = (p + open).max(1.0);
            o.push(opened);
            h.push(close.max(opened) + up);
            l.push((close.min(opened) - down).max(0.5));
            c.push(close);
            p = close;
        }
        let method = [Method::Close, Method::HighLow, Method::LowHigh, Method::Ohlc][method];
        let scale = if pct { ScaleKind::Pct } else { ScaleKind::Fixed };
        let s = Series { close: &c, high: Some(&h), low: Some(&l), open: Some(&o) };
        let built = build(s, bx, rev, method, scale).unwrap();
        let mut live = norsty_pnf::Live::new(bx, rev, method, scale).unwrap();
        for i in 0..c.len() {
            let bar = norsty_pnf::Bar { open: o[i], high: h[i], low: l[i], close: c[i] };
            let pencil = live.provisional(bar);
            live.push(bar);
            prop_assert_eq!(live.chart(), pencil);
        }
        prop_assert_eq!(live.chart(), built);
    }
}
