//! `norsty lfn`: the LLM functions. `list`, `show NAME` (manifest and output schema),
//! `golden NAME|all [--replay]` (its golden cases; with `--replay` only from the cache),
//! `call NAME` (a JSON input on stdin). Claude runs through the `claude` CLI on the user's
//! subscription; answers are cached in `data/state.db`, so a second run costs nothing.

use std::io::Read as _;
use std::sync::Arc;

use norsty_agents::functions;
use norsty_lfn::cache::{Cache, Mode};
use norsty_lfn::model::ClaudeCli;
use norsty_lfn::{ModelClass, Runner};
use norsty_local::{LocalModel, Spec};
use serde_json::json;

/// The Smart class.
pub const SMART: &str = "claude-opus-5-5";
/// The Fast class.
pub const FAST: &str = "claude-haiku-5-5";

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
    /// Run every class on a local model (`4b`, `1.7b`, `8b`): the same function, answered
    /// on the Mac (needs a build with `--features local`).
    #[arg(long)]
    local: Option<String>,
}

/// The runner of the CLI and MCP: the cache and log in `data/state.db`.
pub fn runner(mode: Mode) -> anyhow::Result<Runner> {
    let data = norsty_core::config::Settings::load().data;
    runner_with(Cache::open(&data)?, mode)
}

/// The same models over another cache (a run's journal for a replay).
pub fn runner_with(cache: Cache, mode: Mode) -> anyhow::Result<Runner> {
    let data = norsty_core::config::Settings::load().data;
    Ok(Runner::new(cache, mode)
        .with_model(ModelClass::Smart, Arc::new(ClaudeCli::new(SMART)))
        .with_model(ModelClass::Fast, Arc::new(ClaudeCli::new(FAST)))
        .with_model(ModelClass::Local, Arc::new(LocalModel::new(local_spec(None)?)))
        .with_log(&data)?)
}

/// The local model by short name; `NORSTY_LOCAL_MODEL` or Qwen3 4B when none is given.
pub fn local_spec(name: Option<&str>) -> anyhow::Result<Spec> {
    let name = name.map(str::to_owned).or_else(|| std::env::var("NORSTY_LOCAL_MODEL").ok());
    match name {
        None => Ok(Spec::qwen3_4b()),
        Some(n) => {
            Spec::named(&n).ok_or_else(|| anyhow::anyhow!("no local model {n} (4b, 1.7b, 8b)"))
        }
    }
}

/// Every class on one local model.
pub fn runner_local(mode: Mode, name: &str) -> anyhow::Result<Runner> {
    let data = norsty_core::config::Settings::load().data;
    let model = Arc::new(LocalModel::new(local_spec(Some(name))?));
    Ok(Runner::new(Cache::open(&data)?, mode)
        .with_model(ModelClass::Smart, model.clone())
        .with_model(ModelClass::Fast, model.clone())
        .with_model(ModelClass::Local, model)
        .with_log(&data)?)
}

fn pick(mode: Mode, local: Option<&str>) -> anyhow::Result<Runner> {
    match local {
        Some(name) => runner_local(mode, name),
        None => runner(mode),
    }
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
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
            let runner = pick(mode, args.local.as_deref())?;
            let mut reports = Vec::new();
            for n in names {
                let report = rt
                    .block_on(functions::golden(&runner, n))
                    .ok_or_else(|| anyhow::anyhow!("no function {n}"))?;
                reports.push(json!({ "ok": report.ok(), "report": report }));
            }
            json!(reports)
        }
        "call" => {
            let mut text = String::new();
            std::io::stdin().read_to_string(&mut text)?;
            let input: serde_json::Value = serde_json::from_str(&text)?;
            let rt = tokio::runtime::Runtime::new()?;
            rt.block_on(functions::call(&pick(mode, args.local.as_deref())?, name, input))?
        }
        other => anyhow::bail!("norsty lfn list|show|golden|call, not {other}"),
    };
    println!("{out}");
    Ok(())
}
