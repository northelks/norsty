//! `norsty memory facts | recall TEXT | rebuild RUN | consolidate`: the agents' memory
//! (`data/runtime/memory.db`), read as of now or rebuilt from a journaled run, and the
//! recall index on Qdrant Edge (`data/runtime/memory.edge`, BGE-small embeddings, the
//! hashed-words embedding when the model files are not there).

use norsty_runtime::memory::{AsOf, Memory, Rules};
use serde_json::json;

pub use norsty_api::memory::open;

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
                norsty_runtime::journal::Journal::open(&norsty_api::paths::journal(&data))?;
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
