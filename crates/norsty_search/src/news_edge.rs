//! The news on Qdrant Edge (QE3, plan 9.9): one shard `data/vectors/news.edge` with a dense
//! vector (BGE-small, cosine, int8 scalar quantization with rescoring) for the items that
//! have an embedding and a sparse `bm25` vector (Edge's own BM25, IDF in the index) for every
//! item; payload `available_at` (integer index) and `symbols` (keyword index). The items
//! themselves stay in `news_index.db`; the shard is rebuilt from it (`norsty search build`).
//!
//! It replaces the `tantivy` full-text index and the dense scan that stopped at 50,000
//! vectors: both searches are filtered by the window and the symbol inside the shard.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use qdrant_edge::bm25_embed::{EdgeBm25, EdgeBm25Config};
use qdrant_edge::{
    CreateIndex, EdgeConfig, EdgeShard, FieldIndexOperations, NamedQuery, PointId,
    PointInsertOperations, PointOperations, PointStructPersisted, QueryEnum, QueryRequest,
    ScoringQuery, SearchParams, UpdateOperation, VectorInternal, VectorPersisted,
    VectorStructPersisted, WithPayloadInterface,
};
use serde_json::{Value, json};

use crate::{SearchError, ix};

const DENSE: &str = "dense";
const SPARSE: &str = "bm25";

pub struct NewsEdge {
    shard: EdgeShard,
    bm25: EdgeBm25,
    dir: PathBuf,
}

impl std::fmt::Debug for NewsEdge {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewsEdge").field("dir", &self.dir).finish_non_exhaustive()
    }
}

fn config(dim: usize) -> Result<EdgeConfig, SearchError> {
    let mut c = EdgeConfig::default();
    c.vectors = HashMap::from([(
        DENSE.to_string(),
        serde_json::from_value(json!({
            "size": dim, "distance": "Cosine",
            "quantization_config": {"scalar": {"type": "int8", "quantile": 0.99, "always_ram": true}}
        }))
        .map_err(ix)?,
    )]);
    c.sparse_vectors = HashMap::from([(
        SPARSE.to_string(),
        serde_json::from_value(json!({"modifier": "idf"})).map_err(ix)?,
    )]);
    Ok(c)
}

/// How a shard came to be open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opened {
    /// It opened (new and empty, or as it was left).
    Opened,
    /// It failed to open, was moved aside and an empty one took its place.
    Replaced,
}

impl NewsEdge {
    /// Opens the shard in `dir`; one that fails to open is moved aside and an empty one
    /// takes its place, loudly (the caller fills it again from SQLite).
    pub fn open_or_replace(dir: &Path, dim: usize) -> Result<(Self, Opened), SearchError> {
        match Self::open(dir, dim) {
            Ok(shard) => Ok((shard, Opened::Opened)),
            Err(error) => {
                crate::move_aside(dir, &error)?;
                Ok((Self::open(dir, dim)?, Opened::Replaced))
            }
        }
    }

    /// Opens (or creates) the shard in `dir`.
    pub fn open(dir: &Path, dim: usize) -> Result<Self, SearchError> {
        std::fs::create_dir_all(dir).map_err(ix)?;
        let fresh = std::fs::read_dir(dir).map(|mut d| d.next().is_none()).unwrap_or(true);
        let c = config(dim)?;
        let shard = if fresh { EdgeShard::new(dir, c) } else { EdgeShard::load(dir, Some(c)) }
            .map_err(ix)?;
        if fresh {
            for (field, schema) in [("available_at", "integer"), ("symbols", "keyword")] {
                shard
                    .update(UpdateOperation::FieldIndexOperation(
                        FieldIndexOperations::CreateIndex(CreateIndex {
                            field_name: field
                                .parse()
                                .map_err(|_| ix(format!("bad field {field}")))?,
                            field_schema: Some(serde_json::from_value(json!(schema)).map_err(ix)?),
                        }),
                    ))
                    .map_err(ix)?;
            }
        }
        let bm25 = EdgeBm25::new(EdgeBm25Config::default()).map_err(|e| ix(e.to_string()))?;
        Ok(Self { shard, bm25, dir: dir.to_path_buf() })
    }

    fn mark(&self) -> PathBuf {
        self.dir.join("built.txt")
    }

    /// The last item id put in the shard.
    pub fn last_built(&self) -> i64 {
        std::fs::read_to_string(self.mark()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
    }

    /// Adds items (id, available_at, symbols, text, the embedding when there is one).
    pub fn add(
        &self,
        items: Vec<(i64, i64, Vec<String>, String, Option<Vec<f32>>)>,
    ) -> Result<usize, SearchError> {
        let n = items.len();
        let Some(last) = items.iter().map(|i| i.0).max() else { return Ok(0) };
        let pts = items
            .into_iter()
            .map(|(id, at, syms, text, dense)| {
                let sv = self.bm25.embed_document(&text);
                let mut v = HashMap::from([(SPARSE.to_string(), VectorPersisted::Sparse(sv))]);
                if let Some(d) = dense {
                    v.insert(DENSE.to_string(), VectorPersisted::Dense(d));
                }
                Ok(PointStructPersisted {
                    id: PointId::NumId(u64::try_from(id).unwrap_or(0)),
                    vector: VectorStructPersisted::Named(v),
                    payload: Some(
                        serde_json::from_value(json!({"available_at": at, "symbols": syms}))
                            .map_err(ix)?,
                    ),
                })
            })
            .collect::<Result<Vec<_>, SearchError>>()?;
        self.shard
            .update(UpdateOperation::PointOperation(PointOperations::UpsertPoints(
                PointInsertOperations::PointsList(pts),
            )))
            .map_err(ix)?;
        self.shard.flush().map_err(ix)?;
        std::fs::write(self.mark(), last.max(self.last_built()).to_string()).map_err(ix)?;
        Ok(n)
    }

    /// The optimiser after a bulk load.
    pub fn optimize(&self) -> Result<bool, SearchError> {
        self.shard.optimize().map_err(ix)
    }

    fn filter(symbol: &str, lo: i64, cut: i64) -> Result<qdrant_edge::Filter, SearchError> {
        let mut must = vec![json!({"key": "available_at", "range": {"gte": lo, "lte": cut}})];
        if !symbol.is_empty() {
            must.push(json!({"key": "symbols", "match": {"value": symbol}}));
        }
        serde_json::from_value(json!({"must": must})).map_err(ix)
    }

    fn ids(
        &self,
        query: VectorInternal,
        using: &str,
        symbol: &str,
        lo: i64,
        cut: i64,
        k: usize,
    ) -> Result<Vec<u64>, SearchError> {
        let mut r = QueryRequest::new(k);
        r.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
            query,
            using: Some(using.into()),
        })));
        r.filter = Some(Self::filter(symbol, lo, cut)?);
        r.with_payload = WithPayloadInterface::Bool(true);
        if using == DENSE {
            r.params = Some(
                serde_json::from_value::<SearchParams>(
                    json!({"quantization": {"rescore": true, "oversampling": 2.0}}),
                )
                .map_err(ix)?,
            );
        }
        let hits = self.shard.query(r).map_err(ix)?;
        // The last guard: whatever came back, nothing available after `cut`.
        Ok(hits
            .into_iter()
            .filter(|p| {
                p.payload
                    .as_ref()
                    .and_then(|x| serde_json::to_value(x).ok())
                    .and_then(|v: Value| v["available_at"].as_i64())
                    .is_some_and(|t| t <= cut && t >= lo)
            })
            .filter_map(|p| match p.id {
                PointId::NumId(n) => Some(n),
                PointId::Uuid(_) => None,
            })
            .collect())
    }

    /// BM25 ids in the window (of `symbol` when given), best first.
    pub fn bm25(
        &self,
        q: &str,
        symbol: &str,
        lo: i64,
        cut: i64,
        k: usize,
    ) -> Result<Vec<u64>, SearchError> {
        let sv = self.bm25.embed_query(q);
        if sv.indices.is_empty() {
            return Ok(Vec::new());
        }
        self.ids(VectorInternal::Sparse(sv), SPARSE, symbol, lo, cut, k)
    }

    /// Dense ids in the window (of `symbol` when given), nearest first.
    pub fn dense(
        &self,
        v: Vec<f32>,
        symbol: &str,
        lo: i64,
        cut: i64,
        k: usize,
    ) -> Result<Vec<u64>, SearchError> {
        self.ids(VectorInternal::Dense(v), DENSE, symbol, lo, cut, k)
    }

    pub fn count(&self) -> Result<usize, SearchError> {
        self.shard.count(qdrant_edge::CountRequest::new()).map_err(ix)
    }
}
