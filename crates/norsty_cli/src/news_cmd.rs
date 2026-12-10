//! `norsty news sync | embed | build | search QUERY` (plan P7.8): the downloaded news into
//! `news_index.db`, BGE-small vectors for the news of the universe's top 100, the Edge shard
//! (BM25 for every item, vectors where they exist), and a hybrid search over the items known
//! by a moment. News text is untrusted data: it is shown and searched, never obeyed.

use norsty_search::writer::Writer;
use norsty_search::{FastEmbed, NewsIndex};
use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// sync | embed | build | search
    what: String,
    /// The words of `search`.
    query: Option<String>,
    #[arg(long, default_value = "")]
    symbol: String,
    /// The moment of `search` (YYYY-MM-DD, end of day); now when left out.
    #[arg(long)]
    as_of: Option<String>,
    /// How far back `search` looks, in days.
    #[arg(long, default_value_t = 30)]
    days: i64,
    #[arg(long, default_value_t = 10)]
    k: usize,
    /// How many of the universe's most traded symbols get vectors (`embed`).
    #[arg(long, default_value_t = 100)]
    top: usize,
}

fn as_of(d: Option<&str>) -> anyhow::Result<i64> {
    Ok(match d {
        Some(d) => {
            let day: jiff::civil::Date = d.parse()?;
            day.to_zoned_datetime(jiff::tz::TimeZone::UTC)?.timestamp().as_second() + 86_399
        }
        None => jiff::Timestamp::now().as_second(),
    })
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    let models = data.join("models");
    let out = match args.what.as_str() {
        "sync" => Writer::open(&data)?.sync(&data.join("news"))?,
        "embed" => {
            let layout = norsty_ingest::layout::Layout::new(&data);
            let top: Vec<String> =
                norsty_ingest::meta::universe(&layout)?.into_iter().take(args.top).collect();
            let embedder = FastEmbed::new(&models)?;
            let n = Writer::open(&data)?.embed(&embedder, &top, 0, usize::MAX)?;
            json!({ "embedded": n, "symbols": top.len() })
        }
        "build" => json!({ "added": NewsIndex::open(&data, None)?.build(None)? }),
        "search" => {
            let q = args.query.as_deref().unwrap_or_default();
            anyhow::ensure!(!q.is_empty(), "norsty news search \"words\" [--symbol S]");
            let ix = NewsIndex::open(&data, Some(Box::new(FastEmbed::new(&models)?)))?;
            let at = as_of(args.as_of.as_deref())?;
            let hits = ix.search(q, &args.symbol.to_uppercase(), at, args.days, args.k)?;
            json!({ "query": q, "as_of": at, "hits": hits })
        }
        other => anyhow::bail!("norsty news sync|embed|build|search, not {other}"),
    };
    println!("{out}");
    Ok(())
}
