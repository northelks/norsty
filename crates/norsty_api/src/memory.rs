//! The agents' memory (`data/runtime/memory.db`) and its recall index on Qdrant Edge
//! (`data/runtime/memory.edge`, BGE-small embeddings, the hashed-words embedding when the
//! model files are not there).

use std::path::Path;

use norsty_runtime::memory::{Memory, Recall, Rules};
use norsty_search::HashedWords;
use norsty_search::vindex::{self, VPoint, VQuery, VectorIndex};
use norsty_search::{Embed, FastEmbed};
use serde_json::json;

/// Recall on Qdrant Edge.
pub struct EdgeRecall {
    index: Box<dyn VectorIndex>,
    embed: Box<dyn Embed>,
}

impl std::fmt::Debug for EdgeRecall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EdgeRecall").field("index", &self.index).finish_non_exhaustive()
    }
}

/// The store's text embedding: BGE-small when its files are under `models/`, else hashed
/// words. Opening never downloads.
pub fn embedder(data: &Path) -> anyhow::Result<Box<dyn Embed>> {
    let models = data.join("models");
    Ok(if models.join("models--Xenova--bge-small-en-v1.5").exists() {
        Box::new(FastEmbed::new(&models)?)
    } else {
        Box::new(HashedWords)
    })
}

/// The cosine of `query` with each of `texts`, in their order.
fn closeness(embed: &dyn Embed, query: &str, texts: &[String]) -> anyhow::Result<Vec<f32>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let mut all = Vec::with_capacity(texts.len() + 1);
    all.push(query.to_owned());
    all.extend(texts.iter().cloned());
    let vectors = embed.embed(&all)?;
    let cosine = |a: &[f32], b: &[f32]| {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
        let denominator = norm(a) * norm(b);
        if denominator > 0.0 { dot / denominator } else { 0.0 }
    };
    Ok(vectors[1..].iter().map(|v| cosine(&vectors[0], v)).collect())
}

/// `texts` ordered by closeness in meaning to `query` (cosine of their embeddings), the
/// nearest first; equal scores keep the order they came in.
pub fn by_meaning(
    embed: &dyn Embed,
    query: &str,
    texts: Vec<String>,
) -> anyhow::Result<Vec<String>> {
    let scores = closeness(embed, query, &texts)?;
    let mut scored: Vec<(f32, usize, String)> =
        texts.into_iter().enumerate().map(|(i, text)| (scores[i], i, text)).collect();
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    Ok(scored.into_iter().map(|(_, _, text)| text).collect())
}

/// The index of the text of `texts` nearest in meaning to `query` when its cosine is at
/// least `at_least`; the first of equals.
pub fn nearest(
    embed: &dyn Embed,
    query: &str,
    texts: &[String],
    at_least: f32,
) -> anyhow::Result<Option<usize>> {
    let scores = closeness(embed, query, texts)?;
    let mut best: Option<(usize, f32)> = None;
    for (i, score) in scores.into_iter().enumerate() {
        if score >= at_least && best.is_none_or(|(_, top)| score > top) {
            best = Some((i, score));
        }
    }
    Ok(best.map(|(i, _)| i))
}

impl EdgeRecall {
    pub fn open(data: &Path) -> anyhow::Result<Self> {
        Ok(Self { index: vindex::open(&data.join("runtime"), "memory")?, embed: embedder(data)? })
    }

    fn vector(&self, text: &str) -> Result<Vec<f32>, String> {
        self.embed
            .embed(&[text.to_owned()])
            .map_err(|e| e.to_string())?
            .pop()
            .ok_or_else(|| "no embedding".to_owned())
    }
}

impl Recall for EdgeRecall {
    fn put(&self, id: u64, scope: &str, text: &str, known_at: i64) -> Result<(), String> {
        let mut payload = serde_json::Map::new();
        payload.insert("scope".into(), json!(scope));
        let point = VPoint { id, vector: self.vector(text)?, known_at, payload };
        self.index.upsert(vec![point]).map_err(|e| e.to_string())
    }

    fn near(
        &self,
        scope: &str,
        text: &str,
        as_of: i64,
        k: usize,
    ) -> Result<Vec<(u64, f32)>, String> {
        let mut q = VQuery::new(self.vector(text)?, as_of, k);
        q.must.push(("scope".into(), json!(scope)));
        Ok(self
            .index
            .query(&q)
            .map_err(|e| e.to_string())?
            .into_iter()
            .map(|h| (h.id, h.score))
            .collect())
    }

    fn has(&self, id: u64) -> bool {
        self.index.get(&[id]).is_ok_and(|p| !p.is_empty())
    }
}

/// The host's memory.
pub fn open(data: &Path) -> anyhow::Result<Memory> {
    Ok(Memory::open(
        &data.join("runtime/memory.db"),
        Rules::default(),
        Box::new(EdgeRecall::open(data)?),
    )?)
}

/// What the agents remember: the live memory, and the memory of every journaled run that
/// did not run live. Such a run gets a fresh memory (the live one knows later facts), so
/// what it learnt is only in its journal; without it the demo's recorded agents look as if
/// they remembered nothing.
pub fn remembered(data: &Path) -> anyhow::Result<Vec<norsty_runtime::memory::Fact>> {
    let mut facts = open(data)?.all()?;
    let path = crate::paths::journal(data);
    if !path.exists() {
        return Ok(facts);
    }
    let journal = norsty_runtime::journal::Journal::open(&path)?;
    for run in journal.runs()? {
        if run.what["pace"] == "live" {
            // A live run wrote to the live memory as it went.
            continue;
        }
        facts.extend(Memory::rebuild(&journal.events(&run.run)?, Rules::default())?.all()?);
    }
    Ok(facts)
}
