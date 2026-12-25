//! `norsty strategy list | show | test | new | build`: the strategies in Rust and their run on
//! the history in the store, beside the same group of stocks held in equal parts, and the
//! user's own strategies in their folder. No order is sent.

use crate::api::backtests::{Asking, HELD_OUT_FROM, HeldOut, Question, timeframe};
use crate::api::own;
use crate::paint::{accent, quiet, strong, title};
use norsty_backtest::portfolio::Dealing;
use norsty_backtest::strategies::{Wanted, known};
use norsty_proto::strategies::{Metrics, NewArgs, Origin, Tested};

#[derive(Debug, clap::Args)]
pub struct Args {
    #[command(subcommand)]
    what: What,
}

impl Args {
    /// Whether it makes or builds strategies instead of using them.
    pub const fn makes(&self) -> bool {
        matches!(self.what, What::New { .. } | What::Build)
    }
}

#[derive(Debug, clap::Subcommand)]
enum What {
    /// The strategies there are.
    List,
    /// What one is: its settings, the function agents it asks.
    Show { name: String },
    /// Runs one over the history and writes the try to the ledger.
    Test {
        name: String,
        /// The group: this many stocks by dollar volume, chosen anew each month.
        #[arg(long, default_value_t = 100)]
        group: usize,
        /// The bars it decides on (5m, 15m, 30m, 1h, 1d), when it runs on more than one.
        #[arg(long)]
        timeframe: Option<String>,
        /// The first traded day (YYYY-MM-DD).
        #[arg(long, default_value = "2018-01-01")]
        from: String,
        /// A setting other than its usual one, such as `--set top=5`; may be repeated.
        #[arg(long = "set", value_parser = setting)]
        settings: Vec<(String, usize)>,
        /// Ask the model what its function agents have not answered yet (a fraction of a cent each).
        #[arg(long)]
        ask: bool,
        /// Look at the held-out period (2024 on) too: once, when the strategy is final.
        #[arg(long)]
        held_out: bool,
        /// The whole run as JSON: every decision with its reasons, every fill.
        #[arg(long)]
        json: bool,
    },
    /// A file for a strategy of your own, in ~/.norsty/strategies/src.
    New {
        /// Small letters, digits and _, such as calm_risers.
        name: String,
        /// Start from a copy of this built-in strategy.
        #[arg(long)]
        from: Option<String>,
    },
    /// Compiles your own strategies with cargo; norsty and the Terminal then have them.
    Build,
}

/// `name=value`.
fn setting(text: &str) -> Result<(String, usize), String> {
    let (name, value) = text.split_once('=').ok_or("write it as name=value")?;
    Ok((name.to_owned(), value.parse().map_err(|_| format!("{value} is not a whole number"))?))
}

type Row = (&'static str, fn(&Metrics) -> String);

fn percent(x: f64) -> String {
    format!("{:+.1}%", x * 100.0)
}

const ROWS: [Row; 11] = [
    ("total return", |m| percent(m.total_return)),
    ("a year", |m| percent(m.cagr)),
    ("volatility a year", |m| percent(m.volatility)),
    ("Sharpe", |m| format!("{:.2}", m.sharpe)),
    ("deepest fall", |m| percent(m.max_drawdown)),
    ("closed trades", |m| m.trades.to_string()),
    ("of them won", |m| percent(m.win_rate)),
    ("in stocks", |m| percent(m.exposure)),
    ("turnover a year", |m| format!("{:.1}x", m.turnover)),
    ("fees, $", |m| format!("{:.0}", m.fees)),
    ("dividends, $", |m| format!("{:.0}", m.dividends)),
];

fn print(tested: &Tested, held_out: HeldOut) {
    let day = |t: Option<&i64>| {
        t.map_or_else(String::new, |t| norsty_market::time::zoned(*t).date().to_string())
    };
    let run = &tested.run;
    println!("{} {}", title(&run.strategy), accent(&format!("({})", run.settings)));
    println!("{} to {}", day(run.days.first()), day(run.days.last()));
    println!(
        "\n{:<20}{}{}",
        "",
        title(&format!("{:>14}", "strategy")),
        quiet(&format!("{:>14}", "the group"))
    );
    for (name, show) in ROWS {
        println!(
            "{name:<20}{}{}",
            strong(&format!("{:>14}", show(&run.metrics))),
            quiet(&format!("{:>14}", show(&tested.group.metrics)))
        );
    }
    println!("\nvariants tried so far: {}", title(&tested.tries.to_string()));
    if let Some(chance) = tested.best_beats_luck {
        let chance = title(&format!("{:.0}%", chance * 100.0));
        println!("chance that the best of them is not luck: {chance}");
    }
    if held_out == HeldOut::Closed {
        println!(
            "{}",
            quiet(&format!("{HELD_OUT_FROM} and later is held out and was not looked at."))
        );
    }
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    match &args.what {
        What::List => {
            let rows = crate::api::backtests::strategies();
            let wide = rows.iter().map(|row| row.name.len()).max().unwrap_or(0).max(16) + 2;
            for row in rows {
                let whose = match row.origin {
                    Origin::BuiltIn => "",
                    Origin::Own => "  (yours)",
                    Origin::NotBuilt => ": norsty strategy build",
                };
                println!(
                    "{}{}{}{}",
                    title(&format!("{:<wide$}", row.name)),
                    accent(&format!("{:<18}", row.timeframes.join(" "))),
                    row.what,
                    quiet(whose)
                );
            }
        }
        What::Show { name } => {
            let known = known(name)?;
            println!("{}: {}", title(known.name), known.what);
            for p in known.params {
                println!(
                    "  {}{}  {} {}",
                    accent(&format!("{:<10}", p.name)),
                    strong(&format!("{:>5}", p.usual)),
                    p.what,
                    quiet(&format!("({} to {})", p.least, p.most))
                );
            }
            for function in known.functions {
                if let Some(card) = norsty_agents::functions::card(function) {
                    println!(
                        "  asks {} {}({}) -> {}",
                        accent("fn"),
                        strong(function),
                        accent(card.types.0),
                        accent(card.types.1)
                    );
                }
            }
        }
        What::New { name, from } => {
            let made = own::new(&NewArgs { name: name.clone(), from: from.clone() })?;
            println!("{}", strong(&made.path));
            println!("{}", quiet("change it, then: norsty strategy build"));
        }
        What::Build => {
            for name in own::build()? {
                println!("{} {}", title(&name), quiet("is built in"));
            }
        }
        What::Test { name, group, timeframe: bars, from, settings, ask, held_out, json } => {
            let wanted = Wanted {
                timeframe: timeframe(bars.as_deref())?,
                settings: settings.iter().cloned().collect(),
                ..Wanted::default()
            };
            let asking = if *ask { Asking::Missing } else { Asking::KeptOnly };
            let held_out = if *held_out { HeldOut::Open } else { HeldOut::Closed };
            let question = Question { group: *group, from: from.clone(), held_out };
            let tested = crate::api::Api::load().test(
                name,
                wanted,
                &question,
                &Dealing::default(),
                asking,
            )?;
            if *json {
                println!("{}", serde_json::to_string(&tested)?);
            } else {
                print(&tested, held_out);
            }
        }
    }
    Ok(())
}
