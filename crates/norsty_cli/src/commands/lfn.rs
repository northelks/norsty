//! `norsty lfn`: the LLM functions. `list`, `show NAME` (manifest and output schema),
//! `golden NAME|all [--replay]` (its golden cases; with `--replay` only from the cache),
//! `call NAME` (a JSON input on stdin). Claude runs through the `claude` CLI on the user's
//! subscription; answers are cached in `data/state.db`, so a second run costs nothing.

use std::io::Read as _;

use norsty_agents::functions;
use norsty_agents::lfn::cache::Mode;
use serde_json::json;

use crate::agents::models::runner;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// list | show | golden | call
    what: String,
    name: Option<String>,
    /// Answer only from the cache (no model call; a miss is an error).
    #[arg(long)]
    replay: bool,
    /// Call the model even when the cache holds the answer.
    #[arg(long)]
    refresh: bool,
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    let mode = match (args.replay, args.refresh) {
        (true, true) => anyhow::bail!("--replay and --refresh exclude each other"),
        (true, false) => Mode::Replay,
        (false, true) => Mode::Refresh,
        (false, false) => Mode::Auto,
    };
    let name = args.name.as_deref().unwrap_or("");
    let out = match args.what.as_str() {
        "list" => json!(
            functions::NAMES
                .iter()
                .filter_map(|n| functions::manifest(n).map(|m| m["manifest"].clone()))
                .collect::<Vec<_>>()
        ),
        "show" => functions::manifest(name).ok_or_else(|| anyhow::anyhow!("no function {name}"))?,
        "golden" => {
            let names: Vec<&str> =
                if name == "all" { functions::NAMES.to_vec() } else { vec![name] };
            let rt = tokio::runtime::Runtime::new()?;
            let runner = runner(mode)?;
            let started = std::time::Instant::now();
            let (mut passed, mut cases, mut usd) = (0, 0, 0.0);
            let mut reports = std::collections::BTreeMap::new();
            for n in names {
                let report = rt
                    .block_on(functions::golden(&runner, n))
                    .ok_or_else(|| anyhow::anyhow!("no function {n}"))?;
                passed += report.passed.len();
                cases += report.passed.len() + report.failed.len();
                usd += report.usd;
                reports.insert(n, report);
            }
            json!({
                "passed": passed, "cases": cases, "usd": usd,
                "seconds": started.elapsed().as_secs(), "functions": reports,
            })
        }
        "call" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            let input: serde_json::Value = serde_json::from_str(&text)?;
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(functions::call(&runner(mode)?, name, input))?
        }
        other => anyhow::bail!("norsty lfn list|show|golden|call, not {other}"),
    };
    println!("{out}");
    Ok(())
}
