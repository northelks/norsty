//! How fast the research index answers (plan C11): 20,000 points of 48 numbers (the shape
//! vector's size) with a symbol and a `known_at` each, in a Qdrant Edge shard built once;
//! the plain nearest search, one honest in time (half the history), one per symbol and one
//! with maximal marginal relevance. `cargo bench -p norsty_search`.

use std::sync::OnceLock;

use norsty_search::vindex::{self, Search, VPoint, VQuery, VectorIndex};
use serde_json::{Map, json};

fn main() {
    divan::main();
}

const POINTS: u64 = 20_000;
const DIM: usize = 48;

/// A deterministic vector for point `i`.
fn vector(i: u64) -> Vec<f32> {
    let mut state = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    (0..DIM)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 40) as f32 / (1u64 << 24) as f32 - 0.5
        })
        .collect()
}

fn index() -> &'static (tempfile::TempDir, Box<dyn VectorIndex>) {
    static INDEX: OnceLock<(tempfile::TempDir, Box<dyn VectorIndex>)> = OnceLock::new();
    INDEX.get_or_init(|| {
        let dir = tempfile::tempdir().expect("a scratch folder");
        let ix = vindex::open_dim(dir.path(), "bench", DIM).expect("a shard");
        let points: Vec<VPoint> = (0..POINTS)
            .map(|i| {
                let mut payload = Map::new();
                payload.insert("symbol".into(), json!(format!("S{:03}", i % 200)));
                VPoint { id: i + 1, vector: vector(i), known_at: i as i64, payload }
            })
            .collect();
        for chunk in points.chunks(5_000) {
            ix.upsert(chunk.to_vec()).expect("points written");
        }
        while ix.optimize().expect("optimised") {}
        (dir, ix)
    })
}

fn query() -> Vec<f32> {
    vector(POINTS + 7)
}

#[divan::bench]
fn nearest_ten() -> usize {
    let ix = &index().1;
    ix.query(&VQuery::new(divan::black_box(query()), i64::MAX, 10)).map_or(0, |h| h.len())
}

#[divan::bench]
fn nearest_ten_half_the_history() -> usize {
    let ix = &index().1;
    ix.query(&VQuery::new(divan::black_box(query()), (POINTS / 2) as i64, 10))
        .map_or(0, |h| h.len())
}

#[divan::bench]
fn one_per_symbol() -> usize {
    let ix = &index().1;
    let s = Search {
        vector: Some(divan::black_box(query())),
        as_of: i64::MAX,
        k: 10,
        group_by: Some("symbol".into()),
        ..Search::default()
    };
    vindex::search(ix.as_ref(), &s).map_or(0, |h| h.len())
}

#[divan::bench]
fn diverse_ten() -> usize {
    let ix = &index().1;
    let s = Search {
        vector: Some(divan::black_box(query())),
        as_of: i64::MAX,
        k: 10,
        mmr: Some(0.7),
        ..Search::default()
    };
    vindex::search(ix.as_ref(), &s).map_or(0, |h| h.len())
}
