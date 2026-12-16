//! `norsty programs list|show|submit|gate|export` (plan R4) and the MCP tools a writing agent
//! works with: `validate_dsl`, `compile_dsl`, `simulate_dsl`, `get_pf_sequence`,
//! `program_list`, `program_show`, `program_submit`, `program_gate`.
//!
//! The tools for agents stop at the held-out period: `simulate_dsl` and `get_pf_sequence`
//! refuse any moment from 2024-01-01 on, and `program_show` and `program_gate` give the
//! held-out check as passed or failed only. The store is `data/programs.db`.

use std::path::{Path, PathBuf};

use norsty_programs::{Gate, Store};
use serde_json::json;

pub use norsty_api::writing::{StoreMarket, summary};

fn data() -> PathBuf {
    norsty_core::config::Settings::load().data
}

pub fn store_path(data: &Path) -> PathBuf {
    norsty_api::paths::programs(data)
}

fn now_ms() -> i64 {
    norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock)
}

/// `name` or `name@version`.
fn name_version(text: &str) -> anyhow::Result<(String, Option<u32>)> {
    match text.split_once('@') {
        Some((name, v)) => Ok((name.to_owned(), Some(v.parse()?))),
        None => Ok((text.to_owned(), None)),
    }
}

#[derive(Debug, clap::Args)]
pub struct Args {
    /// list | show | submit | gate | export | theses | gatekeeper
    what: String,
    /// `show|gate|export`: NAME or NAME@VERSION; `submit`: a .nrs file.
    target: Option<String>,
    #[arg(long, default_value = "user")]
    author: String,
    #[arg(long, default_value = "")]
    thesis: String,
    /// `gate`: the last gate to run (checker, scenarios, simulation, held-out, emulator,
    /// shadow, paper).
    #[arg(long, default_value = "emulator")]
    through: String,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let data = data();
    let store = Store::open(&store_path(&data))?;
    let target =
        || args.target.clone().ok_or_else(|| anyhow::anyhow!("name a program (or a file)"));
    let out = match args.what.as_str() {
        "list" => {
            let all = store.list()?;
            json!(all.iter().map(|s| summary(&store, s)).collect::<anyhow::Result<Vec<_>>>()?)
        }
        "show" => {
            let (name, version) = name_version(&target()?)?;
            let stored =
                store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
            let rows = store.gates(&stored.name, stored.version)?;
            json!({ "program": stored, "gates": rows })
        }
        "submit" => {
            let text = std::fs::read_to_string(target()?)?;
            let stored = store.submit(&text, &args.author, &args.thesis, now_ms())?;
            json!({ "submitted": stored.id(), "parent": stored.parent })
        }
        "gate" => {
            let (name, version) = name_version(&target()?)?;
            let through = Gate::parse(&args.through)
                .ok_or_else(|| anyhow::anyhow!("no gate {}", args.through))?;
            norsty_api::Api::load().program_gate_through(&name, version, through)?
        }
        "export" => {
            let (name, version) = name_version(&target()?)?;
            let stored =
                store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
            let path = export(&store, &stored)?;
            json!({ "exported": path.display().to_string() })
        }
        "theses" => json!(store.theses()?),
        "gatekeeper" => {
            let symbol = target()?;
            let gate = norsty_programs::gatekeeper::Gatekeeper::open(&data);
            let at = now_ms() / 1000;
            let (permission, why) = gate.permission(&symbol, at);
            json!({ "symbol": symbol.to_uppercase(), "permission": permission, "why": why })
        }
        other => anyhow::bail!(
            "norsty programs list|show|submit|gate|export|theses|gatekeeper, not {other}"
        ),
    };
    println!("{out}");
    Ok(())
}

/// Writes a version that passed shadow to `strategies/<name>.nrs`, so git shows it and its
/// diffs.
pub fn export(store: &Store, stored: &norsty_programs::Stored) -> anyhow::Result<PathBuf> {
    let passed = store
        .gates(&stored.name, stored.version)?
        .iter()
        .any(|r| r.gate == Gate::Shadow && r.outcome == norsty_programs::Outcome::Passed);
    anyhow::ensure!(
        passed,
        "{} has not passed shadow: only programs through the gates leave the store",
        stored.id()
    );
    let path = norsty_core::config::repo_root()
        .join("strategies")
        .join(format!("{}.nrs", stored.name.replace('-', "_")));
    std::fs::write(&path, &stored.source)?;
    Ok(path)
}
