//! `norsty run`, `norsty ps`, `norsty kill`: the runtime's foreground host. No daemon: the
//! host runs its agents while it is open and stops them when it closes (Ctrl-C). It writes
//! the process table to `data/runtime/ps.json` every second, which `norsty ps` reads, and
//! takes signals that `norsty kill` leaves in `data/state.db` (area `runtime.signals`).
//!
//! - `norsty run read SYMBOL...`: a short process a symbol, `read_chart` on its blind daily
//!   chart as of the last closed bar.
//! - `norsty run watch SYMBOL... [--every SECONDS]`: a long process a symbol under one
//!   supervisor; on each new column it calls `describe_column`.
//! - `norsty run replay RUN`: a `read` run again from its journal: the world's clock at the
//!   run's start, every answer from the journal, no model call; it says whether every call
//!   met the same input and got the same answer.
//!
//! Every run is journaled in `data/runtime/journal.db` (`norsty journal list|show RUN`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use norsty_agents::blind::{self, BlindChart};
use norsty_agents::functions::describe_column::DescribeColumn;
use norsty_agents::functions::news_context::{Breakout, NewsContextFn};
use norsty_agents::functions::read_chart::ReadChart;
use norsty_core::bars::Bars;
use norsty_lfn::Capability;
use norsty_lfn::cache::Mode;
use norsty_runtime::clock::{Pace, RunClock};
use norsty_runtime::journal::Journal;
use norsty_runtime::memory::{NewFact, Scope};
use norsty_runtime::quota::{Limits, Quotas};
use norsty_runtime::supervisor::{Child, Restart, Supervisor, supervise};
use norsty_runtime::world::World;
use norsty_runtime::{Pid, Priority, Runtime, Signal, Spawn};
use parking_lot::Mutex;
use serde_json::json;

use norsty_api::control::SIGNALS;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// read | watch | research | analyse | shadow | write | think | trade (or replay RUN)
    what: String,
    symbols: Vec<String>,
    /// The pinned strategy of `analyse` and `shadow`.
    #[arg(long, default_value = "pnf_trend")]
    strategy: String,
    /// Every class on a local model (`4b`, `1.7b`, `8b`) instead of Claude.
    #[arg(long)]
    local: Option<String>,
    /// Seconds between a watcher's looks at its bars.
    #[arg(long, default_value_t = 60)]
    every: u64,
    /// The group's dollars a day (what the subscription's calls would cost).
    #[arg(long, default_value_t = 5.0)]
    usd_per_day: f64,
    /// Model calls in flight a group.
    #[arg(long, default_value_t = 2)]
    in_flight: u32,
    /// Runs on history from this day (YYYY-MM-DD, the New York midnight).
    #[arg(long)]
    from: Option<String>,
    /// Ends the run at this day's New York midnight (default: the real now).
    #[arg(long)]
    until: Option<String>,
    /// The clock's pace with `--from`: `1x`, `10x`, `100x` or `fast` (default 1x).
    #[arg(long)]
    pace: Option<String>,
    /// `write`: the program's name.
    #[arg(long)]
    name: Option<String>,
    /// `write`: what the program is to test.
    #[arg(long)]
    thesis: Option<String>,
    /// A local model (`4b`, `1.7b`, `8b`) that answers when the quota refuses a call.
    #[arg(long)]
    fallback: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct KillArgs {
    pid: u64,
    /// kill | term | stop | cont
    #[arg(long, default_value = "kill")]
    signal: String,
}

/// The local store as the runtime's world: bars closed by the runtime's now, and the news
/// index's headlines available by then.
#[derive(Debug)]
struct StoreWorld {
    store: Mutex<norsty_data::Store>,
    data: PathBuf,
    /// Opened at the first headline asked for: most runs read none.
    news: std::sync::OnceLock<Result<norsty_search::NewsIndex, String>>,
}

/// Headlines a function reads around one moment: enough to tell a reason, few enough to
/// keep the call small.
const HEADLINES: usize = 12;

impl World for StoreWorld {
    fn bars(&self, symbol: &str, tf: &str, as_of_ms: i64) -> Result<Bars, String> {
        let bars = self
            .store
            .lock()
            .bars(
                symbol,
                tf,
                None,
                None,
                None,
                norsty_data::SessionSel::Rth,
                norsty_data::Adjust::Split,
            )
            .map_err(|e| e.to_string())?;
        Ok(bars.closed_by(tf, as_of_ms / 1000))
    }

    fn headlines(&self, symbol: &str, since_ms: i64, as_of_ms: i64) -> Result<Vec<String>, String> {
        let news = self
            .news
            .get_or_init(|| {
                norsty_search::NewsIndex::open(&self.data, None).map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| format!("no news index: {e}"))?;
        let items = news
            .recent(&symbol.to_uppercase(), since_ms / 1000, as_of_ms / 1000)
            .map_err(|e| e.to_string())?;
        Ok(items
            .iter()
            .rev()
            .filter_map(|item| item["headline"].as_str().map(str::to_owned))
            .take(HEADLINES)
            .collect())
    }
}

fn table(data: &Path) -> PathBuf {
    norsty_api::paths::process_table(data)
}

/// The signal that became known at the newest bar of the 1% x 3 close chart (`Double Buy`),
/// if one did: a breakout to read the news around.
fn breakout_now(bars: &Bars) -> Option<String> {
    let chart = blind::chart(&bars.c, 1.0, 3)?;
    let newest = bars.c.len().checked_sub(1)?;
    let events = norsty_pnf::patterns::find(&chart, &norsty_pnf::patterns::Rules::default());
    let event = events.iter().rev().find(|e| e.bar == newest)?;
    let debug = format!("{:?}", event.pattern);
    let name = debug.split([' ', '{', '(']).next().unwrap_or_default().to_owned();
    Some(format!("{name} {:?}", event.side))
}

fn view(bars: &Bars) -> Result<(BlindChart, usize), String> {
    let chart = blind::chart(&bars.c, 1.0, 3).ok_or("no chart")?;
    let columns = chart.columns.len();
    let view = BlindChart::of(&chart, 1.0, 24, 6).ok_or("fewer than six columns")?;
    Ok((view, columns))
}

pub fn journal_path(data: &Path) -> PathBuf {
    norsty_api::paths::journal(data)
}

/// A day's New York midnight, epoch ms.
fn day_ms(day: &str) -> anyhow::Result<i64> {
    let date: jiff::civil::Date = day.parse()?;
    Ok(norsty_core::time::ny_midnight(date) * 1000)
}

/// What a run does and on which clock.
struct Plan {
    what: String,
    symbols: Vec<String>,
    every: u64,
    pace: Pace,
    start_ms: i64,
    /// The run ends here (history and replays); a live run ends on Ctrl-C.
    until_ms: Option<i64>,
    replaying: Option<String>,
}

/// The run's plan and the `lfn` runner it calls through.
fn plan(args: &Args, journal: &Journal) -> anyhow::Result<(Plan, norsty_lfn::Runner)> {
    if args.what == "replay" {
        let run = args.symbols.first().ok_or_else(|| anyhow::anyhow!("replay RUN: which run"))?;
        let original = journal.run(run)?;
        let what = original.what["what"].as_str().unwrap_or("").to_owned();
        anyhow::ensure!(
            matches!(what.as_str(), "read" | "watch" | "shadow"),
            "a {what} run does not replay: only read, watch and shadow runs call nothing live"
        );
        let symbols: Vec<String> = original.what["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect();
        let runner = crate::lfn_cmd::runner_with(journal.cache_of(&original.run)?, Mode::Replay)?;
        let plan = Plan {
            what,
            symbols,
            every: original.what["every"].as_u64().unwrap_or(args.every),
            pace: Pace::Fast,
            start_ms: original.started_ms,
            until_ms: Some(match original.ended_ms {
                Some(end) => end,
                // A run killed with its host has no end: its last event is.
                None => journal
                    .events(&original.run)?
                    .iter()
                    .filter_map(|e| e["at"].as_i64())
                    .max()
                    .unwrap_or(original.started_ms),
            }),
            replaying: Some(original.run),
        };
        return Ok((plan, runner));
    }
    let runner = match &args.local {
        Some(name) => crate::lfn_cmd::runner_local(Mode::Auto, name)?,
        None => crate::lfn_cmd::runner(Mode::Auto)?,
    };
    let wall = norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock);
    let (pace, start_ms, until_ms) = match &args.from {
        None => {
            anyhow::ensure!(
                args.pace.is_none() && args.until.is_none(),
                "--pace and --until go with --from (a run on history)"
            );
            (Pace::Live, wall, None)
        }
        Some(from) => {
            let pace =
                Pace::parse(args.pace.as_deref().unwrap_or("1x")).map_err(anyhow::Error::msg)?;
            anyhow::ensure!(pace != Pace::Live, "a run on history has a speed or fast, not live");
            let until = args.until.as_deref().map(day_ms).transpose()?.unwrap_or(wall).min(wall);
            let start = day_ms(from)?;
            anyhow::ensure!(start < until, "--from must be before --until and before now");
            (pace, start, Some(until))
        }
    };
    let plan = Plan {
        what: args.what.clone(),
        symbols: args.symbols.clone(),
        every: args.every,
        pace,
        start_ms,
        until_ms,
        replaying: None,
    };
    Ok((plan, runner))
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    anyhow::ensure!(
        !args.symbols.is_empty() || matches!(args.what.as_str(), "research" | "write" | "trade"),
        "name at least one symbol (or the run to replay)"
    );
    let data = norsty_core::config::Settings::load().data;
    let journal = Arc::new(Journal::open(&journal_path(&data))?);
    let (plan, runner) = plan(args, &journal)?;
    let world = StoreWorld {
        store: Mutex::new(norsty_data::Store::open(&data)?),
        data: data.clone(),
        news: std::sync::OnceLock::new(),
    };
    let quotas = Quotas::default();
    let limits = Limits {
        tokens_per_minute: None,
        usd_per_day: Some(args.usd_per_day),
        in_flight: Some(args.in_flight),
    };
    quotas.set("read", limits);
    quotas.set("watch", limits);
    quotas.set("research", limits);
    quotas.set("write", limits);
    // A replay or a run on history gets a fresh memory: the live memory knows later facts,
    // and what a replayed run remembered is in its journal.
    let memory = if plan.pace == Pace::Live {
        crate::memory_cmd::open(&data)?
    } else {
        norsty_runtime::memory::Memory::in_memory(norsty_runtime::memory::Rules::default())?
    };
    // Virtual time needs tokio's paused clock, which only a single-threaded runtime has.
    let runtime = if plan.pace == Pace::Fast {
        tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build()?
    } else {
        tokio::runtime::Runtime::new()?
    };
    runtime.block_on(async {
        // Processes with the McpTool capability may call this binary's own MCP server.
        let own = std::env::current_exe()?.to_string_lossy().into_owned();
        let rt = Runtime::new(Arc::new(runner), Arc::new(world), quotas)
            .with_clock(Arc::new(RunClock::of(plan.pace, plan.start_ms)))
            .with_memory(Arc::new(memory))
            .with_mcp_server("norsty", vec![own, "mcp".to_owned()]);
        let rt = match &args.fallback {
            Some(local) => rt.with_fallback(Arc::new(crate::lfn_cmd::runner_local(Mode::Auto, local)?)),
            None => rt,
        };
        let mut asked = json!({ "what": plan.what, "symbols": plan.symbols, "every": plan.every });
        if let Some(original) = &plan.replaying {
            asked["replay_of"] = json!(original);
        }
        if plan.pace != Pace::Live {
            asked["pace"] = json!(plan.pace);
            asked["until_ms"] = json!(plan.until_ms);
        }
        let run = journal.begin(&asked, rt.now())?;
        eprintln!("run {run}");
        let writer = journal.attach(&rt, &run);
        let hosted = host(&rt, &plan, args, &data).await;
        rt.detach();
        if let Err(e) = writer.await {
            eprintln!("the journal writer: {e}");
        }
        journal.end(&run, rt.now())?;
        hosted?;
        if let Some(original) = &plan.replaying {
            let mut before = journal.calls(original)?;
            let mut after = journal.calls(&run)?;
            // Processes run side by side: compare the calls as sets, not by arrival.
            before.sort_by(|a, b| a.1.cmp(&b.1));
            after.sort_by(|a, b| a.1.cmp(&b.1));
            let same = before == after;
            println!("{}", json!({ "replay_of": original, "run": run, "calls": after.len(), "identical": same }));
            anyhow::ensure!(same, "the replay differs from {original}: {} calls against {}", after.len(), before.len());
        }
        anyhow::Ok(())
    })
}

pub fn journal_cmd(what: &str, run: Option<&str>) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    let journal = Journal::open(&journal_path(&data))?;
    match (what, run) {
        ("list", _) => {
            for r in journal.runs()? {
                println!("{}", serde_json::to_string(&r)?);
            }
        }
        ("show", Some(run)) => {
            for e in journal.events(run)? {
                println!("{e}");
            }
        }
        _ => anyhow::bail!("norsty journal list | show RUN"),
    }
    Ok(())
}

async fn host(rt: &Runtime, plan: &Plan, args: &Args, data: &Path) -> anyhow::Result<()> {
    let (what, symbols, every) = (plan.what.as_str(), plan.symbols.as_slice(), plan.every);
    let mut events = rt.subscribe();
    match what {
        "read" => {
            for symbol in symbols {
                let symbol = symbol.to_uppercase();
                let spec = Spawn::new(&format!("read {symbol}"), "read", Priority::Interactive)
                    .with(Capability::Bars);
                rt.spawn(spec, None, move |ctx| async move {
                    let bars = ctx.bars(&symbol, "1d").await.map_err(|e| e.to_string())?;
                    let (chart, _) = view(&bars)?;
                    let reading = ctx.llm(&ReadChart, &chart).await.map_err(|e| e.to_string())?;
                    println!("{}", json!({ "symbol": symbol, "reading": reading.output, "cached": reading.cached }));
                    Ok(())
                });
            }
        }
        "watch" => {
            let every = Duration::from_secs(every.max(1));
            let children = symbols
                .iter()
                .map(|symbol| {
                    let symbol = symbol.to_uppercase();
                    Child {
                        spawn: Spawn::new(&format!("watch {symbol}"), "watch", Priority::Trading).with(Capability::Bars).with(Capability::Memory).with(Capability::Search),
                        restart: Restart::Permanent,
                        body: Arc::new(move |ctx| {
                            let symbol = symbol.clone();
                            Box::pin(async move {
                                let mut seen = 0;
                                while !ctx.terminating() {
                                    let bars = ctx.bars(&symbol, "1d").await.map_err(|e| e.to_string())?;
                                    let (chart, columns) = view(&bars)?;
                                    if columns != seen {
                                        let said = ctx.llm(&DescribeColumn, &chart).await.map_err(|e| e.to_string())?;
                                        println!("{}", json!({ "symbol": symbol, "columns": columns, "column": said.output }));
                                        let value = serde_json::to_value(&said.output).unwrap_or_default();
                                        let text = format!("{symbol} column {columns}: {value}");
                                        let fact = NewFact::new(&symbol, "last_column", value, &text);
                                        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
                                        // A breakout at this bar: what the news known by now says
                                        // about it (A2r.1). A world without news skips it.
                                        if let Some(signal) = breakout_now(&bars)
                                            && let Ok(headlines) = ctx.headlines(&symbol, 14).await
                                            && !headlines.is_empty()
                                        {
                                            let input = Breakout { signal: signal.clone(), headlines };
                                            let news = ctx.llm(&NewsContextFn, &input).await.map_err(|e| e.to_string())?;
                                            let value = serde_json::to_value(&news.output).unwrap_or_default();
                                            let text = format!("{symbol} {signal}: {}", news.output.summary);
                                            let fact = NewFact::new(&symbol, "news_context", value, &text);
                                            ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
                                        }
                                        seen = columns;
                                    }
                                    ctx.sleep(every).await.map_err(|e| e.to_string())?;
                                }
                                Ok(())
                            })
                        }),
                    }
                })
                .collect();
            supervise(
                rt,
                None,
                Supervisor {
                    spawn: Spawn::new("watchers", "watch", Priority::Trading),
                    max_restarts: 5,
                    period: Duration::from_secs(600),
                    children,
                },
            );
        }
        "research" => crate::research_agents::research(rt, data)?,
        "think" => {
            crate::research_agents::think(rt, symbols, Duration::from_secs(every.max(1)), data)
        }
        "trade" => crate::research_agents::trade(rt, Duration::from_secs(every.max(1)), data)?,
        "write" => {
            let name = args
                .name
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("norsty run write --name NAME --thesis TEXT"))?;
            let thesis = args
                .thesis
                .as_deref()
                .ok_or_else(|| anyhow::anyhow!("norsty run write --name NAME --thesis TEXT"))?;
            crate::research_agents::write(rt, name, thesis, data)?;
        }
        "analyse" => crate::research_agents::analyse(rt, &args.strategy, symbols)?,
        "shadow" => {
            for symbol in symbols {
                crate::research_agents::shadow(
                    rt,
                    &args.strategy,
                    symbol,
                    Duration::from_secs(every.max(1)),
                )?;
            }
        }
        other => {
            anyhow::bail!(
                "norsty run read|watch|research|analyse|shadow|write|think|trade, not {other}"
            )
        }
    }

    // On history the run ends at `until` on the runtime's clock.
    if let Some(until) = plan.until_ms {
        let stopper = rt.clone();
        tokio::spawn(async move {
            stopper.clock().sleep_until(until).await;
            stopper.shutdown();
        });
    }
    if plan.pace == Pace::Fast {
        // Virtual time: no process table or signals (a second of it passes in no time);
        // the run is over when its processes are.
        rt.wait_all().await;
        while let Ok(event) = events.try_recv() {
            eprintln!("{}", serde_json::to_string(&event)?);
        }
        return Ok(());
    }

    let state = norsty_core::state::State::open(data).map_err(anyhow::Error::msg)?;
    let path = table(data);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                eprintln!("closing: every agent of this host stops");
                rt.shutdown();
                break;
            }
            Some(event) = events.recv() => {
                eprintln!("{}", serde_json::to_string(&event)?);
            }
            _ = tick.tick() => {
                for (key, signal) in state.all(SIGNALS) {
                    let pid = signal["pid"].as_u64().map(Pid);
                    let sig = signal["signal"].as_str().and_then(Signal::parse);
                    if let (Some(pid), Some(sig)) = (pid, sig) && !rt.signal(pid, sig) {
                        eprintln!("no live process {pid}");
                    }
                    if let Err(e) = state.remove(SIGNALS, &key) {
                        eprintln!("a signal stays: {e}");
                    }
                }
                let ps = json!({
                    "host": std::process::id(),
                    "at": rt.now(),
                    "pace": rt.clock().pace(),
                    "what": plan.what,
                    "until_ms": plan.until_ms,
                    "processes": rt.ps(),
                    "quotas": rt.quotas().usage(rt.now()),
                });
                std::fs::write(&path, serde_json::to_vec_pretty(&ps)?)?;
                if rt.live() == 0 {
                    break;
                }
            }
        }
    }
    while rt.live() > 0 {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    while let Ok(event) = events.try_recv() {
        eprintln!("{}", serde_json::to_string(&event)?);
    }
    if let Err(e) = std::fs::remove_file(&path) {
        eprintln!("the process table stays: {e}");
    }
    Ok(())
}

/// The process table of the running host, or `None` when no host runs (or its table is
/// older than a few seconds).
pub fn ps_value(data: &Path) -> anyhow::Result<Option<norsty_proto::agents::HostTable>> {
    norsty_api::agents::process_table(data)
}

/// Queues a signal for a process of the running host (applied within a second).
pub fn send_signal(data: &Path, pid: u64, signal: &str) -> anyhow::Result<()> {
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.to_path_buf();
    norsty_api::Api::new(settings).signal(pid, signal)?;
    Ok(())
}

pub fn ps_cmd(as_json: bool) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    let Some(ps) = ps_value(&data)? else {
        println!("no host running (norsty run)");
        return Ok(());
    };
    if as_json {
        println!("{}", serde_json::to_string(&ps)?);
        return Ok(());
    }
    println!(
        "{:>5} {:>6} {:<24} {:<8} {:<12} {:<16} {:>5} {:>8} {:>8}",
        "PID", "PARENT", "NAME", "GROUP", "PRIORITY", "STATE", "CALLS", "TOKENS", "USD"
    );
    for process in &ps.processes {
        println!(
            "{:>5} {:>6} {:<24} {:<8} {:<12} {:<16} {:>5} {:>8} {:>8.4}",
            process.pid,
            process.parent.map_or("-".to_owned(), |parent| parent.to_string()),
            process.name,
            process.group,
            process.priority.name(),
            process.state.label(),
            process.calls,
            process.tokens,
            process.usd,
        );
    }
    Ok(())
}

pub fn kill_cmd(args: &KillArgs) -> anyhow::Result<()> {
    let data = norsty_core::config::Settings::load().data;
    send_signal(&data, args.pid, &args.signal)?;
    println!("{} sent to {} (the host applies it within a second)", args.signal, args.pid);
    Ok(())
}
