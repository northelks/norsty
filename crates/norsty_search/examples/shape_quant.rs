//! Q5, quantization of the P&F shapes: the shapes collection rebuilt three ways in a scratch
//! folder (HNSW on f32, on int8 scalar quantization with rescoring, on binary quantization
//! with rescoring and oversampling), each searched with stored shapes as queries; recall@10
//! against brute force, p50/p95 latency, the build time and the size on disk.
//!
//! `cargo run --release -p norsty_search --example shape_quant -- SHARD SCRATCH [queries]`,
//! where SHARD is a copy of a `pnf_shapes.edge` folder (the example reads it, never writes
//! it, but loading a shard may touch its files: give it a copy). Prints JSON.

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use qdrant_edge::{
    EdgeConfig, EdgeShard, NamedQuery, PointId, PointInsertOperations, PointOperations,
    PointStructPersisted, QueryEnum, QueryRequest, ScoringQuery, ScrollRequest, UpdateOperation,
    VectorInternal, VectorPersisted, VectorStructInternal, VectorStructPersisted,
    WithPayloadInterface, WithVector,
};
use serde_json::{Value, json};

/// How a shard keeps its vectors.
#[derive(Debug, Clone, Copy)]
enum Kept {
    Float,
    Int8,
    Binary,
}

impl Kept {
    const fn name(self) -> &'static str {
        match self {
            Self::Float => "hnsw_f32",
            Self::Int8 => "hnsw_int8",
            Self::Binary => "hnsw_binary",
        }
    }

    fn quantization(self) -> Option<Value> {
        match self {
            Self::Float => None,
            Self::Int8 => {
                Some(json!({"scalar": {"type": "int8", "quantile": 0.99, "always_ram": true}}))
            }
            Self::Binary => Some(json!({"binary": {"always_ram": true}})),
        }
    }

    fn search_params(self) -> Option<Value> {
        match self {
            Self::Float => None,
            Self::Int8 => Some(json!({"quantization": {"rescore": true, "oversampling": 2.0}})),
            Self::Binary => Some(json!({"quantization": {"rescore": true, "oversampling": 3.0}})),
        }
    }
}

type Shape = (u64, i64, Vec<f32>);

fn read_shapes(dir: &Path) -> Result<Vec<Shape>, String> {
    let shard = EdgeShard::load(dir, None).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let mut offset = None;
    loop {
        let mut request = ScrollRequest::new();
        request.offset = offset;
        request.limit = Some(5000);
        request.with_payload = Some(WithPayloadInterface::Bool(true));
        request.with_vector = WithVector::Bool(true);
        let (records, next) = shard.scroll(request).map_err(|e| e.to_string())?;
        for record in records {
            let PointId::NumId(id) = record.id else { continue };
            let known_at = record
                .payload
                .as_ref()
                .and_then(|p| serde_json::to_value(p).ok())
                .and_then(|p| p["known_at"].as_i64())
                .unwrap_or(0);
            let vector = match record.vector {
                Some(VectorStructInternal::Named(mut named)) => match named.remove("dense") {
                    Some(VectorInternal::Dense(v)) => Some(v),
                    Some(VectorInternal::Sparse(_) | VectorInternal::MultiDense(_)) | None => None,
                },
                Some(VectorStructInternal::Single(v)) => Some(v),
                Some(VectorStructInternal::MultiDense(_)) | None => None,
            };
            if let Some(vector) = vector {
                out.push((id, known_at, vector));
            }
        }
        match next {
            Some(n) => offset = Some(n),
            None => break,
        }
    }
    Ok(out)
}

fn build(dir: &Path, kept: Kept, dim: usize, shapes: &[Shape]) -> Result<EdgeShard, String> {
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut params = json!({"size": dim, "distance": "Cosine"});
    if let Some(q) = kept.quantization() {
        params["quantization_config"] = q;
    }
    let mut config = EdgeConfig::default();
    config.vectors = HashMap::from([(
        "d".to_owned(),
        serde_json::from_value(params).map_err(|e| e.to_string())?,
    )]);
    let shard = EdgeShard::new(dir, config).map_err(|e| e.to_string())?;
    for part in shapes.chunks(10_000) {
        let batch = part
            .iter()
            .map(|(id, known_at, v)| {
                Ok(PointStructPersisted {
                    id: PointId::NumId(*id),
                    vector: VectorStructPersisted::Named(HashMap::from([(
                        "d".to_owned(),
                        VectorPersisted::Dense(v.clone()),
                    )])),
                    payload: Some(
                        serde_json::from_value(json!({"known_at": known_at}))
                            .map_err(|e| e.to_string())?,
                    ),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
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

fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| {
            let path = e.path();
            if path.is_dir() { size_of(&path) } else { e.metadata().map_or(0, |m| m.len()) }
        })
        .sum()
}

fn percentile(values: &mut [f64], p: f64) -> f64 {
    values.sort_by(f64::total_cmp);
    values[((values.len() as f64 - 1.0) * p).round() as usize]
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot / (norm(a) * norm(b)).max(f32::MIN_POSITIVE)
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = Path::new(args.first().ok_or("SHARD missing")?);
    let scratch = Path::new(args.get(1).ok_or("SCRATCH missing")?);
    let queries: usize = args.get(2).and_then(|n| n.parse().ok()).unwrap_or(200);
    let shapes = read_shapes(source)?;
    let dim = shapes.first().map_or(0, |s| s.2.len());
    eprintln!("{} shapes of {dim} dimensions", shapes.len());
    let cut = {
        let mut times: Vec<i64> = shapes.iter().map(|s| s.1).collect();
        times.sort_unstable();
        times[times.len() / 2]
    };
    let step = (shapes.len() / queries).max(1);
    let asked: Vec<&Shape> = shapes.iter().step_by(step).take(queries).collect();
    let mut truth: Vec<(Vec<u64>, Vec<u64>)> = Vec::new();
    let mut brute = Vec::new();
    for q in &asked {
        let started = Instant::now();
        let top = |filtered: bool| {
            let mut scored: Vec<(f32, u64)> = shapes
                .iter()
                .filter(|s| !filtered || s.1 <= cut)
                .map(|s| (cosine(&q.2, &s.2), s.0))
                .collect();
            scored.sort_by(|a, b| b.0.total_cmp(&a.0));
            scored.iter().take(10).map(|s| s.1).collect::<Vec<u64>>()
        };
        truth.push((top(false), top(true)));
        brute.push(started.elapsed().as_secs_f64() * 1e3 / 2.0);
    }
    let mut rows = vec![
        json!({"kept": "brute_force", "p50_ms": percentile(&mut brute, 0.5), "p95_ms": percentile(&mut brute, 0.95)}),
    ];
    for kept in [Kept::Float, Kept::Int8, Kept::Binary] {
        let dir = scratch.join(kept.name());
        let started = Instant::now();
        let shard = build(&dir, kept, dim, &shapes)?;
        let build_s = started.elapsed().as_secs_f64();
        let (mut latency, mut recall, mut recall_cut) = (Vec::new(), 0.0, 0.0);
        for (q, (all, before)) in asked.iter().zip(&truth) {
            for filtered in [false, true] {
                let mut request = QueryRequest::new(10);
                request.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                    query: VectorInternal::Dense(q.2.clone()),
                    using: Some("d".into()),
                })));
                if filtered {
                    request.filter = Some(
                        serde_json::from_value(
                            json!({"must": [{"key": "known_at", "range": {"lte": cut}}]}),
                        )
                        .map_err(|e| e.to_string())?,
                    );
                }
                if let Some(p) = kept.search_params() {
                    request.params = Some(serde_json::from_value(p).map_err(|e| e.to_string())?);
                }
                request.with_payload = WithPayloadInterface::Bool(false);
                let started = Instant::now();
                let got: Vec<u64> = shard
                    .query(request)
                    .map_err(|e| e.to_string())?
                    .into_iter()
                    .filter_map(|p| match p.id {
                        PointId::NumId(n) => Some(n),
                        PointId::Uuid(_) => None,
                    })
                    .collect();
                latency.push(started.elapsed().as_secs_f64() * 1e3);
                let want = if filtered { before } else { all };
                let hit = got.iter().filter(|g| want.contains(g)).count() as f64 / 10.0;
                if filtered {
                    recall_cut += hit;
                } else {
                    recall += hit;
                }
            }
        }
        let n = asked.len() as f64;
        rows.push(json!({
            "kept": kept.name(),
            "recall_at_10": recall / n,
            "recall_at_10_half_history": recall_cut / n,
            "p50_ms": percentile(&mut latency, 0.5),
            "p95_ms": percentile(&mut latency, 0.95),
            "build_s": build_s,
            "disk_mb": size_of(&dir) as f64 / 1e6,
        }));
    }
    let report = json!({"shapes": shapes.len(), "dim": dim, "queries": asked.len(), "rows": rows});
    println!("{}", serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?);
    Ok(())
}
