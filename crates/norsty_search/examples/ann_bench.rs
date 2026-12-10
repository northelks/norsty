//! QE7, the benchmark: approximate nearest neighbours under a time filter on the news
//! vectors. Brute force (the truth) against Qdrant Edge HNSW (f32) and Edge HNSW with int8
//! quantization and rescoring; recall@10 and p50/p95 latency with `as_of` in different
//! years (the tighter the cut, the harder for an ANN index).
//!
//! `cargo run --release -p norsty_search --example ann_bench -- data /tmp/bench [queries]`
//! (reads `news_index.db`, builds two shards in the scratch folder, prints JSON).

use std::collections::HashMap;
use std::time::Instant;

use qdrant_edge::{
    EdgeConfig, EdgeShard, NamedQuery, PointId, PointInsertOperations, PointOperations,
    PointStructPersisted, QueryEnum, QueryRequest, ScoringQuery, UpdateOperation, VectorInternal,
    VectorPersisted, VectorStructPersisted, WithPayloadInterface,
};
use serde_json::json;

fn f16(h: u16) -> f32 {
    half::f16::from_bits(h).to_f32()
}

fn unit(v: &mut [f32]) {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if n > 0.0 {
        v.iter_mut().for_each(|x| *x /= n);
    }
}

fn shard(dir: &std::path::Path, int8: bool) -> EdgeShard {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    let mut c = EdgeConfig::default();
    let mut p = json!({"size": 384, "distance": "Cosine"});
    if int8 {
        p["quantization_config"] =
            json!({"scalar": {"type": "int8", "quantile": 0.99, "always_ram": true}});
    }
    c.vectors = HashMap::from([("d".to_string(), serde_json::from_value(p).unwrap())]);
    let s = EdgeShard::new(dir, c).unwrap();
    s.update(UpdateOperation::FieldIndexOperation(qdrant_edge::FieldIndexOperations::CreateIndex(
        qdrant_edge::CreateIndex {
            field_name: "t".parse().unwrap(),
            field_schema: Some(serde_json::from_value(json!("integer")).unwrap()),
        },
    )))
    .unwrap();
    s
}

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(f64::total_cmp);
    v[((v.len() as f64 - 1.0) * p).round() as usize]
}

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let data = std::path::PathBuf::from(a.first().map_or("data", String::as_str));
    let scratch = std::path::PathBuf::from(a.get(1).map_or("/tmp/ann-bench", String::as_str));
    let nq: usize = a.get(2).and_then(|x| x.parse().ok()).unwrap_or(200);
    let db = rusqlite::Connection::open_with_flags(
        data.join("news_index.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    let mut st = db.prepare("SELECT e.id, i.available_at, e.vec FROM emb e JOIN items i ON i.id = e.id ORDER BY e.id").unwrap();
    let pts: Vec<(u64, i64, Vec<f32>)> = st
        .query_map([], |r| {
            Ok((r.get::<_, i64>(0)? as u64, r.get::<_, i64>(1)?, r.get::<_, Vec<u8>>(2)?))
        })
        .unwrap()
        .flatten()
        .map(|(id, t, b)| {
            let mut v: Vec<f32> =
                b.as_chunks::<2>().0.iter().map(|c| f16(u16::from_le_bytes(*c))).collect();
            unit(&mut v);
            (id, t, v)
        })
        .collect();
    eprintln!("{} vectors", pts.len());
    let t0 = Instant::now();
    let shards = [
        ("edge_hnsw_f32", shard(&scratch.join("f32"), false)),
        ("edge_hnsw_int8", shard(&scratch.join("int8"), true)),
    ];
    for (_, s) in &shards {
        for part in pts.chunks(10_000) {
            let batch = part
                .iter()
                .map(|(id, t, v)| PointStructPersisted {
                    id: PointId::NumId(*id),
                    vector: VectorStructPersisted::Named(HashMap::from([(
                        "d".to_string(),
                        VectorPersisted::Dense(v.clone()),
                    )])),
                    payload: Some(serde_json::from_value(json!({"t": t})).unwrap()),
                })
                .collect();
            s.update(UpdateOperation::PointOperation(PointOperations::UpsertPoints(
                PointInsertOperations::PointsList(batch),
            )))
            .unwrap();
        }
        s.flush().unwrap();
        while s.optimize().unwrap() {}
    }
    let build_s = t0.elapsed().as_secs_f64();
    // Cuts in different years; queries are stored vectors from before each cut.
    let (lo, hi) = (pts.iter().map(|p| p.1).min().unwrap(), pts.iter().map(|p| p.1).max().unwrap());
    let cuts: Vec<i64> = (1..=4).map(|i| lo + (hi - lo) * i / 4).collect();
    let mut out = Vec::new();
    for cut in cuts {
        let before: Vec<&(u64, i64, Vec<f32>)> = pts.iter().filter(|p| p.1 <= cut).collect();
        let step = (before.len() / nq).max(1);
        let queries: Vec<&Vec<f32>> = before.iter().step_by(step).take(nq).map(|p| &p.2).collect();
        let mut lat: HashMap<&str, Vec<f64>> = HashMap::new();
        let mut rec: HashMap<&str, f64> = HashMap::new();
        for q in &queries {
            let t = Instant::now();
            let mut s: Vec<(f32, u64)> = before
                .iter()
                .map(|p| (p.2.iter().zip(q.iter()).map(|(a, b)| a * b).sum(), p.0))
                .collect();
            s.sort_by(|a, b| b.0.total_cmp(&a.0));
            let truth: Vec<u64> = s.iter().take(10).map(|x| x.1).collect();
            lat.entry("brute_force").or_default().push(t.elapsed().as_secs_f64() * 1e3);
            for (name, sh) in &shards {
                let mut r = QueryRequest::new(10);
                r.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                    query: VectorInternal::Dense((*q).clone()),
                    using: Some("d".into()),
                })));
                r.filter = Some(
                    serde_json::from_value(json!({"must": [{"key": "t", "range": {"lte": cut}}]}))
                        .unwrap(),
                );
                r.with_payload = WithPayloadInterface::Bool(false);
                if *name == "edge_hnsw_int8" {
                    r.params = Some(
                        serde_json::from_value(
                            json!({"quantization": {"rescore": true, "oversampling": 2.0}}),
                        )
                        .unwrap(),
                    );
                }
                let t = Instant::now();
                let got: Vec<u64> = sh
                    .query(r)
                    .unwrap()
                    .into_iter()
                    .filter_map(|p| match p.id {
                        PointId::NumId(n) => Some(n),
                        PointId::Uuid(_) => None,
                    })
                    .collect();
                lat.entry(name).or_default().push(t.elapsed().as_secs_f64() * 1e3);
                *rec.entry(name).or_default() +=
                    got.iter().filter(|g| truth.contains(g)).count() as f64 / 10.0;
            }
        }
        let n = queries.len() as f64;
        let row = |name: &str| {
            let mut l = lat[name].clone();
            json!({"recall_at_10": rec.get(name).map_or(1.0, |r| (r / n * 1000.0).round() / 1000.0),
                "p50_ms": (pct(&mut l, 0.5) * 100.0).round() / 100.0, "p95_ms": (pct(&mut l, 0.95) * 100.0).round() / 100.0})
        };
        out.push(json!({
            "as_of": jiff::Timestamp::from_second(cut).unwrap().to_string(),
            "points_before_cut": before.len(), "queries": queries.len(),
            "brute_force": row("brute_force"), "edge_hnsw_f32": row("edge_hnsw_f32"), "edge_hnsw_int8": row("edge_hnsw_int8"),
        }));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"vectors": pts.len(), "build_s": (build_s * 10.0).round() / 10.0, "cuts": out})
        )
        .unwrap()
    );
}
