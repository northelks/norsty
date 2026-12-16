//! The vector index (QE1, plan 9.7: Qdrant Edge brought back 2026-11-28; the only backend
//! since QE16, 2026-12-01): [`EdgeIndex`], Qdrant Edge in process, one shard per
//! collection under `data/vectors/<name>.edge`, a named dense vector `dense` (cosine) and
//! the payload with an integer `known_at`.
//!
//! Time in the index (Q2): every query carries `as_of`; the shard filters
//! `known_at <= as_of` *inside* the search, and the last guard drops anything that still
//! got through and counts it in [`VectorIndex::leaked`] (it must stay 0). A point's own
//! later facts obey the same rule (plan R1): a payload field `x` that carries `x_known_at`
//! (the outcome of a stretch, known only when its columns closed) is cut from a hit when
//! `x_known_at` is after `as_of`, so no caller can show it by mistake. A backtest asks
//! with `exact: true` so a rerun gives the same answer. The truth stays in Parquet and
//! SQLite: a shard that fails to open is moved aside and an empty one takes its
//! place, loudly, and `norsty search reindex` (or the collection's owner) fills it again.

use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{Map, Value, json};

use crate::{SearchError, ix};

/// A point: an id (blake3 of its natural key), a vector, when it became known, a payload.
#[derive(Debug, Clone)]
pub struct VPoint {
    pub id: u64,
    pub vector: Vec<f32>,
    pub known_at: i64,
    pub payload: Map<String, Value>,
}

/// A query: the vector, the moment, exact payload matches, how many, exact search.
#[derive(Debug, Clone)]
pub struct VQuery {
    pub vector: Vec<f32>,
    pub as_of: i64,
    pub must: Vec<(String, Value)>,
    pub k: usize,
    pub exact: bool,
    /// Only points known from this moment on (the `since..as_of` window).
    pub since: Option<i64>,
    /// Exact payload matches that rule a point out.
    pub must_not: Vec<(String, Value)>,
}

impl VQuery {
    /// A plain query: nearest to `vector` known by `as_of`.
    pub fn new(vector: Vec<f32>, as_of: i64, k: usize) -> Self {
        Self { vector, as_of, must: Vec::new(), k, exact: false, since: None, must_not: Vec::new() }
    }

    /// Whether a point passes the time window and the payload conditions.
    pub fn admits(&self, known_at: i64, payload: &Value) -> bool {
        known_at <= self.as_of
            && self.since.is_none_or(|s| known_at >= s)
            && self.must.iter().all(|(k, v)| &payload[k] == v)
            && !self.must_not.iter().any(|(k, v)| &payload[k] == v)
    }
}

#[derive(Debug, Clone)]
pub struct VHit {
    pub id: u64,
    pub score: f32,
    pub payload: Value,
}

pub trait VectorIndex: Send + Sync + std::fmt::Debug {
    fn backend(&self) -> &'static str;
    fn upsert(&self, points: Vec<VPoint>) -> Result<(), SearchError>;
    fn delete(&self, ids: &[u64]) -> Result<(), SearchError>;
    fn query(&self, q: &VQuery) -> Result<Vec<VHit>, SearchError>;
    fn count(&self) -> Result<usize, SearchError>;
    /// Points the last guard dropped because they were known after `as_of` (stays 0).
    fn leaked(&self) -> u64;
    /// Every point (vector, `known_at` and payload), oldest id first.
    fn all(&self) -> Result<Vec<VPoint>, SearchError>;
    /// Points by id, at any moment (a recommendation may like an old point).
    fn get(&self, ids: &[u64]) -> Result<Vec<VPoint>, SearchError>;
    /// A [`Search`], run by the index's own query engine.
    fn search(&self, s: &Search) -> Result<Vec<VHit>, SearchError>;
    /// The newest points that pass a query's window and conditions (no vectors).
    fn recent(&self, q: &VQuery) -> Result<Vec<VPoint>, SearchError>;
    /// The same with their vectors.
    fn recent_with_vectors(&self, q: &VQuery) -> Result<Vec<VPoint>, SearchError>;
    /// Counts of a payload field's values among a query's points.
    fn facets(&self, q: &VQuery, field: &str) -> Result<Vec<(Value, usize)>, SearchError>;
    /// The optimiser after a bulk load (Edge has no background one); `false` when there
    /// was nothing to do.
    fn optimize(&self) -> Result<bool, SearchError> {
        Ok(false)
    }
}

/// A natural key as a point id.
pub fn point_id(key: &str) -> u64 {
    let h = blake3::hash(key.as_bytes());
    u64::from_le_bytes(h.as_bytes()[..8].try_into().unwrap_or_default())
}

/// The last guard: whatever the backend returned, nothing known after `as_of` passes, and
/// no field of a hit that became known after `as_of` either ([`mask_later`]).
fn guard(hits: Vec<VHit>, as_of: i64, leaked: &AtomicU64) -> Vec<VHit> {
    let n = hits.len();
    let out: Vec<VHit> = hits
        .into_iter()
        .filter(|h| h.payload["known_at"].as_i64().is_some_and(|t| t <= as_of))
        .map(|mut h| {
            if let Value::Object(payload) = &mut h.payload {
                mask_later(payload, as_of);
            }
            h
        })
        .collect();
    leaked.fetch_add((n - out.len()) as u64, Ordering::Relaxed);
    out
}

/// Cuts every field `x` whose `x_known_at` is after `as_of`, with its stamp: the outcome of
/// a stretch is a fact of the moment its columns closed, not of the stretch's own moment.
/// A stamp that is not a number hides its field too.
pub fn mask_later(payload: &mut Map<String, Value>, as_of: i64) {
    let later: Vec<String> = payload
        .iter()
        .filter_map(|(key, value)| {
            let field = key.strip_suffix("_known_at")?;
            (!value.as_i64().is_some_and(|t| t <= as_of)).then(|| field.to_owned())
        })
        .collect();
    for field in later {
        payload.remove(&field);
        payload.remove(&format!("{field}_known_at"));
    }
}

fn cos(a: &[f32], b: &[f32]) -> f32 {
    let (mut d, mut na, mut nb) = (0.0f32, 0.0f32, 0.0f32);
    for (x, y) in a.iter().zip(b) {
        d += x * y;
        na += x * x;
        nb += y * y;
    }
    if na == 0.0 || nb == 0.0 { 0.0 } else { d / (na.sqrt() * nb.sqrt()) }
}

// ── Qdrant Edge ─────────────────────────────────────────────────────────────

pub use edge::EdgeIndex;

mod edge {
    use std::collections::HashMap;

    use qdrant_edge::bm25_embed::{EdgeBm25, EdgeBm25Config};
    use qdrant_edge::{
        ContextPair, CreateIndex, DecayKind, Direction, DiscoverQuery, Distance, EdgeConfig,
        EdgeShard, EdgeVectorParams, Expression, FacetRequest, FacetValue, FieldIndexOperations,
        Filter, Formula, Fusion, Mmr, NamedQuery, OrderBy, PointId, PointInsertOperations,
        PointOperations, PointStructPersisted, Prefetch, QueryEnum, QueryRequest, RecommendQuery,
        RetrieveRequest, ScoredPoint, ScoringQuery, SearchParams, UpdateOperation, VectorInternal,
        VectorPersisted, VectorStructInternal, VectorStructPersisted, WithPayloadInterface,
        WithVector,
    };

    use super::*;

    const DENSE: &str = "dense";
    const SPARSE: &str = "bm25";

    pub struct EdgeIndex {
        shard: EdgeShard,
        bm25: EdgeBm25,
        leaked: AtomicU64,
    }

    impl std::fmt::Debug for EdgeIndex {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("EdgeIndex")
        }
    }

    fn id_of(id: &PointId) -> Option<u64> {
        match id {
            PointId::NumId(n) => Some(*n),
            PointId::Uuid(_) => None,
        }
    }

    fn payload_of(payload: Option<qdrant_edge::Payload>) -> Value {
        payload.and_then(|x| serde_json::to_value(x).ok()).unwrap_or(Value::Null)
    }

    fn dense_of(vector: Option<VectorStructInternal>) -> Vec<f32> {
        match vector {
            Some(VectorStructInternal::Named(mut named)) => match named.remove(DENSE) {
                Some(VectorInternal::Dense(v)) => v,
                Some(VectorInternal::Sparse(_) | VectorInternal::MultiDense(_)) | None => {
                    Vec::new()
                }
            },
            Some(VectorStructInternal::Single(v)) => v,
            Some(VectorStructInternal::MultiDense(_)) | None => Vec::new(),
        }
    }

    fn create_index(shard: &EdgeShard, field: &str, schema: &str) -> Result<(), SearchError> {
        shard
            .update(UpdateOperation::FieldIndexOperation(FieldIndexOperations::CreateIndex(
                CreateIndex {
                    field_name: field.parse().map_err(|_| ix(format!("bad field {field}")))?,
                    field_schema: Some(serde_json::from_value(json!(schema)).map_err(ix)?),
                },
            )))
            .map_err(ix)?;
        Ok(())
    }

    impl EdgeIndex {
        /// Opens (or creates) the shard in `dir` for `dim`-dimensional cosine vectors, a
        /// sparse BM25 vector of the payload's `text` and an integer index on `known_at`.
        pub fn open(dir: &Path, dim: usize) -> Result<Self, SearchError> {
            std::fs::create_dir_all(dir).map_err(ix)?;
            let mut c = EdgeConfig::default();
            #[expect(deprecated, reason = "the struct literal names every field, as the rules ask")]
            let p = EdgeVectorParams {
                size: dim,
                distance: Distance::Cosine,
                quantization_config: None,
                multivector_config: None,
                datatype: None,
                on_disk: None,
                memory: None,
                hnsw_config: None,
            };
            c.vectors = HashMap::from([(DENSE.to_string(), p)]);
            c.sparse_vectors = HashMap::from([(
                SPARSE.to_string(),
                serde_json::from_value(json!({"modifier": "idf"})).map_err(ix)?,
            )]);
            let fresh = std::fs::read_dir(dir).map(|mut d| d.next().is_none()).unwrap_or(true);
            let shard = if fresh { EdgeShard::new(dir, c) } else { EdgeShard::load(dir, Some(c)) }
                .map_err(ix)?;
            if fresh {
                create_index(&shard, "known_at", "integer")?;
            }
            let bm25 = EdgeBm25::new(EdgeBm25Config::default()).map_err(|e| ix(e.to_string()))?;
            Ok(Self { shard, bm25, leaked: AtomicU64::new(0) })
        }

        /// The optimiser, run as a low-priority job (Edge has no background thread).
        pub fn optimize(&self) -> Result<bool, SearchError> {
            self.shard.optimize().map_err(ix)
        }

        /// The window and the payload conditions as an Edge filter.
        fn filter(
            as_of: i64,
            since: Option<i64>,
            must: &[(String, Value)],
            must_not: &[(String, Value)],
            without: &[u64],
        ) -> Result<Filter, SearchError> {
            let mut range = json!({"lte": as_of});
            if let Some(s) = since {
                range["gte"] = json!(s);
            }
            let mut all = vec![json!({"key": "known_at", "range": range})];
            for (k, v) in must {
                all.push(json!({"key": k, "match": {"value": v}}));
            }
            let mut none: Vec<Value> =
                must_not.iter().map(|(k, v)| json!({"key": k, "match": {"value": v}})).collect();
            if !without.is_empty() {
                none.push(json!({"has_id": without}));
            }
            serde_json::from_value(json!({"must": all, "must_not": none})).map_err(ix)
        }

        fn params(exact: bool) -> Option<SearchParams> {
            exact.then(|| SearchParams { exact: true, ..SearchParams::default() })
        }

        fn hits(&self, points: Vec<ScoredPoint>, as_of: i64) -> Vec<VHit> {
            let hits = points
                .into_iter()
                .filter_map(|p| {
                    Some(VHit { id: id_of(&p.id)?, score: p.score, payload: payload_of(p.payload) })
                })
                .collect();
            guard(hits, as_of, &self.leaked)
        }

        /// The dense vectors of points, by id (any moment: liking an old point is fine).
        fn vectors(&self, ids: &[u64]) -> Result<Vec<Vec<f32>>, SearchError> {
            let records = self
                .shard
                .retrieve(RetrieveRequest {
                    point_ids: ids.iter().map(|i| PointId::NumId(*i)).collect(),
                    with_payload: Some(WithPayloadInterface::Bool(false)),
                    with_vector: Some(WithVector::Selector(vec![DENSE.into()])),
                })
                .map_err(ix)?;
            Ok(records.into_iter().map(|r| dense_of(r.vector)).filter(|v| !v.is_empty()).collect())
        }

        /// What a stage scores by: the vector, a recommendation from liked and disliked
        /// points, the words, the two fused by RRF, or the newest first.
        fn base(
            &self,
            s: &Search,
            filter: &Filter,
            pool: usize,
        ) -> Result<(ScoringQuery, Vec<Prefetch>), SearchError> {
            let like = |vector: VectorInternal| {
                ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                    query: vector,
                    using: Some(DENSE.into()),
                }))
            };
            let dense = if s.like.is_empty() {
                s.vector.clone().map(|v| like(VectorInternal::Dense(v)))
            } else if let Some(target) = s.vector.clone().filter(|_| !s.unlike.is_empty()) {
                // Discovery: near the target, on the liked side of every liked/disliked pair.
                let positives = self.vectors(&s.like)?;
                let negatives = self.vectors(&s.unlike)?;
                let pairs: Vec<ContextPair<VectorInternal>> = positives
                    .iter()
                    .flat_map(|p| negatives.iter().map(move |n| (p, n)))
                    .take(DISCOVERY_PAIRS)
                    .map(|(p, n)| ContextPair {
                        positive: VectorInternal::Dense(p.clone()),
                        negative: VectorInternal::Dense(n.clone()),
                    })
                    .collect();
                Some(ScoringQuery::Vector(QueryEnum::Discover(NamedQuery {
                    query: DiscoverQuery { target: VectorInternal::Dense(target), pairs },
                    using: Some(DENSE.into()),
                })))
            } else {
                let positives = self.vectors(&s.like)?;
                let negatives = self.vectors(&s.unlike)?;
                (!positives.is_empty()).then(|| {
                    ScoringQuery::Vector(QueryEnum::RecommendBestScore(NamedQuery {
                        query: RecommendQuery {
                            positives: positives.into_iter().map(VectorInternal::Dense).collect(),
                            negatives: negatives.into_iter().map(VectorInternal::Dense).collect(),
                        },
                        using: Some(DENSE.into()),
                    }))
                })
            };
            let words = s
                .text
                .as_ref()
                .map(|t| self.bm25.embed_query(t))
                .filter(|v| !v.indices.is_empty())
                .map(|v| {
                    ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                        query: VectorInternal::Sparse(v),
                        using: Some(SPARSE.into()),
                    }))
                });
            let stage = |query: ScoringQuery| Prefetch {
                prefetches: Vec::new(),
                query: Some(query),
                limit: pool,
                params: Self::params(s.exact),
                filter: Some(filter.clone()),
                score_threshold: None,
            };
            Ok(match (dense, words) {
                (Some(d), Some(w)) => (
                    ScoringQuery::Fusion(Fusion::Rrf { k: 60, weights: None }),
                    vec![stage(d), stage(w)],
                ),
                (Some(q), None) | (None, Some(q)) => (q, Vec::new()),
                (None, None) => (
                    ScoringQuery::OrderBy(OrderBy {
                        key: "known_at".parse().map_err(|_| ix("known_at"))?,
                        direction: Some(Direction::Desc),
                        start_from: None,
                    }),
                    Vec::new(),
                ),
            })
        }

        /// Runs a [`Search`] as one Edge query.
        pub(super) fn run(&self, s: &Search) -> Result<Vec<VHit>, SearchError> {
            let pool = (s.k * 4).max(64);
            let mut without = s.like.clone();
            without.extend(&s.unlike);
            let filter = Self::filter(s.as_of, s.since, &s.must, &s.must_not, &without)?;
            let (mut query, mut prefetches) = self.base(s, &filter, pool)?;
            let wrap = |query: ScoringQuery, prefetches: Vec<Prefetch>| Prefetch {
                prefetches,
                query: Some(query),
                limit: pool,
                params: Self::params(s.exact),
                filter: Some(filter.clone()),
                score_threshold: None,
            };
            // Recency: score × (0.3 + 0.7 · 0.5^(age / half-life)), age from `as_of`.
            if let Some(half_life) = s.half_life.filter(|h| *h > 0) {
                let decay = Expression::Decay {
                    kind: DecayKind::Exp,
                    x: Box::new(Expression::Variable("known_at".into())),
                    target: Some(Box::new(Expression::Constant(s.as_of as f32))),
                    midpoint: Some(0.5),
                    scale: Some(half_life as f32),
                };
                let formula = Expression::Mult(vec![
                    Expression::Variable("$score".into()),
                    Expression::Sum(vec![
                        Expression::Constant(0.3),
                        Expression::Mult(vec![Expression::Constant(0.7), decay]),
                    ]),
                ]);
                let parsed =
                    Formula { formula, defaults: HashMap::new() }.try_into().map_err(ix)?;
                prefetches = vec![wrap(query, prefetches)];
                query = ScoringQuery::Formula(parsed);
            }
            // Diversity: maximal marginal relevance against the query vector.
            if let Some(lambda) = s.mmr {
                let vector = s.vector.clone().ok_or_else(|| ix("MMR needs a query vector"))?;
                prefetches = vec![wrap(query, prefetches)];
                query = ScoringQuery::Mmr(Mmr {
                    vector: VectorInternal::Dense(vector),
                    using: DENSE.into(),
                    lambda: lambda.into(),
                    candidates_limit: pool,
                });
            }
            let mut request = QueryRequest::new(if s.group_by.is_some() { pool } else { s.k });
            request.prefetches = prefetches;
            request.query = Some(query);
            request.filter = Some(filter);
            request.score_threshold = s.threshold;
            request.params = Self::params(s.exact);
            request.with_payload = WithPayloadInterface::Bool(true);
            let points = self.shard.query(request).map_err(ix)?;
            let mut hits = self.hits(points, s.as_of);
            if let Some(field) = &s.group_by {
                let mut seen = std::collections::HashSet::new();
                hits.retain(|h| {
                    seen.insert(h.payload.get(field).map(Value::to_string).unwrap_or_default())
                });
                hits.truncate(s.k);
            }
            Ok(hits)
        }

        /// The newest points that pass a query's window and conditions, with vectors.
        pub(super) fn newest(
            &self,
            q: &VQuery,
            with_vector: bool,
        ) -> Result<Vec<VPoint>, SearchError> {
            let mut request = QueryRequest::new(q.k);
            request.query = Some(ScoringQuery::OrderBy(OrderBy {
                key: "known_at".parse().map_err(|_| ix("known_at"))?,
                direction: Some(Direction::Desc),
                start_from: None,
            }));
            request.filter = Some(Self::filter(q.as_of, q.since, &q.must, &q.must_not, &[])?);
            request.with_payload = WithPayloadInterface::Bool(true);
            if with_vector {
                request.with_vector = WithVector::Selector(vec![DENSE.into()]);
            }
            let points = self.shard.query(request).map_err(ix)?;
            Ok(points
                .into_iter()
                .filter_map(|p| {
                    let id = id_of(&p.id)?;
                    let mut payload =
                        payload_of(p.payload).as_object().cloned().unwrap_or_default();
                    let known_at = payload.remove("known_at").and_then(|v| v.as_i64())?;
                    super::mask_later(&mut payload, q.as_of);
                    (known_at <= q.as_of).then(|| VPoint {
                        id,
                        vector: dense_of(p.vector),
                        known_at,
                        payload,
                    })
                })
                .collect())
        }

        /// Counts of a payload field's values among the points of a query (a keyword index
        /// on the field is made the first time).
        pub(super) fn facet(
            &self,
            q: &VQuery,
            field: &str,
        ) -> Result<Vec<(Value, usize)>, SearchError> {
            let key = field.parse().map_err(|_| ix(format!("bad field {field}")))?;
            if !self.shard.info().map_err(ix)?.payload_schema.contains_key(&key) {
                create_index(&self.shard, field, "keyword")?;
            }
            let mut request = FacetRequest::new(key);
            request.limit = 1000;
            request.exact = true;
            request.filter = Some(Self::filter(q.as_of, q.since, &q.must, &q.must_not, &[])?);
            let response = self.shard.facet(request).map_err(ix)?;
            Ok(response
                .hits
                .into_iter()
                .map(|h| {
                    let value = match h.value {
                        FacetValue::Keyword(s) => json!(s),
                        FacetValue::Int(i) => json!(i),
                        FacetValue::Uuid(u) => json!(u.to_string()),
                        FacetValue::Bool(b) => json!(b),
                    };
                    (value, h.count)
                })
                .collect())
        }
    }

    impl VectorIndex for EdgeIndex {
        fn backend(&self) -> &'static str {
            "edge"
        }

        fn upsert(&self, points: Vec<VPoint>) -> Result<(), SearchError> {
            let pts = points
                .into_iter()
                .map(|p| {
                    let mut pl = p.payload;
                    pl.insert("known_at".into(), json!(p.known_at));
                    let mut vectors =
                        HashMap::from([(DENSE.to_string(), VectorPersisted::Dense(p.vector))]);
                    if let Some(text) = pl.get("text").and_then(Value::as_str) {
                        let sparse = self.bm25.embed_document(text);
                        if !sparse.indices.is_empty() {
                            vectors.insert(SPARSE.to_string(), VectorPersisted::Sparse(sparse));
                        }
                    }
                    Ok(PointStructPersisted {
                        id: PointId::NumId(p.id),
                        vector: VectorStructPersisted::Named(vectors),
                        payload: Some(serde_json::from_value(Value::Object(pl)).map_err(ix)?),
                    })
                })
                .collect::<Result<Vec<_>, SearchError>>()?;
            self.shard
                .update(UpdateOperation::PointOperation(PointOperations::UpsertPoints(
                    PointInsertOperations::PointsList(pts),
                )))
                .map_err(ix)?;
            self.shard.flush().map_err(ix)
        }

        fn delete(&self, ids: &[u64]) -> Result<(), SearchError> {
            let ids = ids.iter().map(|i| PointId::NumId(*i)).collect();
            self.shard
                .update(UpdateOperation::PointOperation(PointOperations::DeletePoints { ids }))
                .map_err(ix)?;
            self.shard.flush().map_err(ix)
        }

        fn query(&self, q: &VQuery) -> Result<Vec<VHit>, SearchError> {
            let mut r = QueryRequest::new(q.k);
            r.query = Some(ScoringQuery::Vector(QueryEnum::Nearest(NamedQuery {
                query: VectorInternal::Dense(q.vector.clone()),
                using: Some(DENSE.into()),
            })));
            r.filter = Some(Self::filter(q.as_of, q.since, &q.must, &q.must_not, &[])?);
            r.with_payload = WithPayloadInterface::Bool(true);
            r.params = Self::params(q.exact);
            let points = self.shard.query(r).map_err(ix)?;
            Ok(self.hits(points, q.as_of))
        }

        fn count(&self) -> Result<usize, SearchError> {
            self.shard.info().map(|i| i.points_count).map_err(ix)
        }

        fn leaked(&self) -> u64 {
            self.leaked.load(Ordering::Relaxed)
        }

        fn optimize(&self) -> Result<bool, SearchError> {
            self.shard.optimize().map_err(ix)
        }

        fn get(&self, ids: &[u64]) -> Result<Vec<VPoint>, SearchError> {
            let records = self
                .shard
                .retrieve(RetrieveRequest {
                    point_ids: ids.iter().map(|i| PointId::NumId(*i)).collect(),
                    with_payload: Some(WithPayloadInterface::Bool(true)),
                    with_vector: Some(WithVector::Selector(vec![DENSE.into()])),
                })
                .map_err(ix)?;
            Ok(records
                .into_iter()
                .filter_map(|r| {
                    let id = id_of(&r.id)?;
                    let mut payload =
                        payload_of(r.payload).as_object().cloned().unwrap_or_default();
                    let known_at =
                        payload.remove("known_at").and_then(|v| v.as_i64()).unwrap_or(i64::MAX);
                    Some(VPoint { id, vector: dense_of(r.vector), known_at, payload })
                })
                .collect())
        }

        fn search(&self, s: &Search) -> Result<Vec<VHit>, SearchError> {
            self.run(s)
        }

        fn recent(&self, q: &VQuery) -> Result<Vec<VPoint>, SearchError> {
            self.newest(q, false)
        }

        fn recent_with_vectors(&self, q: &VQuery) -> Result<Vec<VPoint>, SearchError> {
            self.newest(q, true)
        }

        fn facets(&self, q: &VQuery, field: &str) -> Result<Vec<(Value, usize)>, SearchError> {
            self.facet(q, field)
        }

        fn all(&self) -> Result<Vec<VPoint>, SearchError> {
            let mut out = Vec::new();
            let mut offset = None;
            loop {
                let mut r = qdrant_edge::ScrollRequest::new();
                r.offset = offset;
                r.limit = Some(1000);
                r.with_payload = Some(WithPayloadInterface::Bool(true));
                r.with_vector = WithVector::Selector(vec![DENSE.into()]);
                let (recs, next) = self.shard.scroll(r).map_err(ix)?;
                for rec in recs {
                    let Some(id) = id_of(&rec.id) else { continue };
                    let mut payload =
                        payload_of(rec.payload).as_object().cloned().unwrap_or_default();
                    let known_at =
                        payload.remove("known_at").and_then(|v| v.as_i64()).unwrap_or(i64::MAX);
                    out.push(VPoint { id, vector: dense_of(rec.vector), known_at, payload });
                }
                match next {
                    Some(n) => offset = Some(n),
                    None => break,
                }
            }
            out.sort_by_key(|p| p.id);
            Ok(out)
        }
    }
}

// ── One query model (QE2, on Edge's Query API since QE16) ───────────────────

/// A search: what it is like (a vector, words, or points it should resemble and not),
/// when (`since..as_of`, never past `as_of`), what it may and may not be, how many, and
/// how the answer is shaped. Edge runs it as one query: prefetches for the vector and the
/// words fused by RRF, a decay formula from `as_of`, MMR, a threshold, one per group.
#[derive(Debug, Clone, Default)]
pub struct Search {
    pub vector: Option<Vec<f32>>,
    /// Words for the BM25 side (over the payload's `text`), fused with the vector by RRF.
    pub text: Option<String>,
    /// Recommend: like these points, unlike those (their vectors become the query).
    pub like: Vec<u64>,
    pub unlike: Vec<u64>,
    pub as_of: i64,
    pub since: Option<i64>,
    pub must: Vec<(String, Value)>,
    pub must_not: Vec<(String, Value)>,
    pub k: usize,
    pub exact: bool,
    /// Drop answers scoring below this (after fusion and decay).
    pub threshold: Option<f32>,
    /// Recency: score × (0.3 + 0.7 · 0.5^(age / half-life)), age from `as_of` (seconds).
    pub half_life: Option<i64>,
    /// Diversity: maximal marginal relevance with this λ (1 = relevance only); needs a
    /// query vector.
    pub mmr: Option<f32>,
    /// One answer per value of this payload field (the best of each).
    pub group_by: Option<String>,
}

/// Runs a search (see [`Search`]). Nothing known after `as_of` comes back; the last guard
/// counts anything that would have ([`VectorIndex::leaked`]).
pub fn search(ix: &dyn VectorIndex, s: &Search) -> Result<Vec<VHit>, SearchError> {
    ix.search(s)
}

/// The newest points known by `as_of` that pass the conditions (no vector needed).
pub fn recent(ix: &dyn VectorIndex, q: &VQuery) -> Result<Vec<VHit>, SearchError> {
    Ok(ix
        .recent(q)?
        .into_iter()
        .map(|p| {
            let mut pl = p.payload;
            pl.insert("known_at".into(), json!(p.known_at));
            VHit { id: p.id, score: p.known_at as f32, payload: Value::Object(pl) }
        })
        .collect())
}

/// Counts of a payload field's values among the points known by `as_of` (most first).
pub fn facets(
    ix: &dyn VectorIndex,
    q: &VQuery,
    field: &str,
) -> Result<Vec<(Value, usize)>, SearchError> {
    let mut out = ix.facets(q, field)?;
    out.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.to_string().cmp(&b.0.to_string())));
    Ok(out)
}

/// The similarity matrix of up to `n` points known by `as_of` (the newest first): their
/// ids and the cosine of every pair.
pub fn matrix(
    ix: &dyn VectorIndex,
    q: &VQuery,
    n: usize,
) -> Result<(Vec<u64>, Vec<Vec<f32>>), SearchError> {
    let mut newest = q.clone();
    newest.k = n;
    let pts = ix.recent_with_vectors(&newest)?;
    let m = pts.iter().map(|a| pts.iter().map(|b| cos(&a.vector, &b.vector)).collect()).collect();
    Ok((pts.iter().map(|p| p.id).collect(), m))
}

/// The most liked/disliked pairs a discovery query weighs.
const DISCOVERY_PAIRS: usize = 32;

/// The dimension of the embedding model's vectors (BGE-small).
pub const DIM: usize = 384;

/// Opens a collection's shard (`<name>.edge` in `dir`) for `dim`-dimensional vectors. A
/// shard that fails to open is moved aside and an empty one takes its place, loudly; its
/// owner fills it again from the truth (`norsty search reindex`, or on its next start).
pub fn open_dim(dir: &Path, name: &str, dim: usize) -> Result<Box<dyn VectorIndex>, SearchError> {
    let shard = dir.join(format!("{name}.edge"));
    match EdgeIndex::open(&shard, dim) {
        Ok(index) => Ok(Box::new(index)),
        Err(error) => {
            crate::move_aside(&shard, &error)?;
            Ok(Box::new(EdgeIndex::open(&shard, dim)?))
        }
    }
}

/// Opens a collection of BGE-small vectors (see [`open_dim`]).
pub fn open(dir: &Path, name: &str) -> Result<Box<dyn VectorIndex>, SearchError> {
    open_dim(dir, name, DIM)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_known_later_is_cut_from_the_payload() {
        let mut p = Map::new();
        p.insert("ret".into(), json!(0.05));
        p.insert("ret_known_at".into(), json!(2_000));
        p.insert("label".into(), json!("double top"));
        p.insert("odd".into(), json!(1));
        p.insert("odd_known_at".into(), json!("soon"));
        let mut early = p.clone();
        mask_later(&mut early, 1_999);
        assert!(!early.contains_key("ret") && !early.contains_key("ret_known_at"));
        assert!(!early.contains_key("odd"), "a stamp that is not a number hides its field");
        assert_eq!(early["label"], "double top");
        let mut late = p;
        mask_later(&mut late, 2_000);
        assert_eq!(late["ret"], 0.05);
    }

    fn pts() -> Vec<VPoint> {
        (0..50u64)
            .map(|i| VPoint {
                id: i + 1,
                vector: vec![1.0, i as f32 / 10.0, (i % 3) as f32],
                known_at: i as i64 * 100,
                payload: json!({"kind": if i % 2 == 0 { "even" } else { "odd" }})
                    .as_object()
                    .cloned()
                    .unwrap(),
            })
            .collect()
    }

    /// Q2's leakage test, on every backend: nothing known after `as_of` comes back, the
    /// newest text tempting the query most.
    fn no_leak(ix: &dyn VectorIndex) {
        ix.upsert(pts()).unwrap();
        let q = VQuery {
            vector: vec![1.0, 4.9, 1.0],
            as_of: 2_000,
            must: vec![("kind".into(), json!("odd"))],
            k: 10,
            exact: true,
            since: None,
            must_not: vec![],
        };
        let hits = ix.query(&q).unwrap();
        assert!(!hits.is_empty());
        assert!(
            hits.iter()
                .all(|h| h.payload["known_at"].as_i64().unwrap() <= 2_000
                    && h.payload["kind"] == "odd"),
            "{} {hits:?}",
            ix.backend()
        );
        assert_eq!(ix.leaked(), 0);
        assert_eq!(ix.count().unwrap(), 50);
    }

    #[test]
    fn edge_cuts_an_outcome_not_yet_known() {
        let d = tempfile::tempdir().unwrap();
        let ix = EdgeIndex::open(&d.path().join("e"), 3).unwrap();
        let mut payload = Map::new();
        payload.insert("ret".into(), json!(0.1));
        payload.insert("ret_known_at".into(), json!(500));
        ix.upsert(vec![VPoint { id: 1, vector: vec![1.0, 0.0, 0.0], known_at: 100, payload }])
            .unwrap();
        let ask = |as_of| ix.query(&VQuery::new(vec![1.0, 0.0, 0.0], as_of, 1)).unwrap();
        assert!(ask(499)[0].payload.get("ret").is_none(), "the outcome is not known at 499");
        assert_eq!(ask(500)[0].payload["ret"], 0.1);
        let newest = ix.recent(&VQuery::new(vec![], 499, 1)).unwrap();
        assert!(newest[0].payload.get("ret").is_none());
    }

    #[test]
    fn edge_never_leaks() {
        let d = tempfile::tempdir().unwrap();
        no_leak(&EdgeIndex::open(&d.path().join("e"), 3).unwrap());
    }

    #[test]
    fn a_broken_shard_is_moved_aside_and_replaced() {
        let d = tempfile::tempdir().unwrap();
        let shard = d.path().join("c.edge");
        std::fs::create_dir_all(&shard).unwrap();
        // A stray file alone is not enough: Edge opens such a folder as an empty shard.
        std::fs::write(shard.join("edge_config.json"), b"not a shard").unwrap();
        let e = open_dim(d.path(), "c", 3).unwrap();
        assert_eq!(e.count().unwrap(), 0);
        assert!(
            std::fs::read_dir(d.path())
                .unwrap()
                .flatten()
                .any(|x| x.file_name().to_string_lossy().contains("broken"))
        );
    }

    fn texty() -> Vec<VPoint> {
        let words = [
            "breakout volume",
            "earnings beat",
            "double top breakout",
            "dividend cut",
            "guidance raise",
        ];
        (0..40u64)
            .map(|i| VPoint {
                id: 100 + i,
                vector: vec![1.0, (i % 7) as f32, (i % 5) as f32 / 2.0],
                known_at: i as i64 * 1_000,
                payload: json!({"text": words[(i % 5) as usize], "symbol": if i % 2 == 0 { "AAPL" } else { "MSFT" }})
                    .as_object()
                    .cloned()
                    .unwrap(),
            })
            .collect()
    }

    /// Every query shape (QE2), so none of them can leak: hybrid, words only, recommend,
    /// decay, MMR, groups, a window, must_not, a threshold; and recent, facets, the matrix.
    fn shapes() -> Vec<Search> {
        let base = Search { as_of: 20_000, k: 6, exact: true, ..Search::default() };
        vec![
            Search { vector: Some(vec![1.0, 3.0, 1.0]), ..base.clone() },
            Search {
                vector: Some(vec![1.0, 3.0, 1.0]),
                text: Some("breakout".into()),
                ..base.clone()
            },
            Search { text: Some("earnings beat".into()), ..base.clone() },
            Search { like: vec![101, 103], unlike: vec![104], ..base.clone() },
            Search {
                vector: Some(vec![1.0, 3.0, 1.0]),
                like: vec![101],
                unlike: vec![104],
                ..base.clone()
            },
            Search { vector: Some(vec![1.0, 1.0, 1.0]), half_life: Some(5_000), ..base.clone() },
            Search { vector: Some(vec![1.0, 1.0, 1.0]), mmr: Some(0.5), ..base.clone() },
            Search {
                vector: Some(vec![1.0, 1.0, 1.0]),
                group_by: Some("text".into()),
                ..base.clone()
            },
            Search {
                vector: Some(vec![1.0, 2.0, 0.0]),
                since: Some(5_000),
                must_not: vec![("symbol".into(), json!("MSFT"))],
                ..base.clone()
            },
            Search { vector: Some(vec![1.0, 2.0, 0.0]), threshold: Some(0.9), ..base },
        ]
    }

    fn run_all(ix: &dyn VectorIndex) -> Vec<Vec<u64>> {
        ix.upsert(texty()).unwrap();
        let mut out = Vec::new();
        for s in shapes() {
            let hits = search(ix, &s).unwrap();
            for h in &hits {
                let t = h.payload["known_at"].as_i64().unwrap();
                assert!(
                    t <= s.as_of && s.since.is_none_or(|x| t >= x),
                    "{} leaked {h:?} for {s:?}",
                    ix.backend()
                );
                assert!(!s.must_not.iter().any(|(k, v)| &h.payload[k] == v));
            }
            out.push(hits.iter().map(|h| h.id).collect());
        }
        let q = VQuery::new(vec![], 20_000, 5);
        let r = recent(ix, &q).unwrap();
        assert!(r.iter().all(|h| h.payload["known_at"].as_i64().unwrap() <= 20_000));
        out.push(r.iter().map(|h| h.id).collect());
        let f = facets(ix, &q, "symbol").unwrap();
        assert_eq!(f.iter().map(|x| x.1).sum::<usize>(), 21);
        let (ids, m) = matrix(ix, &q, 4).unwrap();
        assert_eq!((ids.len(), m.len()), (4, 4));
        assert_eq!(ix.leaked(), 0);
        out
    }

    #[test]
    fn every_query_shape_stays_in_time() {
        let d = tempfile::tempdir().unwrap();
        let e = run_all(&EdgeIndex::open(&d.path().join("e"), 3).unwrap());
        assert!(e.iter().all(|v| !v.is_empty()));
    }
}
