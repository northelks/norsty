//! `norsty autonomy on|off|status` (plan R7): the user's switch of the autonomous paper
//! mode. `on` asks for a typed confirmation at a terminal and refuses without one, so only a
//! person can switch it on (not Claude, not an agent, not a script); `off` needs none. The
//! trading agent itself is `norsty run trade`.

use std::io::{BufRead, IsTerminal, Write};

use norsty_orders::Venue;
use norsty_programs::autonomy::{self, Switch};
use serde_json::json;

/// What the user types to switch the mode on.
pub const CONFIRM: &str = "AUTONOMOUS PAPER";

#[derive(Debug, clap::Args)]
pub struct Args {
    /// on | off | status
    what: String,
    /// The configured paper account (the first paper account when not given).
    #[arg(long)]
    account: Option<String>,
    /// Dollars the mode may use, split between its programs.
    #[arg(long)]
    capital: Option<f64>,
    /// The tickers it trades.
    #[arg(long, value_delimiter = ',')]
    symbols: Vec<String>,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    let now = norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock);
    match args.what.as_str() {
        "status" => {
            let store = norsty_programs::Store::open(&crate::programs_cmd::store_path(&data))?;
            let active: Vec<String> = autonomy::active(&store)
                .map_err(anyhow::Error::msg)?
                .iter()
                .map(|a| a.stored.id())
                .collect();
            println!("{}", json!({ "switch": autonomy::load_switch(&data), "programs": active }));
        }
        "off" => {
            let mut switch = autonomy::load_switch(&data)
                .ok_or_else(|| anyhow::anyhow!("the mode was never switched on"))?;
            switch.on = false;
            switch.by = "user".into();
            switch.at_ms = now;
            autonomy::save_switch(&data, &switch)?;
            println!(
                "the autonomous paper mode is off: the trading agent sends nothing from its next look"
            );
        }
        "on" => {
            anyhow::ensure!(
                std::io::stdin().is_terminal(),
                "only a person at a terminal switches the autonomous mode on"
            );
            let accounts = norsty_orders::accounts::configured().map_err(anyhow::Error::msg)?;
            let account = match &args.account {
                Some(name) => {
                    norsty_orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?
                }
                None => accounts
                    .iter()
                    .find(|a| a.venue == Venue::Paper)
                    .ok_or_else(|| anyhow::anyhow!("no configured account with venue paper"))?,
            };
            anyhow::ensure!(
                account.venue == Venue::Paper,
                "{} is not a paper account",
                account.name
            );
            let capital = args.capital.ok_or_else(|| anyhow::anyhow!("give --capital"))?;
            anyhow::ensure!(!args.symbols.is_empty(), "give --symbols");
            print!(
                "Agents will trade {} with ${capital:.0} on {} symbols, without asking, by the programs that passed every gate.\nType {CONFIRM} to switch it on: ",
                account.name,
                args.symbols.len()
            );
            std::io::stdout().flush()?;
            let mut typed = String::new();
            std::io::stdin().lock().read_line(&mut typed)?;
            anyhow::ensure!(typed.trim() == CONFIRM, "not switched on");
            let switch = Switch {
                on: true,
                account: account.name.clone(),
                capital,
                symbols: args.symbols.iter().map(|s| s.to_uppercase()).collect(),
                by: "user".into(),
                at_ms: now,
            };
            autonomy::save_switch(&data, &switch)?;
            println!(
                "on: run `norsty run trade` (or keep the Terminal open) for the agent to trade"
            );
        }
        other => anyhow::bail!("norsty autonomy on|off|status, not {other}"),
    }
    Ok(())
}
