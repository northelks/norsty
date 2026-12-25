//! `norsty data`: what the store holds and its downloads by hand. Everything else the
//! Terminal reads is a method: `norsty call data.bars '{"symbol": "AAPL"}'`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::api::Api;
use crate::api::data::check_symbol;
use crate::api::download::Silent;
use norsty_data::quality::{Issue, Level, check};
use norsty_proto::params::{DataKind, Span};
use serde::Serialize;
use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    what: What,
}

#[derive(Debug, clap::Args)]
struct Set {
    /// bars, news or company.
    #[arg(value_parser = kind)]
    kind: DataKind,
    symbol: String,
    /// 1m, 5m, 15m, 1h or 1d; bars only.
    #[arg(long = "tf", default_value = "1m")]
    timeframe: String,
    /// The first month, YYYY-MM.
    #[arg(long)]
    from: Option<String>,
    /// The last month, YYYY-MM or now.
    #[arg(long)]
    to: Option<String>,
}

impl From<Set> for Span {
    fn from(set: Set) -> Self {
        Self {
            kind: set.kind,
            symbol: set.symbol,
            timeframe: Some(set.timeframe),
            from: set.from,
            to: set.to,
        }
    }
}

fn kind(text: &str) -> Result<DataKind, String> {
    [DataKind::Bars, DataKind::News, DataKind::Company]
        .into_iter()
        .find(|kind| kind.name() == text)
        .ok_or_else(|| "bars, news or company".to_owned())
}

#[derive(Debug, clap::Subcommand)]
enum What {
    /// One download into the store.
    Get(Set),
    /// Every stored set with its years and bytes; one symbol's with its months.
    List { symbol: Option<String> },
    /// Removes a set, or some months of it.
    Rm(Set),
    /// Checks the stored daily bars.
    Doctor {
        /// The last this many trading days.
        #[arg(long, default_value_t = 2520)]
        days: usize,
        #[arg(long, value_delimiter = ',')]
        symbols: Vec<String>,
        #[arg(long)]
        json: bool,
    },
    /// Builds the demo market: made-up prices, for screenshots and checks that must not show
    /// real data. `NORSTY_DATA=DIR` points everything at it.
    Demo { dir: PathBuf },
    /// Puts the SEC profiles of the demo's companies into the demo at DIR.
    DemoSec { dir: String },
}

fn print(answer: &impl Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string(answer)?);
    Ok(())
}

pub fn run(args: Args) -> anyhow::Result<()> {
    let api = Api::load();
    match args.what {
        What::Get(set) => print(&api.download(&set.into(), &Silent)?),
        What::List { symbol } => {
            let only = symbol.as_deref().map(check_symbol).transpose()?;
            print(&api.list(only.as_deref())?)
        }
        What::Rm(set) => print(&api.remove(&set.into())?),
        What::Doctor { days, symbols, json } => doctor(&api, days, &symbols, json),
        What::Demo { dir } => {
            let summary = norsty_data::demo::build(&dir, &norsty_data::demo::Spec::default())
                .map_err(anyhow::Error::msg)?;
            print(&json!({ "dir": dir, "summary": format!("{summary:?}") }))
        }
        What::DemoSec { dir } => print(&api.demo_sec(&dir)?),
    }
}

fn doctor(api: &Api, days: usize, symbols: &[String], json: bool) -> anyhow::Result<()> {
    let store = norsty_data::Store::open(api.data());
    let report = check(&store, days, norsty_market::clock::wall())?;
    let wanted: Vec<String> = symbols.iter().map(|s| s.to_uppercase()).collect();
    let issues: Vec<&Issue> =
        report.issues.iter().filter(|i| wanted.is_empty() || wanted.contains(&i.symbol)).collect();
    if json {
        println!("{}", serde_json::to_string_pretty(&issues)?);
        return Ok(());
    }
    let name = |issue: &Issue| {
        if issue.symbol.is_empty() { "(all)".to_owned() } else { issue.symbol.clone() }
    };
    let mut by_symbol: BTreeMap<String, BTreeMap<&str, usize>> = BTreeMap::new();
    for issue in &issues {
        *by_symbol.entry(name(issue)).or_default().entry(issue.kind).or_default() += 1;
    }
    println!(
        "{}: {} symbols checked through {}, {} findings",
        api.data().display(),
        report.symbols,
        report.last_closed,
        issues.len()
    );
    for (symbol, kinds) in &by_symbol {
        let kinds: Vec<String> = kinds.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!("  {symbol:<6} {}", kinds.join(", "));
    }
    for issue in issues.iter().filter(|i| i.level == Level::Error).take(20) {
        let date = issue.date.map(|d| d.to_string()).unwrap_or_default();
        println!("  error {} {date} {}: {}", name(issue), issue.kind, issue.detail);
    }
    Ok(())
}
