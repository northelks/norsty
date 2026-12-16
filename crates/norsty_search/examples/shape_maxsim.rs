//! Q4, late interaction on shapes: a stretch of 16 P&F columns kept as one vector per
//! column and matched by MaxSim in Qdrant Edge, against our own Smith-Waterman alignment of
//! the columns' tokens (`norsty_pnf::sequence::align`), which is taken as the truth here: it
//! is what the sequence tools rank by. The 48-dimensional shape vector the index keeps today
//! is measured beside it. Recall@10 of the alignment's top ten, p50/p95 latency, build time.
//!
//! `cargo run --release -p norsty_search --example shape_maxsim -- DATA SCRATCH [queries]`,
//! DATA a store (read only), SCRATCH an empty folder for the shards. Prints JSON.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use norsty_pnf::sequence::{Rel, Sequence, Token, align, shape};
use norsty_pnf::{Kind, Method, ScaleKind, Series};
use qdrant_edge::{
    EdgeConfig, EdgeShard, NamedQuery, PointId, PointInsertOperations, PointOperations,
    PointStructPersisted, QueryEnum, QueryRequest, ScoringQuery, TypedMultiDenseVector,
    UpdateOperation, VectorInternal, VectorPersisted, VectorStructPersisted, WithPayloadInterface,
};
use serde_json::json;

/// Columns in a stretch, as the shapes index cuts them.
const WINDOW: usize = 16;
/// A stretch every this many columns.
const STRIDE: usize = 4;

/// One column as a vector for MaxSim: its kind and length bucket one-hot (eight places), its
/// mark against the column before at a quarter (four places), and, when `placed`, its place
/// in the stretch by quarters at a half (four places): a dot product of one with a column of
/// the same kind and size, a little more with the same mark and place.
fn column(t: &Token, at: usize, placed: bool) -> Vec<f32> {
    let bucket = match t.len {
        ..=3 => 0,
        4..=6 => 1,
        7..=10 => 2,
        _ => 3,
    };
    let kind = usize::from(t.kind == Kind::O);
    let rel = match t.rel {
        Rel::First => 0,
        Rel::Higher => 1,
        Rel::Level => 2,
        Rel::Lower => 3,
    };
    let mut v = vec![0.0f32; if placed { 16 } else { 12 }];
    v[kind * 4 + bucket] = 1.0;
    v[8 + rel] = 0.5;
    if placed {
        v[12 + (at * 4 / WINDOW).min(3)] = 0.7;
    }
    v
}

/// How a stretch is kept in a shard.
#[derive(Debug, Clone, Copy)]
enum Kept {
    /// The shape vector of today's index (48 numbers, cosine).
    Shape,
    /// One vector a column, MaxSim.
    MaxSim,
    /// One vector a column with its place in the stretch, MaxSim.
    MaxSimPlaced,
}

impl Kept {
    const fn name(self) -> &'static str {
        match self {
            Self::Shape => "shape_cosine",
            Self::MaxSim => "maxsim_columns",
            Self::MaxSimPlaced => "maxsim_columns_placed",
        }
    }

    fn params(self) -> serde_json::Value {
        match self {
            Self::Shape => json!({"size": 48, "distance": "Cosine"}),
            Self::MaxSim => {
                json!({"size": 12, "distance": "Dot", "multivector_config": {"comparator": "max_sim"}})
            }
            Self::MaxSimPlaced => {
                json!({"size": 16, "distance": "Dot", "multivector_config": {"comparator": "max_sim"}})
            }
        }
    }

    fn persisted(self, tokens: &[Token]) -> VectorPersisted {
        match self {
            Self::Shape => VectorPersisted::Dense(shape(tokens)),
            Self::MaxSim | Self::MaxSimPlaced => VectorPersisted::MultiDense(self.matrix(tokens)),
        }
    }

    fn matrix(self, tokens: &[Token]) -> Vec<Vec<f32>> {
        let placed = matches!(self, Self::MaxSimPlaced);
        tokens.iter().enumerate().map(|(i, t)| column(t, i, placed)).collect()
    }

    fn query(self, tokens: &[Token]) -> Result<VectorInternal, String> {
        Ok(match self {
            Self::Shape => VectorInternal::Dense(shape(tokens)),
            Self::MaxSim | Self::MaxSimPlaced => VectorInternal::MultiDense(
                TypedMultiDenseVector::try_from_matrix(self.matrix(tokens))
                    .map_err(|e| e.to_string())?,
            ),
        })
    }
}

fn stretches(data: &Path) -> Result<Vec<Vec<Token>>, String> {
    let store = norsty_data::Store::open(data).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in store.symbols("", 5000).map_err(|e| e.to_string())? {
        let Ok(bars) = store.bars(
            &row.symbol,
            "1d",
            None,
            None,
            None,
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        ) else {
            continue;
        };
        let series = Series { close: &bars.c, high: None, low: None, open: None };
        let Ok(chart) = norsty_pnf::build(series, 1.0, 3, Method::Close, ScaleKind::Pct) else {
            continue;
        };
        let tokens = Sequence::of(&chart).tokens;
        let mut end = WINDOW;
        while end <= tokens.len() {
            out.push(tokens[end - WINDOW..end].to_vec());
            end += STRIDE;
        }
    }
    Ok(out)
}

fn build(dir: &Path, kept: Kept, all: &[Vec<Token>]) -> Result<EdgeShard, String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut config = EdgeConfig::default();
    config.vectors = HashMap::from([(
        "v".to_owned(),
        serde_json::from_value(kept.params()).map_err(|e| e.to_string())?,
    )]);
    let shard = EdgeShard::new(dir, config).map_err(|e| e.to_string())?;
    for (chunk, part) in all.chunks(5000).enumerate() {
        let batch = part
            .iter()
            .enumerate()
            .map(|(i, tokens)| PointStructPersisted {
                id: PointId::NumId((chunk * 5000 + i) as u64),
                vector: VectorStructPersisted::Named(HashMap::from([(
                    "v".to_owned(),
                    kept.persisted(tokens),
                )])),
                payload: None,
            })
            .collect();
        shard
            .update(UpdateOperation::PointOperation(PointOperations::UpsertPoints(
                PointInsertOperations::PointsList(batch),
            )))
            .map_err(|e| e.to_string())?;
    }
    shard.flush().map_err(|e| e.to_string())?;
    while shard.optimize().map_err(|e| e.to_string())? {}
    Ok(shard)
}

fn percentile(values: &mut [f64], p: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() as f64 - 1.0) * p).round() as usize]
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = Path::new(args.first().ok_or("DATA missing")?);
    let scratch = Path::new(args.get(1).ok_or("SCRATCH missing")?);
    let queries: usize = args.get(2).and_then(|n| n.parse().ok()).unwrap_or(100);
    let all = stretches(data)?;
    eprintln!("{} stretches of {WINDOW} columns", all.len());
    let step = (all.len() / queries).max(1);
    let asked: Vec<usize> = (0..all.len()).step_by(step).take(queries).collect();
    // The truth: the ten best alignments, the query itself left out; ties broken by id.
    let mut truth: Vec<Vec<u64>> = Vec::new();
    let mut aligning = Vec::new();
    for &q in &asked {
        let started = Instant::now();
        let mut scored: Vec<(i32, usize)> = all
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != q)
            .map(|(i, s)| (align(&all[q], s), i))
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        aligning.push(started.elapsed().as_secs_f64() * 1e3);
        // Ties at the tenth place: every point scoring as the tenth counts as a right answer.
        let tenth = scored.get(9).map_or(0, |s| s.0);
        truth.push(scored.iter().take_while(|s| s.0 >= tenth).map(|s| s.1 as u64).collect());
    }
    let mut rows = vec![json!({
        "kept": "smith_waterman_brute_force",
        "p50_ms": percentile(&mut aligning, 0.5),
        "p95_ms": percentile(&mut aligning, 0.95),
    })];
    for kept in [Kept::Shape, Kept::MaxSim, Kept::MaxSimPlaced] {
        let dir = scratch.join(kept.name());
        let started = Instant::now();
        let shard = build(&dir, kept, &all)?;
        let build_s = started.elapsed().as_secs_f64();
        let (mut latency, mut recall) = (Vec::new(), 0.0);
        for (&q, want) in asked.iter().zip(&truth) {
            let mut request = QueryRequest::new(11);
            request.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                query: kept.query(&all[q])?,
                using: Some("v".into()),
            })));
            request.with_payload = WithPayloadInterface::Bool(false);
            let started = Instant::now();
            let got: Vec<u64> = shard
                .query(request)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter_map(|p| match p.id {
                    PointId::NumId(n) if n != q as u64 => Some(n),
                    PointId::NumId(_) | PointId::Uuid(_) => None,
                })
                .take(10)
                .collect();
            latency.push(started.elapsed().as_secs_f64() * 1e3);
            recall += got.iter().filter(|g| want.contains(g)).count() as f64 / 10.0;
        }
        rows.push(json!({
            "kept": kept.name(),
            "recall_at_10": recall / asked.len() as f64,
            "p50_ms": percentile(&mut latency, 0.5),
            "p95_ms": percentile(&mut latency, 0.95),
            "build_s": build_s,
        }));
    }
    // The shape vector as a first pass and the alignment as a rerank of its candidates.
    let shard = build(&scratch.join("rerank"), Kept::Shape, &all)?;
    for candidates in [50usize, 200, 1000] {
        let (mut latency, mut recall) = (Vec::new(), 0.0);
        for (&q, want) in asked.iter().zip(&truth) {
            let mut request = QueryRequest::new(candidates + 1);
            request.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                query: Kept::Shape.query(&all[q])?,
                using: Some("v".into()),
            })));
            request.with_payload = WithPayloadInterface::Bool(false);
            let started = Instant::now();
            let mut got: Vec<(i32, u64)> = shard
                .query(request)
                .map_err(|e| e.to_string())?
                .into_iter()
                .filter_map(|p| match p.id {
                    PointId::NumId(n) if n != q as u64 => Some(n),
                    PointId::NumId(_) | PointId::Uuid(_) => None,
                })
                .filter_map(|n| Some((align(&all[q], all.get(usize::try_from(n).ok()?)?), n)))
                .collect();
            got.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
            latency.push(started.elapsed().as_secs_f64() * 1e3);
            recall += got.iter().take(10).filter(|g| want.contains(&g.1)).count() as f64 / 10.0;
        }
        rows.push(json!({
            "kept": format!("shape_cosine_{candidates}_then_align"),
            "recall_at_10": recall / asked.len() as f64,
            "p50_ms": percentile(&mut latency, 0.5),
            "p95_ms": percentile(&mut latency, 0.95),
        }));
    }
    let report =
        json!({"stretches": all.len(), "window": WINDOW, "queries": asked.len(), "rows": rows});
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}
