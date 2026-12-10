//! `norsty eval golden` (plan L9): every function's golden cases on each model named:
//! passed, cost, time. (The blind-direction eval against its baselines went in R0.)

use std::collections::BTreeMap;
use std::time::Instant;

use norsty_agents::functions;
use norsty_lfn::Runner;
use norsty_lfn::cache::Mode;
use serde_json::{Value, json};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// golden
    what: String,
    /// Models, comma separated: 1.7b, 4b, 8b (local), claude (Opus and Haiku by class).
    #[arg(long, default_value = "4b")]
    on: String,
}

fn runner(on: &str) -> anyhow::Result<Runner> {
    if on == "claude" {
        crate::lfn_cmd::runner(Mode::Auto)
    } else {
        crate::lfn_cmd::runner_local(Mode::Auto, on)
    }
}

fn golden(args: &Args) -> anyhow::Result<Value> {
    let rt = tokio::runtime::Runtime::new()?;
    let mut out = BTreeMap::new();
    for on in args.on.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let runner = runner(on)?;
        let (mut passed, mut cases, mut usd) = (0usize, 0usize, 0.0);
        let mut per = BTreeMap::new();
        let t0 = Instant::now();
        for name in functions::NAMES {
            let Some(report) = rt.block_on(functions::golden(&runner, name)) else { continue };
            passed += report.passed.len();
            cases += report.passed.len() + report.failed.len();
            usd += report.usd;
            per.insert(name, json!({ "passed": report.passed.len(), "failed": report.failed.iter().map(|f| f.0).collect::<Vec<_>>() }));
        }
        out.insert(on.to_owned(), json!({ "passed": passed, "cases": cases, "usd": usd, "seconds": t0.elapsed().as_secs_f64(), "functions": per }));
    }
    let report = json!(out);
    let settings = norsty_core::config::Settings::load();
    let lab = settings.data.join("lab");
    std::fs::create_dir_all(&lab)?;
    std::fs::write(
        lab.join(format!("eval-golden-{}.json", args.on.replace(',', "-"))),
        serde_json::to_string_pretty(&report)?,
    )?;
    Ok(report)
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let out = match args.what.as_str() {
        "golden" => golden(args)?,
        other => anyhow::bail!("norsty eval golden, not {other}"),
    };
    println!("{out}");
    Ok(())
}
