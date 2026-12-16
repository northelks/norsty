//! `norsty lfn`: the LLM functions. `list`, `show NAME` (manifest and output schema),
//! `golden NAME|all [--replay]` (its golden cases; with `--replay` only from the cache),
//! `call NAME` (a JSON input on stdin), `flip read_chart [--replay]` (the flip eval of
//! book ch. 6: each chart and its upside-down twin must read as mirrors), `retrieval
//! read_chart [--cases N]` (plan A2r.4: the same charts of the store read with their
//! analogues and without, scored against the next twenty bars). Claude runs through the `claude` CLI on the user's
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
    /// list | show | golden | call | flip | retrieval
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
    /// Charts in the retrieval eval.
    #[arg(long, default_value_t = 40)]
    cases: usize,
}

/// Bars between two moments of one symbol in the retrieval eval: its charts barely overlap.
const CASE_STEP: usize = 60;
/// Bars a chart needs behind its moment.
const CASE_HISTORY: usize = 250;

/// The retrieval eval's charts from the store at `data`: in rounds, each symbol's blind
/// chart [`CASE_STEP`] bars after its previous one, with its analogues as of that bar and
/// the move over the next twenty, until `n`; charts without analogues are skipped (both
/// arms would read the same). Builds the shape index once when the store has none.
fn retrieval_cases(
    data: &std::path::Path,
    n: usize,
) -> anyhow::Result<Vec<functions::RetrievalCase>> {
    use norsty_agents::blind::{self, Analogue, BlindChart};
    use norsty_api::shapes::{self, HORIZON};

    if shapes::index(data)?.count()? == 0 {
        shapes::build_index(data)?;
    }
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.to_path_buf();
    let api = norsty_api::Api::new(settings);
    let store = norsty_data::Store::open(data)?;
    let mut series = Vec::new();
    for symbol in shapes::universe(data)? {
        if let Ok((_, _, closes, times)) = shapes::sequence(&store, &symbol) {
            series.push((symbol, closes, times));
        }
    }
    let mut out = Vec::with_capacity(n);
    for round in 0.. {
        let at = CASE_HISTORY + round * CASE_STEP;
        let mut any = false;
        for (symbol, closes, times) in &series {
            if out.len() >= n {
                return Ok(out);
            }
            if at + HORIZON >= closes.len() {
                continue;
            }
            any = true;
            let then = closes[at];
            let Some(mut chart) =
                blind::chart(&closes[..=at], 1.0, 3).and_then(|c| BlindChart::of(&c, 1.0, 24, 6))
            else {
                continue;
            };
            if then <= 0.0 {
                continue;
            }
            chart.analogues = api
                .analogues(symbol, times[at] * 1000, 5)?
                .into_iter()
                .map(|a| Analogue {
                    tokens: a.tokens,
                    followed_bp: a.return_fraction.map(|r| (r * 10_000.0).round() as i64),
                })
                .collect();
            if !chart.analogues.is_empty() {
                let moved_bp = ((closes[at + HORIZON] / then - 1.0) * 10_000.0).round() as i64;
                out.push(functions::RetrievalCase { chart, moved_bp });
            }
        }
        if !any {
            break;
        }
    }
    Ok(out)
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
        "flip" => {
            if name != "read_chart" {
                anyhow::bail!("the flip eval reads charts: norsty lfn flip read_chart");
            }
            let rt = tokio::runtime::Runtime::new()?;
            let report = rt.block_on(functions::flip(&pick(mode, args.local.as_deref())?));
            json!(report)
        }
        "retrieval" => {
            if name != "read_chart" {
                anyhow::bail!("the retrieval eval reads charts: norsty lfn retrieval read_chart");
            }
            let data = norsty_core::config::Settings::load().data;
            let cases = retrieval_cases(&data, args.cases)?;
            let rt = tokio::runtime::Runtime::new()?;
            let report =
                rt.block_on(functions::retrieval(&pick(mode, args.local.as_deref())?, &cases));
            json!(report)
        }
        other => anyhow::bail!("norsty lfn list|show|golden|call|flip|retrieval, not {other}"),
    };
    println!("{out}");
    Ok(())
}
