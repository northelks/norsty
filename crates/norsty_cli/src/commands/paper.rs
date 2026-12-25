//! `norsty paper status|plan|on|off`: a strategy in Rust on an Alpaca paper account. `plan`
//! prints what it would hold now. `on` asks for a typed confirmation at a terminal and
//! refuses without one, so only a person switches it on (not Claude, not an agent, not a
//! script); `off` needs none. The orders themselves are sent by `norsty run trade`.

use std::io::{BufRead, IsTerminal, Write};

use crate::api::Api;
use crate::api::paper::{Due, due, load_switch, save_switch};
use crate::paint::{accent, quiet, strong, title};
use norsty_alpaca::orders::{AccountConf, Venue};
use norsty_proto::paper::Switch;
use serde_json::json;

/// What the user types to switch the mode on.
const CONFIRM: &str = "AUTONOMOUS PAPER";

#[derive(Debug, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    what: What,
}

#[derive(Debug, clap::Subcommand)]
enum What {
    /// The switch and the last plan with what became of its orders.
    Status,
    /// What the strategy would hold now, from an empty account; nothing is sent.
    Plan {
        strategy: String,
        /// The group: this many stocks by dollar volume.
        #[arg(long, default_value_t = 100)]
        group: usize,
        #[arg(long, default_value_t = 10_000.0)]
        capital: f64,
        /// The whole decision as JSON, for a script.
        #[arg(long)]
        json: bool,
    },
    /// Lets the trading agent trade one strategy, after a typed confirmation.
    On {
        strategy: String,
        #[arg(long, default_value_t = 100)]
        group: usize,
        /// Dollars the strategy may use.
        #[arg(long)]
        capital: f64,
        /// The configured paper account (the first one when not given).
        #[arg(long)]
        account: Option<String>,
    },
    /// The trading agent sends nothing from its next look; positions and stops stay.
    Off,
}

fn paper_account(name: Option<&str>) -> anyhow::Result<AccountConf> {
    let accounts = crate::api::Api::load().broker_accounts()?;
    let account = match name {
        Some(name) => {
            norsty_alpaca::orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?
        }
        None => accounts
            .iter()
            .find(|a| a.venue == Venue::Paper)
            .ok_or_else(|| anyhow::anyhow!("no configured account with venue paper"))?,
    };
    anyhow::ensure!(account.venue == Venue::Paper, "{} is not a paper account", account.name);
    Ok(account.clone())
}

fn day(time: i64) -> String {
    norsty_market::time::ny_date(time).to_string()
}

/// The plan for a person: what it would buy, and how many it looked at and left.
fn print(due: &Due, capital: f64) -> anyhow::Result<()> {
    println!("{} {}", title(&due.strategy), accent(&format!("({})", due.settings)));
    println!("decided at the close of {}, prices of {}\n", day(due.decided), day(due.through));
    let bought = due.from_nothing(capital)?;
    let head = format!("{:<8}{:>6}{:>10}{:>8}  why", "", "shares", "price", "share");
    println!("{}", quiet(&head));
    let (taken, left): (Vec<_>, Vec<_>) = due.choices.iter().partition(|c| c.weight > 0.0);
    for choice in taken {
        let order = bought.iter().find(|order| order.symbol == choice.symbol);
        println!(
            "{}{}{:>10}{}  {}",
            title(&format!("{:<8}", choice.symbol)),
            strong(&format!("{:>6}", order.map_or(0.0, |order| order.qty))),
            order.map_or_else(|| "—".to_owned(), |order| format!("{:.2}", order.price)),
            accent(&format!("{:>7.1}%", choice.weight * 100.0)),
            choice.why
        );
    }
    println!("\n{}", quiet(&format!("{} more looked at and left; nothing is sent", left.len())));
    Ok(())
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    let api = Api::load();
    let now = jiff::Timestamp::now();
    let today = norsty_market::time::ny_date(now.as_second());
    match &args.what {
        What::Status => println!("{}", serde_json::to_string_pretty(&api.paper_status()?)?),
        What::Plan { strategy, group, capital, json: as_json } => {
            let market = api.paper_market(*group, today)?;
            let Some(due) = due(strategy, &market)? else {
                anyhow::bail!("{strategy} has decided nothing yet");
            };
            if !as_json {
                return print(&due, *capital);
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "strategy": due.strategy,
                    "settings": due.settings,
                    "decided": day(due.decided),
                    "prices_of": day(due.through),
                    "choices": due.choices,
                    "from_nothing": due.from_nothing(*capital)?,
                }))?
            );
        }
        What::Off => {
            let mut switch = load_switch(api.data())
                .ok_or_else(|| anyhow::anyhow!("paper trading was never switched on"))?;
            switch.on = false;
            switch.by = "user".into();
            switch.at_ms = now.as_millisecond();
            save_switch(api.data(), &switch)?;
            println!("off: the trading agent sends nothing from its next look");
        }
        What::On { strategy, group, capital, account } => {
            anyhow::ensure!(
                std::io::stdin().is_terminal(),
                "only a person at a terminal switches paper trading on"
            );
            anyhow::ensure!(*capital > 0.0, "--capital is a sum in dollars");
            let account = paper_account(account.as_deref())?;
            api.ready_for_paper(strategy, *group, &api.paper_market(*group, today)?)?;
            print!(
                "{strategy} on the {group} most traded stocks will trade {} with ${capital:.0}, without asking.\nType {CONFIRM} to switch it on: ",
                account.name
            );
            std::io::stdout().flush()?;
            let mut typed = String::new();
            std::io::stdin().lock().read_line(&mut typed)?;
            anyhow::ensure!(typed.trim() == CONFIRM, "not switched on");
            save_switch(
                api.data(),
                &Switch {
                    on: true,
                    account: account.name,
                    strategy: strategy.clone(),
                    group: *group,
                    capital: *capital,
                    by: "user".into(),
                    at_ms: now.as_millisecond(),
                },
            )?;
            println!("on: `norsty run trade` sends its orders while the market is open");
        }
    }
    Ok(())
}
