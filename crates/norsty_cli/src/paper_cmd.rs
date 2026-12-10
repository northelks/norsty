//! `norsty paper SYMBOL`: what the first strategy (`pnf_trend`) wants the account to hold
//! for the next session, planned on the daily bars known at the last close. Without
//! `--send` it only prints the plan. With `--send` the user starts the order: it goes
//! through the order path (halt, limits, a stop at the broker, idempotent ids) of a
//! configured account whose venue is `paper`, with the user's own Alpaca paper login.
//! Live accounts are refused here.

use norsty_alpaca::trading::{AlpacaTrading, Auth};
use norsty_backtest::{Input, paper};
use norsty_orders::{OrderPath, Placed, Venue};
use norsty_strategies::pnf_trend;

use crate::backtest_cmd::load;

#[derive(Debug, clap::Args)]
pub struct Args {
    symbol: String,
    /// The box in percent.
    #[arg(long = "box", default_value_t = 1.0)]
    box_pct: f64,
    /// Dollars given to this strategy on this symbol.
    #[arg(long, default_value_t = 1_000.0)]
    capital: f64,
    /// The configured account (its venue must be paper).
    #[arg(long)]
    account: Option<String>,
    /// Send the order to Alpaca paper; without it the plan is only printed.
    #[arg(long)]
    send: bool,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let symbol = args.symbol.to_uppercase();
    let (data, _) = load(&symbol, None)?;
    let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    let strategy = pnf_trend::ENTRY
        .make(&norsty_strategies::Params { box_pct: Some(args.box_pct) })
        .map_err(anyhow::Error::msg)?;
    let Some(plan) = paper::plan(strategy, &symbol, input, args.capital)? else {
        anyhow::bail!("no bars of {symbol}");
    };
    let day = jiff::Timestamp::from_second(plan.time)?.strftime("%Y-%m-%d");
    println!(
        "{symbol} after the close of {day} ({:.2}): target {:.0}% of {:.0} = {} shares, stop {}",
        plan.close,
        plan.target * 100.0,
        args.capital,
        plan.shares,
        plan.stop.map_or_else(|| "none".to_owned(), |s| format!("{s:.2}")),
    );
    if !args.send {
        println!("plan only: add --send to place it on the paper account");
        return Ok(());
    }
    let accounts = norsty_orders::accounts::configured().map_err(anyhow::Error::msg)?;
    let account = match &args.account {
        Some(name) => norsty_orders::accounts::find(&accounts, name).map_err(anyhow::Error::msg)?,
        None => accounts
            .iter()
            .find(|a| a.venue == Venue::Paper)
            .ok_or_else(|| anyhow::anyhow!("no configured account with venue paper"))?,
    };
    anyhow::ensure!(account.venue == Venue::Paper, "{} is not a paper account", account.name);
    let settings = norsty_core::config::Settings::load();
    let broker = AlpacaTrading::new(
        &settings.alpaca_paper_url,
        Auth::Keys {
            id: settings.alpaca_paper_key_id.clone(),
            secret: settings.alpaca_paper_secret.clone(),
        },
    );
    let path = OrderPath::new(account.clone(), broker)?;
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let outcome = rt.block_on(async {
        let day_pnl = norsty_orders::limits::day_pnl_or_worst(path.broker().day_pnl().await);
        paper::act(&path, "pnf_trend", &plan, day_pnl).await
    });
    match outcome {
        Ok(None) => println!("{}: already holds the plan, nothing sent", account.name),
        Ok(Some(Placed::Sent(o))) => {
            println!("{}: sent {:?} {} {} ({})", account.name, o.side, o.qty, o.symbol, o.id)
        }
        Ok(Some(Placed::Existing(o))) => {
            println!("{}: the broker already has it ({})", account.name, o.id)
        }
        Err(refusal) => anyhow::bail!("{}: refused: {refusal}", account.name),
    }
    Ok(())
}
