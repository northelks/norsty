//! `norsty`: the command line of Norsty Terminal: the downloads, the strategies and their
//! tests, paper trading, the agents, the kill switch, and the servers the Terminal and Claude
//! talk to.

#![expect(
    clippy::disallowed_methods,
    reason = "the commands work in the user's present; agents read time only through the runtime's clock ([`agents`])"
)]

mod agents;
mod api;
mod commands;
mod demo;
mod paint;
mod serve;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

use norsty_backtest::strategies::{Known, register};

use crate::agents::host;
use crate::api::config::Settings;
use crate::api::own;
use crate::commands::{backup, data, ingest, lfn, orders, paper, strategy};
use crate::serve::mcp;

#[derive(Debug, Parser)]
#[command(
    name = "norsty",
    version,
    styles = paint::HELP,
    about = "Norsty Terminal's command line: data, strategies, paper trading, agents"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// The store: what it holds, one download by hand, a removal, a check, the demo market.
    Data(data::Args),
    /// The market's prices into the local store: `norsty ingest daily` (the daily bars of
    /// every stock with splits, dividends, the asset list and the calendar), `norsty ingest
    /// minutes --symbols A,B | --top N [--from YYYY-MM-DD]` (5-minute bars). Both fetch what
    /// is missing and end; stopped, they go on from there the next time.
    Ingest {
        #[command(subcommand)]
        what: ingest::Ingest,
    },
    /// The MCP server over stdio for Claude: `serve`'s methods as tools, within a tier.
    Mcp(mcp::Args),
    /// The core's interface for the Terminal: JSON-RPC 2.0 over stdio, one message a line;
    /// `serve.methods` lists the methods.
    Serve,
    /// One reading method of `serve`: `norsty call data.bars '{"symbol": "AAPL"}'`; without a
    /// name, their list.
    Call {
        method: Option<String>,
        /// The arguments, a JSON object.
        #[arg(default_value = "{}")]
        arguments: String,
    },
    /// The strategies in Rust: `list`, `test NAME` on the history of a group of stocks, `new
    /// NAME` and `build` for your own.
    Strategy(strategy::Args),
    /// The LLM functions: `list`, `show NAME`, `golden NAME|all [--replay]`, `call NAME`
    /// (a JSON input on stdin).
    Lfn(lfn::Args),
    /// The runtime's foreground host: `norsty run watch SYMBOL...`, `norsty run study
    /// --strategy NAME` (a test judged and explained), `norsty run trade` (the strategy on paper), `norsty run replay RUN`.
    /// Ctrl-C stops every agent of the host.
    Run(host::Args),
    /// The runtime's journal: `norsty journal list`, `norsty journal show RUN`.
    Journal {
        #[arg(default_value = "list")]
        what: String,
        run: Option<String>,
    },
    /// The process table of the running host (`--json` for the whole view with quotas).
    Ps {
        #[arg(long)]
        json: bool,
    },
    /// A signal to an agent of the running host: `norsty kill PID [--signal kill|term|stop|cont]`.
    Kill(host::KillArgs),
    /// Paper trading of a strategy: `norsty paper status | plan NAME | on NAME --capital N |
    /// off` (`on` only by a person at a terminal, with a typed confirmation).
    Paper(paper::Args),
    /// The kill switch: halts an account of the order path, no new order passes, its stops
    /// stay. `norsty halt [ACCOUNT | --all] [--reason TEXT]`.
    Halt {
        account: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long, default_value = "norsty halt")]
        reason: String,
    },
    /// Lifts a halt: asks to type `RESUME <account>` (or takes it from `--typed`); with
    /// `--all`, every halted account, on `RESUME ALL`.
    Resume {
        account: Option<String>,
        #[arg(long)]
        all: bool,
        #[arg(long)]
        typed: Option<String>,
    },
    /// A backup of the state that cannot be downloaded again (runs, trials,
    /// research) as one `tar.gz`: `norsty backup [--to DIR]`.
    Backup {
        #[arg(long)]
        to: Option<PathBuf>,
    },
    /// Unpacks a backup over `data/` and the state folder; what it replaces is moved aside.
    Restore { file: PathBuf },
}

/// The whole program: the arguments of this process, one command. Once the user has built
/// strategies of their own, the program with them takes over.
pub fn run() -> anyhow::Result<()> {
    let cli = Cli::parse();
    // Making and building strategies must work when the program with them does not.
    let makes = matches!(&cli.cmd, Cmd::Strategy(args) if args.makes());
    if !makes {
        own::hand_over();
    }
    command(cli.cmd)
}

/// [`run`] with the user's `own` strategies beside the built-in ones: the whole `main` of the
/// program that `norsty strategy build` makes.
pub fn run_with(own: &'static [Known]) -> anyhow::Result<()> {
    register(own)?;
    command(Cli::parse().cmd)
}

fn command(cmd: Cmd) -> anyhow::Result<()> {
    match cmd {
        Cmd::Data(args) => data::run(args),
        Cmd::Ingest { what } => ingest::run(&what),
        Cmd::Mcp(args) => mcp::run(&args),
        Cmd::Serve => serve::run(),
        Cmd::Call { method, arguments } => serve::call(method.as_deref(), &arguments),
        Cmd::Strategy(args) => strategy::run(&args),
        Cmd::Lfn(args) => lfn::run(&args),
        Cmd::Run(args) => host::run(&args),
        Cmd::Ps { json } => host::ps(json),
        Cmd::Journal { what, run } => host::journal(&what, run.as_deref()),
        Cmd::Kill(args) => host::kill(&args),
        Cmd::Paper(args) => paper::run(&args),
        Cmd::Halt { account, all, reason } => orders::halt(account, all, &reason),
        Cmd::Resume { account, all, typed } => orders::resume(account, all, typed),
        Cmd::Backup { to } => {
            let settings = Settings::load();
            let to = to.unwrap_or_else(|| backup::dir(&settings.root));
            let out = backup::backup(&settings.root, &settings.data, &to)?;
            let size = std::fs::metadata(&out).map_or(0, |m| m.len());
            println!("{} ({:.1} MB)", out.display(), size as f64 / 1e6);
            Ok(())
        }
        Cmd::Restore { file } => {
            let settings = Settings::load();
            for restored in backup::restore(&settings.root, &settings.data, &file)? {
                println!("restored {restored}");
            }
            Ok(())
        }
    }
}
