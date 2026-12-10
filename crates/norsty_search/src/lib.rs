//! Local search over the news (and, the same way, Company texts and the journal): BM25
//! and a vector index of `fastembed` embeddings, fused by reciprocal rank (RRF). All local;
//! nothing leaves the Mac. Both run on Qdrant Edge (`data/vectors/news.edge`, QE3; the only
//! backend since QE16): Edge's own BM25 as a sparse vector and the dense vectors.
//!
//! The items and their embeddings live in `data/news_index.db` (the ingest writes them:
//! `items`, `item_symbols`, `emb` with BGE-small-en-v1.5 vectors as float16). The Edge
//! shard is built from it (`norsty search build`); a search on a shard not built yet is an
//! error that says so, never a silent empty answer. The time rule
//! holds: a search `as_of` a moment sees only items available by then.
//!
//! Every text here is untrusted: it is shown and searched, never followed.

pub mod clean;
pub mod hygiene;
pub mod news_edge;
pub mod vindex;
pub mod writer;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use rusqlite::{Connection, OpenFlags, params_from_iter};
use serde_json::{Value, json};
/// The embedding model (the same one the ingest uses).
pub const DIM: usize = 384;

#[derive(Debug, thiserror::Error)]
pub enum SearchError {
    #[error("search: {0}")]
    Index(String),
    #[error("news db: {0}")]
    Db(#[from] rusqlite::Error),
    /// The shard holds nothing while its store has rows: the search cannot run.
    #[error("{0} is not built yet: `norsty search build`")]
    NotBuilt(String),
}

pub(crate) fn ix<E: std::fmt::Display>(e: E) -> SearchError {
    SearchError::Index(e.to_string())
}

/// Moves a shard that failed to open to `<dir>.broken-<unix seconds>`, loudly, so an empty
/// one can take its place; the truth stays in SQLite and fills it again.
pub(crate) fn move_aside(dir: &Path, error: &dyn std::fmt::Display) -> Result<(), SearchError> {
    let stamp = norsty_core::clock::Clock::now(&norsty_core::clock::SystemClock);
    let name = dir.file_name().map_or_else(|| "shard".into(), |n| n.to_string_lossy().to_string());
    let aside = dir.with_file_name(format!("{name}.broken-{stamp}"));
    tracing::error!(shard = %dir.display(), %error, aside = %aside.display(), "the shard did not open: moved aside, an empty one takes its place and is filled again from SQLite");
    std::fs::rename(dir, &aside).map_err(ix)
}

/// Turns query text into the embedding of the model.
pub trait Embed: Send + Sync {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, SearchError>;
}

/// `fastembed` with BGE-small-en-v1.5; the model files are cached under `data/models`.
pub struct FastEmbed(Mutex<fastembed::TextEmbedding>);

impl std::fmt::Debug for FastEmbed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("FastEmbed(bge-small-en-v1.5)")
    }
}

impl FastEmbed {
    pub fn new(cache: &Path) -> Result<Self, SearchError> {
        let opts = fastembed::TextInitOptions::new(fastembed::EmbeddingModel::BGESmallENV15)
            .with_cache_dir(cache.to_path_buf())
            .with_show_download_progress(false);
        Ok(Self(Mutex::new(fastembed::TextEmbedding::try_new(opts).map_err(ix)?)))
    }
}

impl Embed for FastEmbed {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, SearchError> {
        let mut m = self.0.lock().map_err(ix)?;
        m.embed(texts, None).map_err(ix)
    }
}

/// Embeds by hashed words: the demo store and machines without the model's files. Not
/// a language model: two texts are near when they share words.
#[derive(Debug, Clone, Copy)]
pub struct HashedWords;

impl Embed for HashedWords {
    fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, SearchError> {
        Ok(texts
            .iter()
            .map(|t| {
                let mut v = vec![0f32; DIM];
                for word in t.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1) {
                    let slot = vindex::point_id(&word.to_lowercase()) as usize % DIM;
                    v[slot] += 1.0;
                }
                v
            })
            .collect())
    }
}

/// The news index.
pub struct NewsIndex {
    pub(crate) db: Mutex<Connection>,
    edge: news_edge::NewsEdge,
    dir: PathBuf,
    embedder: Option<Box<dyn Embed>>,
}

impl std::fmt::Debug for NewsIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewsIndex").field("dir", &self.dir).finish_non_exhaustive()
    }
}

/// The words of a text, lower-cased (stop words left to BM25).
fn query_text(q: &str) -> String {
    q.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 1).collect::<Vec<_>>().join(" ")
}

fn f16_to_f32(h: u16) -> f32 {
    let s = u32::from(h >> 15) << 31;
    let e = (h >> 10) & 0x1f;
    let m = u32::from(h & 0x3ff);
    let bits = match e {
        0 if m == 0 => s,
        0 => {
            // Subnormal: normalise.
            let mut m = m;
            let mut e = 113u32;
            while m & 0x400 == 0 {
                m <<= 1;
                e -= 1;
            }
            s | (e << 23) | ((m & 0x3ff) << 13)
        }
        31 => s | 0x7f80_0000 | (m << 13),
        _ => s | ((u32::from(e) + 112) << 23) | (m << 13),
    };
    f32::from_bits(bits)
}

const STOP: &[&str] =
    &["the", "a", "an", "of", "to", "in", "on", "for", "and", "or", "at", "by", "with", "vs"];

/// The words of a headline (lower case, letters, digits and `$`), stop words left out.
pub fn words(text: &str) -> std::collections::BTreeSet<String> {
    text.to_lowercase()
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '$'))
        .filter(|w| !w.is_empty() && !STOP.contains(w))
        .map(String::from)
        .collect()
}

/// Word overlap of two sets.
pub fn jaccard(
    a: &std::collections::BTreeSet<String>,
    b: &std::collections::BTreeSet<String>,
) -> f64 {
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    a.intersection(b).count() as f64 / a.union(b).count() as f64
}

pub(crate) fn decode(blob: &[u8]) -> Vec<f32> {
    blob.as_chunks::<2>().0.iter().map(|c| f16_to_f32(u16::from_le_bytes(*c))).collect()
}

impl NewsIndex {
    /// Opens the news db (read only) and the Edge shard `data/vectors/news.edge`. A shard
    /// that fails to open is moved aside and rebuilt from the db at once, loudly (about two
    /// minutes for two million items); a new empty one waits for `norsty search build`.
    pub fn open(data: &Path, embedder: Option<Box<dyn Embed>>) -> Result<Self, SearchError> {
        let db = Connection::open_with_flags(
            data.join("news_index.db"),
            OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let dir = data.join("vectors").join("news.edge");
        let (edge, opened) = news_edge::NewsEdge::open_or_replace(&dir, DIM)?;
        let index = Self { db: Mutex::new(db), edge, dir, embedder };
        if opened == news_edge::Opened::Replaced {
            let n = index.build(None)?;
            tracing::error!(n, "the news shard was rebuilt from news_index.db");
        }
        Ok(index)
    }

    /// Which backend answers (Edge, the only one since QE16).
    pub fn backend(&self) -> &'static str {
        "edge"
    }

    /// Errs when the shard holds nothing while the db has items: a search there would be
    /// a silent empty answer.
    fn ready(&self) -> Result<(), SearchError> {
        if self.edge.count()? > 0 {
            return Ok(());
        }
        let db = self.db.lock().map_err(ix)?;
        let any: bool = db.query_row("SELECT EXISTS (SELECT 1 FROM items)", [], |r| r.get(0))?;
        if any { Err(SearchError::NotBuilt(self.dir.display().to_string())) } else { Ok(()) }
    }

    /// Adds the items not in the Edge shard yet (by id), with their BM25 and, where the
    /// ingest embedded them, their vectors; returns how many.
    pub fn build(&self, max: Option<usize>) -> Result<usize, SearchError> {
        let e = &self.edge;
        {
            let mut from = e.last_built();
            let mut n = 0usize;
            loop {
                let batch: Vec<(i64, i64, Vec<String>, String, Option<Vec<f32>>)> = {
                    let db = self.db.lock().map_err(ix)?;
                    let mut st = db.prepare(
                        "SELECT i.id, i.available_at, i.symbols, i.headline, coalesce(i.summary, ''), e.vec
                         FROM items i LEFT JOIN emb e ON e.id = i.id WHERE i.id > ?1 ORDER BY i.id LIMIT 20000",
                    )?;
                    st.query_map([from], |r| {
                        Ok((
                            r.get::<_, i64>(0)?,
                            r.get::<_, i64>(1)?,
                            r.get::<_, String>(2)?.split_whitespace().map(String::from).collect(),
                            format!("{}\n{}", r.get::<_, String>(3)?, r.get::<_, String>(4)?),
                            r.get::<_, Option<Vec<u8>>>(5)?.map(|b| decode(&b)),
                        ))
                    })?
                    .flatten()
                    .collect()
                };
                let Some(last) = batch.last().map(|b| b.0) else { break };
                let take = max.map_or(batch.len(), |m| batch.len().min(m.saturating_sub(n)));
                n += e.add(batch.into_iter().take(take).collect())?;
                from = last;
                if n.is_multiple_of(200_000) {
                    tracing::info!(n, "news shard: added");
                }
                if max.is_some_and(|m| n >= m) {
                    break;
                }
            }
            if n > 0 {
                e.optimize()?;
            }
            Ok(n)
        }
    }

    /// BM25 ids of items available in `[lo, cut]`, of `symbol` when given: Edge's sparse
    /// vectors with the IDF in the shard.
    pub fn bm25(
        &self,
        q: &str,
        symbol: &str,
        lo: i64,
        cut: i64,
        k: usize,
    ) -> Result<Vec<u64>, SearchError> {
        let text = query_text(q);
        if text.is_empty() {
            return Ok(Vec::new());
        }
        self.ready()?;
        self.edge.bm25(&text, symbol, lo, cut, k)
    }

    /// Dense ids: the items in the window nearest to the query.
    pub fn dense(
        &self,
        q: &str,
        symbol: &str,
        lo: i64,
        cut: i64,
        k: usize,
    ) -> Result<Vec<u64>, SearchError> {
        let Some(emb) = &self.embedder else { return Ok(Vec::new()) };
        self.ready()?;
        let qv = emb.embed(&[q.to_string()])?.into_iter().next().unwrap_or_default();
        self.edge.dense(qv, symbol, lo, cut, k)
    }

    /// Hybrid search (BM25 and vectors fused by RRF) over items known by `as_of`.
    pub fn search(
        &self,
        q: &str,
        symbol: &str,
        as_of: i64,
        days: i64,
        k: usize,
    ) -> Result<Vec<Value>, SearchError> {
        let lo = as_of - days * 86_400;
        let lists = [self.bm25(q, symbol, lo, as_of, 200)?, self.dense(q, symbol, lo, as_of, 200)?];
        let mut score: std::collections::HashMap<u64, f64> = Default::default();
        for ranked in &lists {
            for (rank, id) in ranked.iter().enumerate() {
                *score.entry(*id).or_insert(0.0) += 1.0 / (60.0 + rank as f64);
            }
        }
        let mut top: Vec<(u64, f64)> = score.into_iter().collect();
        top.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        top.truncate(k);
        let items = self.items(&top.iter().map(|x| x.0).collect::<Vec<_>>())?;
        Ok(top
            .into_iter()
            .filter_map(|(id, s)| {
                let mut v = items.get(&id)?.clone();
                v["score"] = json!((s * 1e5).round() / 1e5);
                Some(v)
            })
            .collect())
    }

    /// Items by id as the API returns them (symbols as a list).
    pub fn items(&self, ids: &[u64]) -> Result<std::collections::HashMap<u64, Value>, SearchError> {
        let mut out = std::collections::HashMap::new();
        if ids.is_empty() {
            return Ok(out);
        }
        let db = self.db.lock().map_err(ix)?;
        let marks = vec!["?"; ids.len()].join(",");
        let mut st = db.prepare(&format!("SELECT id, available_at, created_at, symbols, source, headline, summary, url FROM items WHERE id IN ({marks})"))?;
        let rows = st.query_map(params_from_iter(ids.iter().map(|i| *i as i64)), |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "available_at": r.get::<_, i64>(1)?, "created_at": r.get::<_, i64>(2)?,
                "symbols": r.get::<_, String>(3)?.split_whitespace().collect::<Vec<_>>(),
                "source": r.get::<_, Option<String>>(4)?, "headline": r.get::<_, String>(5)?,
                "summary": r.get::<_, Option<String>>(6)?, "url": r.get::<_, Option<String>>(7)?,
            }))
        })?;
        for v in rows.flatten() {
            out.insert(v["id"].as_u64().unwrap_or(0), v);
        }
        Ok(out)
    }

    /// The symbol's items available between `since` and `until`, in time order.
    pub fn recent(&self, symbol: &str, since: i64, until: i64) -> Result<Vec<Value>, SearchError> {
        let ids: Vec<u64> = {
            let db = self.db.lock().map_err(ix)?;
            let mut st = db.prepare(
                "SELECT id FROM item_symbols WHERE symbol = ?1 AND available_at BETWEEN ?2 AND ?3 ORDER BY available_at",
            )?;
            st.query_map(rusqlite::params![symbol, since, until], |r| r.get::<_, i64>(0))?
                .flatten()
                .map(|i| i as u64)
                .collect()
        };
        let items = self.items(&ids)?;
        let mut v: Vec<Value> = items.into_values().collect();
        v.sort_by_key(|d| (d["available_at"].as_i64().unwrap_or(0), d["id"].as_i64().unwrap_or(0)));
        Ok(v)
    }

    /// The stored embeddings of items.
    pub fn vectors(
        &self,
        ids: &[u64],
    ) -> Result<std::collections::HashMap<u64, Vec<f32>>, SearchError> {
        let mut out = std::collections::HashMap::new();
        let db = self.db.lock().map_err(ix)?;
        for part in ids.chunks(900) {
            let marks = vec!["?"; part.len()].join(",");
            let mut st = db.prepare(&format!("SELECT id, vec FROM emb WHERE id IN ({marks})"))?;
            let rows = st.query_map(params_from_iter(part.iter().map(|i| *i as i64)), |r| {
                Ok((r.get::<_, i64>(0)? as u64, r.get::<_, Vec<u8>>(1)?))
            })?;
            for (id, blob) in rows.flatten() {
                out.insert(id, decode(&blob));
            }
        }
        Ok(out)
    }

    /// The symbol's items between `since` and `until` in time order, each with its
    /// novelty (1 - the nearest earlier item within 48 hours) and its cluster (the first
    /// item that told the same news: cosine at least 0.86, or 60 % of the headline words
    /// for items without an embedding).
    pub fn clusters(
        &self,
        symbol: &str,
        since: i64,
        until: i64,
    ) -> Result<Vec<Value>, SearchError> {
        const WINDOW_S: i64 = 48 * 3600;
        let mut items = self.recent(symbol, since - WINDOW_S, until)?;
        let ids: Vec<u64> = items.iter().filter_map(|d| d["id"].as_u64()).collect();
        let vecs = self.vectors(&ids)?;
        let toks: Vec<std::collections::BTreeSet<String>> =
            items.iter().map(|d| words(d["headline"].as_str().unwrap_or(""))).collect();
        for i in 0..items.len() {
            let (mut best, mut best_id) = (0.0f64, None::<u64>);
            let ti = items[i]["available_at"].as_i64().unwrap_or(0);
            let idi = items[i]["id"].as_u64().unwrap_or(0);
            for j in 0..i {
                let tj = items[j]["available_at"].as_i64().unwrap_or(0);
                if ti - tj > WINDOW_S {
                    continue;
                }
                let idj = items[j]["id"].as_u64().unwrap_or(0);
                let (sim, same) = match (vecs.get(&idi), vecs.get(&idj)) {
                    (Some(a), Some(b)) => {
                        let d: f64 =
                            a.iter().zip(b).map(|(x, y)| f64::from(*x) * f64::from(*y)).sum();
                        (d, d >= 0.86)
                    }
                    _ => {
                        let j2 = jaccard(&toks[i], &toks[j]);
                        (j2, j2 >= 0.6)
                    }
                };
                if sim > best {
                    best = sim;
                    if same && let Some(c) = items[j]["cluster"].as_u64() {
                        best_id = Some(c);
                    }
                }
            }
            items[i]["novelty"] = json!(((1.0 - best.clamp(0.0, 1.0)) * 1000.0).round() / 1000.0);
            items[i]["cluster"] = json!(best_id.unwrap_or(idi));
        }
        let mut sizes: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
        for d in &items {
            *sizes.entry(d["cluster"].as_u64().unwrap_or(0)).or_default() += 1;
        }
        let mut out: Vec<Value> = items
            .into_iter()
            .filter(|d| d["available_at"].as_i64().unwrap_or(0) >= since)
            .collect();
        for d in &mut out {
            let c = d["cluster"].as_u64().unwrap_or(0);
            d["cluster_size"] = json!(sizes.get(&c).copied().unwrap_or(1));
            d["first"] = json!(c == d["id"].as_u64().unwrap_or(0));
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Embeds by bag of letters: enough to rank in tests without a model download.
    struct Letters;
    impl Embed for Letters {
        fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>, SearchError> {
            Ok(texts
                .iter()
                .map(|t| {
                    let mut v = vec![0f32; DIM];
                    for c in t.to_lowercase().bytes() {
                        v[usize::from(c) % DIM] += 1.0;
                    }
                    v
                })
                .collect())
        }
    }

    fn f32_to_f16(x: f32) -> u16 {
        let b = x.to_bits();
        let s = ((b >> 16) & 0x8000) as u16;
        let e = ((b >> 23) & 0xff) as i32 - 127 + 15;
        let m = ((b >> 13) & 0x3ff) as u16;
        if e <= 0 {
            s
        } else if e >= 31 {
            s | 0x7c00
        } else {
            s | ((e as u16) << 10) | m
        }
    }

    fn fixture(dir: &Path) {
        let c = Connection::open(dir.join("news_index.db")).unwrap();
        c.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, available_at INTEGER, created_at INTEGER, symbols TEXT, source TEXT, headline TEXT, summary TEXT, url TEXT);
             CREATE TABLE item_symbols (symbol TEXT, available_at INTEGER, id INTEGER);
             CREATE TABLE emb (id INTEGER PRIMARY KEY, vec BLOB NOT NULL);",
        )
        .unwrap();
        let rows = [
            (1, 100, " AAPL ", "Apple beats earnings estimates", "iPhone sales strong"),
            (2, 200, " AAPL ", "Apple faces antitrust lawsuit", "regulators sue"),
            (3, 300, " MSFT ", "Microsoft earnings beat", "cloud growth"),
            (4, 900, " AAPL ", "Apple earnings preview", "after the cut"),
        ];
        for (id, t, s, h, sm) in rows {
            c.execute(
                "INSERT INTO items VALUES (?, ?, ?, ?, 'x', ?, ?, NULL)",
                rusqlite::params![id, t, t, s, h, sm],
            )
            .unwrap();
            c.execute(
                "INSERT INTO item_symbols VALUES (?, ?, ?)",
                rusqlite::params![s.trim(), t, id],
            )
            .unwrap();
            let v = Letters.embed(&[h.to_string()]).unwrap().remove(0);
            let blob: Vec<u8> = v.iter().flat_map(|x| f32_to_f16(*x).to_le_bytes()).collect();
            c.execute("INSERT INTO emb VALUES (?, ?)", rusqlite::params![id, blob]).unwrap();
        }
    }

    #[test]
    fn hybrid_search_respects_time_and_symbol() {
        let d = tempfile::tempdir().unwrap();
        fixture(d.path());
        let ix = NewsIndex::open(d.path(), Some(Box::new(Letters))).unwrap();
        assert!(
            matches!(ix.search("apple", "", 500, 30, 5), Err(SearchError::NotBuilt(_))),
            "a search before the build says so"
        );
        assert_eq!(ix.build(None).unwrap(), 4);
        assert_eq!(ix.build(None).unwrap(), 0, "incremental");
        let r = ix.search("apple earnings", "AAPL", 500, 30, 5).unwrap();
        let ids: Vec<u64> = r.iter().map(|x| x["id"].as_u64().unwrap()).collect();
        assert_eq!(ids[0], 1, "{r:?}");
        assert!(!ids.contains(&4), "published after as_of");
        assert!(!ids.contains(&3), "another symbol");
        let any = ix.bm25("earnings", "", 0, 1000, 10).unwrap();
        assert_eq!(any.len(), 3);
        assert!((f16_to_f32(f32_to_f16(1.5)) - 1.5).abs() < 1e-6);
    }
}
