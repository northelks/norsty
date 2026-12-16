//! `norsty data …` for the Terminal's Data place (2026-11-30): nothing downloads by itself;
//! the user picks a symbol, a kind and a span of months, and sees what each set takes on
//! disk and removes it.
//!
//! - `status`: whether the Alpaca keys are set and the paper account answers.
//! - `get bars|news|company SYM [--tf 1m|5m|15m|1h|1d] [--from YYYY-MM] [--to
//!   YYYY-MM|now]`: one download into the local store.
//! - `list`: every stored set by kind, symbol and timeframe, its months and its bytes.
//! - `rm KIND SYM [--tf] [--from] [--to]`: removes a set or the months of one.
//! - `bars SYM [--refresh]`: the stored daily and minute bars for the charts; `--refresh`
//!   first brings them up to now (at most the last month of minutes).
//! - `company`, `news SYM`: what the Company window shows (the profile and the filings
//!   from SEC EDGAR, the news), downloaded when missing or stale.
//!
//! 1m and daily bars go to the store the backtests read (`bars/tf=1`, `daily.parquet`);
//! 5m, 15m and 1h bars to their own trees; news and SEC EDGAR sets to
//! `lab/` as JSON. Every answer is one JSON object on stdout.

use anyhow::bail;
use norsty_api::Api;
use norsty_api::data::{Kind, Refresh, check_symbol};
use serde_json::{Value, json};

/// The arguments of `norsty data` past its verb.
#[derive(Debug, Default)]
pub struct Args {
    pub rest: Vec<String>,
    pub tf: String,
    pub from: Option<String>,
    pub to: Option<String>,
    pub refresh: bool,
    pub limit: Option<usize>,
}

impl Args {
    /// The argument at `index`, or empty.
    fn word(&self, index: usize) -> &str {
        self.rest.get(index).map_or("", String::as_str)
    }

    fn symbol(&self, index: usize) -> anyhow::Result<String> {
        check_symbol(self.word(index))
    }

    const fn refresh(&self) -> Refresh {
        if self.refresh { Refresh::Now } else { Refresh::IfStale }
    }
}

pub fn run(what: &str, a: &Args) -> anyhow::Result<()> {
    let api = Api::load();
    let (from, to) = (a.from.as_deref(), a.to.as_deref());
    let out: Value = match what {
        "status" => json!(api.status()),
        "get" => {
            let symbol = a.symbol(1)?;
            match a.word(0) {
                "bars" => json!(api.download(Kind::Bars, &symbol, &a.tf, from, to)?),
                "news" => json!(api.download(Kind::News, &symbol, &a.tf, from, to)?),
                "company" => json!(api.company(&symbol, Refresh::Now)?),
                _ => bail!("norsty data get bars|news|company SYMBOL"),
            }
        }
        "list" => {
            let only = a.rest.first().map(|x| check_symbol(x)).transpose()?;
            json!(api.list(only.as_deref())?)
        }
        "rm" => json!(api.remove(a.word(0), &a.symbol(1)?, &a.tf, from, to)?),
        "bars" => json!(api.bars(&a.symbol(0)?, a.limit, a.refresh())?),
        "company" => json!(api.company(&a.symbol(0)?, a.refresh())?),
        "news" => json!(api.news(&a.symbol(0)?, a.limit, a.refresh())?),
        "assets" => json!(api.assets(a.word(0), a.limit.unwrap_or(30))?),
        "demo-ensure" => {
            let dir = std::path::PathBuf::from(a.rest.first().map_or("demo-store", String::as_str));
            json!(api.demo_ensure(&dir)?)
        }
        "demo-sec" => api.demo_sec(a.rest.first().map_or("demo-store", String::as_str))?,
        "demo" => {
            // A synthetic market (made-up prices under real names), for screenshots
            // and checks that must not show real data: `NORSTY_DATA=DIR` points everything at it.
            let dir = std::path::PathBuf::from(a.rest.first().map_or("demo-store", String::as_str));
            let summary = norsty_data::demo::build(&dir, &norsty_data::demo::Spec::default())
                .map_err(anyhow::Error::msg)?;
            json!({ "dir": dir, "summary": format!("{summary:?}") })
        }
        "atlas" => json!(api.atlas()?),
        "ledger" => json!(api.ledger()?),
        "agents" => json!(api.roster()?),
        "log" | "decisions" => {
            json!(api.log(Some(a.word(0)).filter(|x| !x.is_empty()), a.limit.unwrap_or(200))?)
        }
        "evals" => json!(api.evals()?),
        "memory" => json!(api.memory()?),
        "programs" => json!(api.programs()?),
        "program" => json!(
            api.program(
                a.rest
                    .first()
                    .ok_or_else(|| anyhow::anyhow!("norsty data program NAME[@V] [SYMBOL]"))?,
                a.rest.get(1).map(String::as_str),
            )?
        ),
        "theses" => json!(api.theses()?),
        "autonomy" => json!(api.autonomy()?),
        "shadow" => {
            json!(api.shadow(a.rest.get(1).map_or("pnf_trend", String::as_str), &a.symbol(0)?)?)
        }
        "scenarios" => json!(api.scenarios(a.rest.first().map_or("pnf_trend", String::as_str))?),
        "search" => json!(api.search(&a.symbol(0)?, a.limit.unwrap_or(12))?),
        "sim" => json!(api.simulation(
            a.rest.get(1).map_or("pnf_trend", String::as_str),
            &a.symbol(0)?,
            from,
        )?),
        "ladder" => json!(api.ladder(&a.symbol(0)?, from)?),
        _ => bail!(
            "norsty data status|get|list|rm|bars|company|news|assets|doctor|ladder|atlas|ledger|agents|log|decisions|evals|memory|programs|program|theses|autonomy|sim|search|scenarios|shadow|demo"
        ),
    };
    println!("{out}");
    Ok(())
}
