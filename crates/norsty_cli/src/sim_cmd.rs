//! `norsty sim perturb | walk`: Lab's experiments on a registered strategy over
//! seeded synthetic markets (plan L4). Nothing is traded; the same seed gives the same result.

use std::collections::BTreeMap;

use norsty_sim::{experiment, market};
use norsty_strategies::Params;
use norsty_strategy::Strategy as _;
use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// perturb | walk
    what: String,
    #[arg(long, default_value = "pnf_trend")]
    strategy: String,
    #[arg(long, default_value_t = 7)]
    seed: u64,
    /// Columns of a drawn market (perturb), bars of a random walk (walk).
    #[arg(long, default_value_t = 60)]
    n: usize,
    #[arg(long = "box")]
    box_pct: Option<f64>,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let entry = norsty_strategies::find(&args.strategy)
        .ok_or_else(|| anyhow::anyhow!("no strategy {}", args.strategy))?;
    let params = Params { box_pct: args.box_pct };
    let program = entry.program(&params).map_err(anyhow::Error::msg)?;
    let make = || norsty_dsl::Running::new(program.clone());
    let out = match args.what.as_str() {
        "perturb" => {
            let reversal = make().chart().reversal;
            let columns = market::from_odds(args.seed, &BTreeMap::new(), 2, args.n, reversal);
            let p = experiment::perturbation(make, &columns).map_err(anyhow::Error::msg)?;
            json!({ "strategy": entry.name, "seed": args.seed, "result": p, "fragility": p.fragility() })
        }
        "walk" => {
            let bars = market::random_walk(args.seed, args.n.max(250), 0.0003, 0.012);
            let decisions = norsty_strategy::run(make(), &bars)?;
            json!({
                "strategy": entry.name, "seed": args.seed, "bars": bars.len(),
                "decisions": decisions.len(), "gross": experiment::gross(&decisions, &bars),
            })
        }
        other => anyhow::bail!("norsty sim perturb|walk, not {other}"),
    };
    println!("{out}");
    Ok(())
}
