//! `norsty memory facts | recall TEXT | rebuild RUN | consolidate`: the agents' memory
//! (`data/runtime/memory.db`), read as of now or rebuilt from a journaled run, and the
//! recall index on Qdrant Edge (`data/runtime/memory.edge`, BGE-small embeddings, the
//! hashed-words embedding when the model files are not there).

use std::path::Path;

use norsty_runtime::memory::{AsOf, Memory, Recall, Rules};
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

impl EdgeRecall {
    pub fn open(data: &Path) -> anyhow::Result<Self> {
        let models = data.join("models");
        // The model is used only when its files are here: opening must not download.
        let embed: Box<dyn Embed> = if models.join("models--Xenova--bge-small-en-v1.5").exists() {
            Box::new(FastEmbed::new(&models)?)
        } else {
            Box::new(HashedWords)
        };
        Ok(Self { index: vindex::open(&data.join("runtime"), "memory")?, embed })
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

#[derive(Debug, clap::Args)]
pub struct Args {
    /// facts | recall | rebuild | consolidate
    what: String,
    /// The text to recall, or the run to rebuild.
    arg: Option<String>,
    /// The stored scope: `group:watch`, `shared:desk`.
    #[arg(long, default_value = "group:watch")]
    scope: String,
    /// As of this moment (epoch ms); now by default.
    #[arg(long)]
    as_of: Option<i64>,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    let now = jiff::Timestamp::now().as_millisecond();
    let as_of = AsOf::at(args.as_of.unwrap_or(now));
    let print = |facts: Vec<serde_json::Value>| {
        for f in facts {
            println!("{f}");
        }
    };
    match args.what.as_str() {
        "facts" => print(
            open(&data)?.facts(&args.scope, None, None, as_of)?.iter().map(|f| json!(f)).collect(),
        ),
        "recall" => {
            let text =
                args.arg.as_deref().ok_or_else(|| anyhow::anyhow!("norsty memory recall TEXT"))?;
            let hits = open(&data)?.recall(&args.scope, text, as_of, 8)?;
            print(
                hits.into_iter().map(|(f, score)| json!({ "score": score, "fact": f })).collect(),
            );
        }
        "rebuild" => {
            let run =
                args.arg.as_deref().ok_or_else(|| anyhow::anyhow!("norsty memory rebuild RUN"))?;
            let journal =
                norsty_runtime::journal::Journal::open(&crate::run_cmd::journal_path(&data))?;
            let memory = Memory::rebuild(&journal.events(run)?, Rules::default())?;
            print(memory.all()?.iter().map(|f| json!(f)).collect());
        }
        "consolidate" => {
            let changes = open(&data)?.consolidate(now)?;
            println!("{}", json!({ "changes": changes.len() }));
        }
        other => anyhow::bail!("norsty memory facts|recall|rebuild|consolidate, not {other}"),
    }
    Ok(())
}
