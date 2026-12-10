//! `norsty`: the command line of Norsty Terminal: the data download, the live feed the
//! Terminal reads, a Point & Figure chart from the local store, keys and the kill switch.

#![expect(
    clippy::disallowed_methods,
    reason = "the commands work in the user's present; agents read time only through the runtime's clock (run_cmd, lab_agents)"
)]

mod atlas_cmd;
mod autonomy_cmd;
mod backtest_cmd;
mod backup;
mod decisions;
mod demo_broker;
mod dsl_cmd;
mod eval_cmd;
mod feed;
mod feed_demo;
mod lab_agents;
mod lab_cmd;
mod lab_views;
mod lfn_cmd;
mod mcp;
mod memory_cmd;
mod news_cmd;
mod paper_cmd;
mod pnf_cmd;
mod programs_cmd;
mod run_cmd;
mod shapes_cmd;
mod sim_cmd;
mod store_cmd;
mod tokens_cmd;

use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "norsty",
    version,
    about = "Norsty Terminal's command line: data, feed, P&F, keys"
)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Debug, Subcommand)]
enum Cmd {
    /// The Terminal's Data place: `norsty data status`, `norsty data get bars|news|company
    /// SYM [--tf 1m|5m|15m|1h|1d] [--from YYYY-MM] [--to YYYY-MM|now]`,
    /// `norsty data list`, `norsty data rm KIND SYM`, `norsty data bars SYM [--refresh]`,
    /// `norsty data assets QUERY`: one JSON object each. `norsty data doctor [--days N]
    /// [--symbols A,B] [--json]`: the data quality check over the stored daily bars.
    Data {
        what: String,
        /// The kind and the symbol (`get bars AAPL`), or the symbol (`bars AAPL`).
        rest: Vec<String>,
        #[arg(long, default_value_t = 2520)]
        days: usize,
        #[arg(long, value_delimiter = ',')]
        symbols: Vec<String>,
        #[arg(long)]
        json: bool,
        #[arg(long, default_value = "1m")]
        tf: String,
        #[arg(long)]
        from: Option<String>,
        #[arg(long)]
        to: Option<String>,
        #[arg(long)]
        refresh: bool,
        #[arg(long)]
        limit: Option<usize>,
    },
    /// The Terminal's live link to Alpaca: commands on stdin, events on stdout as JSON
    /// lines (the market data stream, snapshots, movers and the paper account); never
    /// sends an order.
    Feed,
    /// The bulk download: `norsty ingest run | status | start | pause | resume | stop |
    /// daily | iex --symbols A,B [--minutes] [--since D]`.
    Ingest {
        what: String,
        #[arg(long, default_value_t = 5)]
        days: i64,
        #[arg(long, default_value = "2020-01-01")]
        since: String,
        #[arg(long)]
        no_backfill: bool,
        /// Stop when the process that started the run exits (the Terminal).
        #[arg(long)]
        with_parent: bool,
        #[arg(long, value_delimiter = ',')]
        symbols: Vec<String>,
        #[arg(long)]
        minutes: bool,
    },
    /// A Point & Figure chart of a symbol from the local store: its last columns.
    Pnf(pnf_cmd::Args),
    /// A small read-only MCP server over stdio for Claude: P&F readings and the scan.
    Mcp,
    /// Backtests the first strategy (pnf_trend) on a symbol from the local store; no orders.
    Backtest(backtest_cmd::Args),
    /// A strategy crate's backtest per symbol as the Terminal's Lab draws it (JSON); no orders.
    Lab(lab_cmd::Args),
    /// Lab's experiments on seeded synthetic markets: perturb, walk.
    Sim(sim_cmd::Args),
    /// The small atlas: what followed each pattern and count over the universe, by box,
    /// reversal and regime, before 2023 and held out; every group a trial in the ledger.
    Atlas(atlas_cmd::Args),
    /// The LLM functions' golden cases on each model: passed, cost, time.
    Eval(eval_cmd::Args),
    /// The agents' memory: facts as of a moment, recall by meaning, a run's memory rebuilt
    /// from its journal, the rules applied.
    Memory(memory_cmd::Args),
    /// Norsty Lisp, the strategy language: `norsty dsl check|fmt|show|grammar FILE.nrs`.
    Dsl(dsl_cmd::Args),
    /// Agents' programs: `norsty programs list|show|submit|gate|export` (the store and the gates).
    Programs(programs_cmd::Args),
    /// The autonomous paper mode's switch: `norsty autonomy on|off|status` (`on` only by a
    /// person at a terminal, with a typed confirmation).
    Autonomy(autonomy_cmd::Args),
    /// A symbol's daily P&F chart as its token string (`X7> O3< X5=`).
    Tokens(tokens_cmd::TokensArgs),
    /// A regular expression over the token strings of many symbols; each match with the date
    /// it became known.
    Grep(tokens_cmd::GrepArgs),
    /// P&F stretches in Qdrant Edge: `index`, `similar SYMBOL [--as-of D]`, `bench`, `labels
    /// [--k N]` (the retrieval gate), `gate` (the outcome gate).
    Shapes(shapes_cmd::Args),
    /// The news index: `sync`, `embed`, `build`, `search QUERY [--symbol S] [--as-of D]`.
    News(news_cmd::Args),
    /// The LLM functions: `list`, `show NAME`, `golden NAME|all [--replay]`, `call NAME`
    /// (a JSON input on stdin).
    Lfn(lfn_cmd::Args),
    /// The runtime's foreground host: `norsty run read SYMBOL...` (a `read_chart` process a
    /// symbol), `norsty run watch SYMBOL... [--every S]` (a watcher a symbol under a
    /// supervisor), `norsty run replay RUN` (a read run again from its journal, no model
    /// call), and the agents: `research`, `think` (researcher, critic, auditor), `write
    /// --name N` (a thesis into a DSL program), `trade`, `analyse`, `shadow`. Ctrl-C stops
    /// every agent of the host.
    Run(run_cmd::Args),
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
    Kill(run_cmd::KillArgs),
    /// The first strategy's plan for the next session; `--send` places it on Alpaca paper.
    Paper(paper_cmd::Args),
    /// Keys in the macOS Keychain: `norsty keys list` (where each comes from, no values),
    /// `norsty keys set NAME` (the value from stdin), `norsty keys delete NAME`,
    /// `norsty keys import` (copies the secrets of `.env` into the Keychain).
    Keys {
        #[arg(default_value = "list")]
        what: String,
        name: Option<String>,
    },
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
    /// The emulated ledger: its events and accounts.
    Emu,
    /// A chart from its spec (JSON, `norsty_charts::Chart`) into SVG.
    Chart {
        spec: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 900.0)]
        width: f32,
        #[arg(long, default_value_t = 420.0)]
        height: f32,
        /// The light palette (reports); the default is the Terminal's dark look.
        #[arg(long)]
        light: bool,
    },
    /// A backup of the state that cannot be downloaded again (the emulator's log, runs,
    /// trials, research) as one `tar.gz`: `norsty backup [--to DIR]`.
    Backup {
        #[arg(long)]
        to: Option<PathBuf>,
    },
    /// Unpacks a backup over `data/` and the state folder; what it replaces is moved aside.
    Restore { file: PathBuf },
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Data { what, days, symbols, json, .. } if what == "doctor" => {
            data_doctor(days, &symbols, json)
        }
        Cmd::Data { what, rest, days: _, symbols: _, json: _, tf, from, to, refresh, limit } => {
            store_cmd::run(&what, &store_cmd::Args { rest, tf, from, to, refresh, limit })
        }
        Cmd::Feed => feed::run(),
        Cmd::Ingest { what, days, since, no_backfill, with_parent, symbols, minutes } => ingest(
            &what,
            &IngestArgs { days, since, backfill: !no_backfill, with_parent, symbols, minutes },
        ),
        Cmd::Pnf(args) => pnf_cmd::run(&args),
        Cmd::Mcp => mcp::run(),
        Cmd::Backtest(args) => backtest_cmd::run_cmd(&args),
        Cmd::Lab(args) => lab_cmd::run_cmd(&args),
        Cmd::Sim(args) => sim_cmd::run_cmd(&args),
        Cmd::Atlas(args) => atlas_cmd::run_cmd(&args),
        Cmd::Eval(args) => eval_cmd::run_cmd(&args),
        Cmd::Memory(args) => memory_cmd::run_cmd(&args),
        Cmd::Dsl(args) => dsl_cmd::run_cmd(&args),
        Cmd::Programs(args) => programs_cmd::run_cmd(&args),
        Cmd::Autonomy(args) => autonomy_cmd::run_cmd(&args),
        Cmd::Tokens(args) => tokens_cmd::tokens_cmd(&args),
        Cmd::Grep(args) => tokens_cmd::grep_cmd(&args),
        Cmd::Shapes(args) => shapes_cmd::run_cmd(&args),
        Cmd::News(args) => news_cmd::run_cmd(&args),
        Cmd::Lfn(args) => lfn_cmd::run_cmd(&args),
        Cmd::Run(args) => run_cmd::run_cmd(&args),
        Cmd::Ps { json } => run_cmd::ps_cmd(json),
        Cmd::Journal { what, run } => run_cmd::journal_cmd(&what, run.as_deref()),
        Cmd::Kill(args) => run_cmd::kill_cmd(&args),
        Cmd::Paper(args) => paper_cmd::run_cmd(&args),
        Cmd::Keys { what, name } => keys_cmd(&what, name.as_deref()),
        Cmd::Halt { account, all, reason } => orders_halt(account, all, &reason),
        Cmd::Resume { account, all, typed } => orders_resume(account, all, typed),
        Cmd::Emu => emu_status(),
        Cmd::Chart { spec, out, width, height, light } => {
            let chart: norsty_charts::Chart =
                serde_json::from_str(&std::fs::read_to_string(&spec)?)?;
            let scene = norsty_charts::layout(&chart, width, height);
            let palette = if light {
                norsty_charts::svg::Palette::LIGHT
            } else {
                norsty_charts::svg::Palette::DARK
            };
            std::fs::write(&out, norsty_charts::svg::to_svg(&scene, &palette))?;
            println!("{} written ({} ops)", out.display(), scene.ops.len());
            Ok(())
        }
        Cmd::Backup { to } => {
            let settings = norsty_core::config::Settings::load();
            let to = to.unwrap_or_else(|| backup::dir(&settings.root));
            let out = backup::backup(&settings.root, &settings.data, &to)?;
            let size = std::fs::metadata(&out).map_or(0, |m| m.len());
            println!("{} ({:.1} MB)", out.display(), size as f64 / 1e6);
            Ok(())
        }
        Cmd::Restore { file } => {
            let settings = norsty_core::config::Settings::load();
            for restored in backup::restore(&settings.root, &settings.data, &file)? {
                println!("restored {restored}");
            }
            Ok(())
        }
    }
}

#[derive(Debug)]
struct IngestArgs {
    days: i64,
    since: String,
    backfill: bool,
    with_parent: bool,
    symbols: Vec<String>,
    minutes: bool,
}

fn download_client(
    settings: &norsty_core::config::Settings,
) -> anyhow::Result<norsty_ingest::client::DataClient> {
    let endpoint = norsty_alpaca::download::endpoint(settings).map_err(anyhow::Error::msg)?;
    Ok(norsty_ingest::client::DataClient::new(endpoint, None)?)
}

fn ingest(what: &str, args: &IngestArgs) -> anyhow::Result<()> {
    let settings = norsty_core::config::Settings::load();
    let layout = norsty_ingest::layout::Layout::new(&settings.data);
    let control = norsty_ingest::control::Control::new(&layout.meta());
    match what {
        "run" => {
            if args.with_parent && control.mode() == "stop" {
                println!("stopped");
                return Ok(());
            }
            std::fs::create_dir_all(layout.logs())?;
            let endpoint =
                norsty_alpaca::download::endpoint(&settings).map_err(anyhow::Error::msg)?;
            match norsty_ingest::run(&settings, endpoint, args.backfill, args.with_parent)? {
                Some(state) if state == "error" => {
                    println!("{state}");
                    std::process::exit(1);
                }
                Some(state) => println!("{state}"),
                None => println!("another ingest run is active"),
            }
        }
        "status" => {
            let mut status = control.read_status();
            status.insert(
                "alive".into(),
                serde_json::json!(norsty_ingest::control::is_alive(&status)),
            );
            status.insert("mode".into(), serde_json::json!(control.mode()));
            let db = norsty_ingest::jobs::JobDb::open(&layout.meta().join("ingest.db"))?;
            let layers: serde_json::Map<String, serde_json::Value> = norsty_ingest::runner::LAYERS
                .iter()
                .map(|(k, _)| ((*k).to_string(), serde_json::json!(db.counts(k))))
                .collect();
            status.insert("layers".into(), serde_json::Value::Object(layers));
            status.insert(
                "marks".into(),
                serde_json::json!(
                    db.marks()
                        .into_iter()
                        .map(|(k, v)| (k, v.0))
                        .collect::<std::collections::BTreeMap<_, _>>()
                ),
            );
            println!("{}", serde_json::to_string_pretty(&serde_json::Value::Object(status))?);
        }
        "start" | "resume" => {
            control.set_mode("run").map_err(anyhow::Error::msg)?;
            if what == "start" && !norsty_ingest::control::is_alive(&control.read_status()) {
                launch_detached(&settings)?;
                println!("started (detached)");
            }
        }
        "pause" | "stop" => control.set_mode(what).map_err(anyhow::Error::msg)?,
        "iex" => {
            anyhow::ensure!(!args.symbols.is_empty(), "name the symbols: --symbols AAPL,MSFT");
            let from: jiff::civil::Date = args.since.parse()?;
            let symbols: Vec<String> = args.symbols.iter().map(|x| x.to_uppercase()).collect();
            let layout = norsty_ingest::layout::Layout::new(&settings.data).with_feed("iex");
            let calendar = norsty_ingest::layout::Calendar::load(&layout)?;
            let client = download_client(&settings)?;
            let (daily, minute) = norsty_ingest::bars::iex_history(
                &client,
                &layout,
                &calendar,
                &symbols,
                from,
                args.minutes,
            )?;
            println!(
                "IEX history: {daily} daily bars{} into {}",
                if args.minutes { format!(", {minute} minute bars") } else { String::new() },
                settings.data.join("bars").join("feed=iex").display()
            );
        }
        "daily" => {
            let client = download_client(&settings)?;
            let symbols = norsty_ingest::bars::daily_symbols(
                &layout,
                &norsty_ingest::meta::universe(&layout)?,
            )?;
            let end = norsty_ingest::layout::ny_day(jiff::Timestamp::now());
            let start = end.checked_sub(jiff::Span::new().days(args.days))?;
            let fetched = norsty_ingest::bars::daily_tail(&client, &layout, &symbols, start, end)?;
            println!("daily: {fetched} bars fetched for {} symbols since {start}", symbols.len());
        }
        other => anyhow::bail!(
            "norsty ingest run | status | start | pause | resume | stop | daily | iex, not {other}"
        ),
    }
    Ok(())
}

/// Starts `norsty ingest run` in its own process group, logging to `data/logs`.
fn launch_detached(settings: &norsty_core::config::Settings) -> anyhow::Result<()> {
    use std::os::unix::process::CommandExt as _;
    let logs = settings.data.join("logs");
    std::fs::create_dir_all(&logs)?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(logs.join("ingest-detached.log"))?;
    let exe = std::env::current_exe()?;
    std::process::Command::new(exe)
        .args(["ingest", "run"])
        .current_dir(&settings.root)
        .stdin(std::process::Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0)
        .spawn()?;
    Ok(())
}

fn data_doctor(days: usize, symbols: &[String], json: bool) -> anyhow::Result<()> {
    let settings = norsty_core::config::Settings::load();
    let store = norsty_data::Store::open(&settings.data)?;
    let now = jiff::Timestamp::now().as_second();
    let report = norsty_data::quality::check_capped(&store, days, now, usize::MAX);
    let want: std::collections::BTreeSet<String> =
        symbols.iter().map(|x| x.to_uppercase()).collect();
    let issues: Vec<&serde_json::Value> = report["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|i| want.is_empty() || want.contains(i["symbol"].as_str().unwrap_or("")))
        .collect();
    if json {
        println!("{}", serde_json::to_string_pretty(&issues)?);
        return Ok(());
    }
    let mut by_symbol: std::collections::BTreeMap<&str, std::collections::BTreeMap<&str, usize>> =
        std::collections::BTreeMap::new();
    for issue in &issues {
        *by_symbol
            .entry(issue["symbol"].as_str().unwrap_or(""))
            .or_default()
            .entry(issue["kind"].as_str().unwrap_or(""))
            .or_default() += 1;
    }
    println!(
        "{}: {} symbols checked through {}, {} findings",
        settings.data.display(),
        report["symbols"],
        report["last_closed"].as_str().unwrap_or("?"),
        issues.len()
    );
    for (symbol, kinds) in &by_symbol {
        let kinds: Vec<String> = kinds.iter().map(|(k, n)| format!("{k} {n}")).collect();
        println!("  {:<6} {}", if symbol.is_empty() { "(all)" } else { symbol }, kinds.join(", "));
    }
    for issue in issues.iter().filter(|i| i["level"] == "error").take(20) {
        println!(
            "  error {} {} {}: {}",
            issue["symbol"].as_str().unwrap_or(""),
            issue["date"].as_str().unwrap_or(""),
            issue["kind"].as_str().unwrap_or(""),
            issue["detail"].as_str().unwrap_or("")
        );
    }
    Ok(())
}

fn keys_cmd(what: &str, name: Option<&str>) -> anyhow::Result<()> {
    use norsty_core::keys;
    let known = |n: &str| -> anyhow::Result<()> {
        anyhow::ensure!(
            keys::NAMES.contains(&n),
            "unknown key {n}; known: {}",
            keys::NAMES.join(", ")
        );
        Ok(())
    };
    match what {
        "list" => {
            for (n, from) in norsty_core::config::Settings::key_sources() {
                println!("{n:<22} {from}");
            }
        }
        "set" => {
            let n = name.ok_or_else(|| {
                anyhow::anyhow!("norsty keys set NAME (the value comes from stdin)")
            })?;
            known(n)?;
            let mut value = String::new();
            std::io::stdin().read_line(&mut value)?;
            let value = value.trim();
            anyhow::ensure!(!value.is_empty(), "no value on stdin");
            keys::set(n, value).map_err(anyhow::Error::msg)?;
            println!("{n}: stored in the Keychain");
        }
        "delete" => {
            let n = name.ok_or_else(|| anyhow::anyhow!("norsty keys delete NAME"))?;
            known(n)?;
            keys::delete(n).map_err(anyhow::Error::msg)?;
            println!("{n}: removed from the Keychain");
        }
        "import" => {
            let pairs = norsty_core::config::Settings::dotenv_secrets();
            for (k, v) in &pairs {
                keys::set(k, v).map_err(anyhow::Error::msg)?;
                println!("{k}: copied to the Keychain");
            }
            println!(
                "{} keys copied; .env is unchanged: remove those lines from it yourself.",
                pairs.len()
            );
        }
        other => anyhow::bail!("norsty keys list | set NAME | delete NAME | import, not {other}"),
    }
    Ok(())
}

fn now_millis() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// The accounts the kill switch reaches: the configured ones, and on a demo store the demo's
/// (stage D4; its session copies the halt at each look).
fn accounts_here() -> anyhow::Result<Vec<norsty_orders::AccountConf>> {
    let mut accounts = norsty_orders::accounts::configured().map_err(anyhow::Error::msg)?;
    let data = norsty_core::config::Settings::load().data;
    if norsty_data::demo::is_demo(&data) {
        accounts.push(norsty_orders::AccountConf::new(
            &data,
            "demo",
            norsty_orders::Venue::Emu,
            norsty_orders::Limits::emu(),
        ));
    }
    Ok(accounts)
}

fn orders_halt(account: Option<String>, all: bool, reason: &str) -> anyhow::Result<()> {
    let accounts = accounts_here()?;
    let pick: Vec<&norsty_orders::AccountConf> = match (account, all) {
        (Some(_), true) => anyhow::bail!("an account or --all, not both"),
        (Some(n), false) => {
            vec![norsty_orders::accounts::find(&accounts, &n).map_err(anyhow::Error::msg)?]
        }
        (None, true) => accounts.iter().collect(),
        (None, false) if accounts.len() == 1 => vec![&accounts[0]],
        (None, false) => anyhow::bail!(
            "several accounts ({}): name one or pass --all",
            accounts.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", ")
        ),
    };
    for account in pick {
        norsty_orders::accounts::halt(account, reason, now_millis())?;
        println!(
            "{} halted: {}",
            account.name,
            norsty_orders::accounts::halted(account).unwrap_or_default()
        );
    }
    Ok(())
}

fn orders_resume(account: Option<String>, all: bool, typed: Option<String>) -> anyhow::Result<()> {
    let accounts = accounts_here()?;
    let account = match (account, all) {
        (Some(_), true) => anyhow::bail!("an account or --all, not both"),
        (None, false) => anyhow::bail!("name the account, or pass --all"),
        (None, true) => {
            anyhow::ensure!(
                typed.as_deref().map(str::trim) == Some("RESUME ALL"),
                "type RESUME ALL"
            );
            for a in accounts.iter().filter(|a| norsty_orders::accounts::halted(a).is_some()) {
                norsty_orders::accounts::resume(
                    a,
                    &norsty_orders::accounts::resume_text(a),
                    now_millis(),
                )
                .map_err(|e| anyhow::anyhow!("{e}"))?;
                println!("{} resumed", a.name);
            }
            return Ok(());
        }
        (Some(name), false) => name,
    };
    let account = norsty_orders::accounts::find(&accounts, &account).map_err(anyhow::Error::msg)?;
    let Some(why) = norsty_orders::accounts::halted(account) else {
        println!("{} is not halted", account.name);
        return Ok(());
    };
    let want = norsty_orders::accounts::resume_text(account);
    let typed = match typed {
        Some(t) => t,
        None => {
            eprintln!("{} is halted: {why}", account.name);
            eprint!("type \"{want}\" to resume: ");
            let mut line = String::new();
            std::io::stdin().read_line(&mut line)?;
            line
        }
    };
    norsty_orders::accounts::resume(account, &typed, now_millis())
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    println!("{} resumed", account.name);
    Ok(())
}

fn emu_status() -> anyhow::Result<()> {
    let settings = norsty_core::config::Settings::load();
    let path = norsty_emu::log::ledger_path(&settings.data).map_err(anyhow::Error::msg)?;
    anyhow::ensure!(path.exists(), "no ledger at {}", path.display());
    let clock: norsty_core::clock::SharedClock =
        std::sync::Arc::new(norsty_core::clock::SystemClock);
    let ledger = norsty_emu::Ledger::open(&path, clock)?;
    let events = ledger.events()?.len();
    let emulator = norsty_emu::emulator::Emulator::new(
        ledger,
        &settings.data,
        std::sync::Arc::new(norsty_emu::emulator::NoActions),
    );
    let accounts: Vec<serde_json::Value> = norsty_emu::venues::emulated()
        .map(|venue| {
            let mut summary = emulator.summary(venue, &std::collections::BTreeMap::new());
            summary["open_orders"] = emulator.orders(Some(venue), "open", 1000).len().into();
            summary
        })
        .collect();
    println!(
        "{}",
        serde_json::to_string_pretty(&serde_json::json!({"events": events, "accounts": accounts}))?
    );
    Ok(())
}
