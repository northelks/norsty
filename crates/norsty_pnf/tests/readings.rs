//! Snapshots of the chapter-11 reading (plan C10): any change to how a chart is read shows as
//! a diff of these files. Review a change with `cargo insta review`.

use norsty_pnf::patterns::Rules;
use norsty_pnf::reading::read;
use norsty_pnf::{Method, ScaleKind, Series, build};

/// The closes of `testdata/pnf_vectors.json`.
fn vectors() -> Vec<f64> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../testdata/pnf_vectors.json");
    let text = std::fs::read_to_string(path).unwrap();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    json["close"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect()
}

/// A deterministic walk with swings and a drift.
fn walk(n: usize, seed: u64) -> Vec<f64> {
    let mut state = seed | 1;
    let mut price = 100.0f64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.48;
            price *= 1.0 + step * 0.03;
            price
        })
        .collect()
}

/// The reading itself, not a `serde_json::Value`: a value's key order follows the workspace's
/// features, a struct's fields do not.
fn reading_of(
    closes: &[f64],
    box_size: f64,
    reversal: i64,
    scale: ScaleKind,
) -> norsty_pnf::reading::Reading {
    let series = Series { close: closes, high: None, low: None, open: None };
    let chart = build(series, box_size, reversal, Method::Close, scale).unwrap();
    read(&chart, &Rules::default())
}

#[test]
fn the_vectors_read_at_ten_by_three() {
    insta::assert_json_snapshot!(reading_of(&vectors(), 10.0, 3, ScaleKind::Fixed));
}

#[test]
fn a_walk_read_at_one_percent_by_three() {
    insta::assert_json_snapshot!(reading_of(&walk(800, 21), 1.0, 3, ScaleKind::Pct));
}

#[test]
fn a_walk_read_at_one_percent_by_one() {
    insta::assert_json_snapshot!(reading_of(&walk(400, 34), 1.0, 1, ScaleKind::Pct));
}
