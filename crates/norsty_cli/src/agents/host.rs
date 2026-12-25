//! `norsty run`, `norsty ps`, `norsty kill`: the runtime's foreground host. No daemon: the
//! host runs its agents while it is open and stops them when it closes (Ctrl-C). It writes
//! the process table to `data/runtime/ps.json` every second, which `norsty ps` reads, and
//! takes signals that `norsty kill` leaves in `data/state.db` (area `runtime.signals`).
//!
//! - `norsty run watch SYMBOL... [--every SECONDS]`: a long process a stock under one
//!   supervisor; on a day that moved more than usual it reads the news known by then.
//! - `norsty run replay RUN`: a `watch` run again from its journal: the world's
//!   clock at the run's start, every answer from the journal, no model call; it says whether
//!   every call met the same input and got the same answer.
//! - `study`: [`super::study`]. `trade`: [`super::trade`].
//!
//! Every run is journaled in `data/runtime/journal.db` (`norsty journal list|show RUN`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use norsty_agents::facts::Facts;
use norsty_agents::functions::news_context::{Moved, NewsContextFn};
use norsty_agents::lfn::Capability;
use norsty_agents::lfn::cache::Mode;
use norsty_agents::runtime::clock::{Pace, RunClock};
use norsty_agents::runtime::journal::Journal;
use norsty_agents::runtime::memory::{NewFact, Scope};
use norsty_agents::runtime::quota::{Limits, Quotas};
use norsty_agents::runtime::supervisor::{Child, Restart, Supervisor, supervise};
use norsty_agents::runtime::world::World;
use norsty_agents::runtime::{Pid, Priority, Runtime, Signal, Spawn};
use norsty_market::bars::Bars;
use parking_lot::Mutex;
use serde_json::json;

use crate::api::control::SIGNALS;
use crate::paint::{accent, quiet, strong, title};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// watch | study | trade (or replay RUN)
    what: String,
    symbols: Vec<String>,
    /// The strategy of `study`.
    #[arg(long, default_value = "momentum")]
    strategy: String,
    /// `study`: the group, this many stocks by dollar volume.
    #[arg(long, default_value_t = 100)]
    group: usize,
    /// Seconds between a watcher's looks at its bars.
    #[arg(long)]
    every: Option<u64>,
    /// The group's dollars a day (what the subscription's calls would cost); default the
    /// agent's setting, else 5.
    #[arg(long)]
    usd_per_day: Option<f64>,
    /// Model calls in flight a group; default the agent's setting, else 2.
    #[arg(long)]
    in_flight: Option<u32>,
    /// Runs on history from this day (YYYY-MM-DD, the New York midnight).
    #[arg(long)]
    from: Option<String>,
    /// Ends the run at this day's New York midnight (default: the real now).
    #[arg(long)]
    until: Option<String>,
    /// The clock's pace with `--from`: `1x`, `10x`, `100x` or `fast` (default 1x).
    #[arg(long)]
    pace: Option<String>,
}

#[derive(Debug, clap::Args)]
pub struct KillArgs {
    pid: u64,
    /// kill | term | stop | cont
    #[arg(long, default_value = "kill")]
    signal: String,
}

/// The local store as the runtime's world: bars closed by the runtime's now, and the
/// headlines of the downloaded news available by then.
#[derive(Debug)]
struct StoreWorld {
    store: Mutex<norsty_data::Store>,
    data: PathBuf,
    /// Opened at the first headline asked for: most runs read none.
    news: std::sync::OnceLock<Result<norsty_data::news::News, String>>,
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
                norsty_data::news::News::open_stored(&self.data).map_err(|e| e.to_string())
            })
            .as_ref()
            .map_err(|e| format!("no news downloaded: {e}"))?;
        news.headlines(&symbol.to_uppercase(), since_ms / 1000, as_of_ms / 1000, HEADLINES)
            .map_err(|e| e.to_string())
    }
}

fn table(data: &Path) -> PathBuf {
    crate::api::paths::process_table(data)
}

/// What an agent runs with when neither the command nor its settings say otherwise.
pub const EVERY: u64 = 60;
pub const USD_PER_DAY: f64 = 5.0;
pub const IN_FLIGHT: u32 = 2;

/// A day's move this many times the usual one is worth reading the news about.
const BIG_DAY: f64 = 2.0;

pub fn journal_path(data: &Path) -> PathBuf {
    crate::api::paths::journal(data)
}

/// A day's New York midnight, epoch ms.
fn day_ms(day: &str) -> anyhow::Result<i64> {
    let date: jiff::civil::Date = day.parse()?;
    Ok(norsty_market::time::ny_midnight(date) * 1000)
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
    /// The user's words to each function, kept with the run so a replay asks the same.
    instructions: BTreeMap<String, String>,
}

/// The run's plan and the `lfn` runner it calls through.
fn plan(args: &Args, journal: &Journal) -> anyhow::Result<(Plan, norsty_agents::lfn::Runner)> {
    if args.what == "replay" {
        let run = args.symbols.first().ok_or_else(|| anyhow::anyhow!("replay RUN: which run"))?;
        let original = journal.run(run)?;
        let what = original.what["what"].as_str().unwrap_or("").to_owned();
        anyhow::ensure!(what == "watch", "a {what} run does not replay: only watch runs do");
        let symbols: Vec<String> = original.what["symbols"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|s| s.as_str().map(str::to_owned))
            .collect();
        let runner =
            crate::agents::models::runner_with(journal.cache_of(&original.run)?, Mode::Replay)?
                // The words the run was asked with, not today's.
                .with_instructions(
                    serde_json::from_value(original.what["instructions"].clone())
                        .unwrap_or_default(),
                );
        let plan = Plan {
            what,
            symbols,
            every: original.what["every"].as_u64().unwrap_or(EVERY),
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
            instructions: BTreeMap::new(),
        };
        return Ok((plan, runner));
    }
    let data = crate::api::config::Settings::load().data;
    let instructions = crate::api::detail::instructions_for(&data, &args.what);
    let runner = crate::agents::models::runner(Mode::Auto)?.with_instructions(instructions.clone());
    let kept = crate::api::detail::settings(&data, &args.what);
    let wall = norsty_market::clock::wall_ms();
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
        every: args.every.or(kept.every).unwrap_or(EVERY),
        pace,
        start_ms,
        until_ms,
        replaying: None,
        instructions,
    };
    Ok((plan, runner))
}

pub fn run(args: &Args) -> anyhow::Result<()> {
    anyhow::ensure!(
        !args.symbols.is_empty() || matches!(args.what.as_str(), "study" | "trade"),
        "name at least one symbol (or the run to replay)"
    );
    let data = crate::api::config::Settings::load().data;
    let journal = Arc::new(Journal::open(&journal_path(&data))?);
    let (plan, runner) = plan(args, &journal)?;
    let world = StoreWorld {
        store: Mutex::new(norsty_data::Store::open(&data)),
        data: data.clone(),
        news: std::sync::OnceLock::new(),
    };
    let quotas = Quotas::default();
    let kept = crate::api::detail::settings(&data, &args.what);
    let limits = Limits {
        tokens_per_minute: None,
        usd_per_day: Some(args.usd_per_day.or(kept.usd_per_day).unwrap_or(USD_PER_DAY)),
        in_flight: Some(args.in_flight.or(kept.in_flight).unwrap_or(IN_FLIGHT)),
    };
    quotas.set("watch", limits);
    quotas.set("research", limits);
    // A replay or a run on history gets a fresh memory: the live memory knows later facts,
    // and what a replayed run remembered is in its journal.
    let memory = if plan.pace == Pace::Live {
        crate::api::memory::open(&data)?
    } else {
        norsty_agents::runtime::memory::Memory::in_memory(
            norsty_agents::runtime::memory::Rules::default(),
        )?
    };
    // Virtual time needs tokio's paused clock, which only a single-threaded runtime has.
    let runtime = if plan.pace == Pace::Fast {
        tokio::runtime::Builder::new_current_thread().enable_all().start_paused(true).build()?
    } else {
        tokio::runtime::Runtime::new()?
    };
    runtime.block_on(async {
        let rt = Runtime::new(Arc::new(runner), Arc::new(world), quotas)
            .with_clock(Arc::new(RunClock::of(plan.pace, plan.start_ms)))
            .with_memory(Arc::new(memory));
        let mut asked = json!({ "what": plan.what, "symbols": plan.symbols, "every": plan.every });
        if !plan.instructions.is_empty() {
            asked["instructions"] = json!(plan.instructions);
        }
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

pub fn journal(what: &str, run: Option<&str>) -> anyhow::Result<()> {
    let data = crate::api::config::Settings::load().data;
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
        "watch" => {
            let every = Duration::from_secs(every.max(1));
            let children = symbols
                .iter()
                .map(|symbol| {
                    let symbol = symbol.to_uppercase();
                    Child {
                        spawn: Spawn::new(&format!("watch {symbol}"), "watch", Priority::Trading)
                            .with(Capability::Bars)
                            .with(Capability::Memory)
                            .with(Capability::Search),
                        restart: Restart::Permanent,
                        body: Arc::new(move |ctx| {
                            let symbol = symbol.clone();
                            Box::pin(async move {
                                let mut seen = None;
                                while !ctx.terminating() {
                                    let bars =
                                        ctx.bars(&symbol, "1d").await.map_err(|e| e.to_string())?;
                                    let newest = bars.t.last().copied();
                                    if newest != seen
                                        && let Some(facts) = Facts::of(&bars)
                                        && facts.day_in_usual_moves >= BIG_DAY
                                    {
                                        let moved = format!(
                                            "{} {:.1}% on {:.1} times the usual volume",
                                            if facts.day_pct < 0.0 { "down" } else { "up" },
                                            facts.day_pct.abs(),
                                            facts.volume_over_usual
                                        );
                                        println!("{}", json!({ "symbol": symbol, "moved": moved }));
                                        // A world without news skips it.
                                        if let Ok(headlines) = ctx.headlines(&symbol, 14).await
                                            && !headlines.is_empty()
                                        {
                                            let input = Moved { moved: moved.clone(), headlines };
                                            let news = ctx
                                                .llm(&NewsContextFn, &input)
                                                .await
                                                .map_err(|e| e.to_string())?;
                                            println!(
                                                "{}",
                                                json!({ "symbol": symbol, "news": news.output })
                                            );
                                            let value = serde_json::to_value(&news.output)
                                                .unwrap_or_default();
                                            let text = format!(
                                                "{symbol} {moved}: {}",
                                                news.output.summary
                                            );
                                            let fact =
                                                NewFact::new(&symbol, "news_context", value, &text);
                                            ctx.remember(&Scope::Own, &fact)
                                                .await
                                                .map_err(|e| e.to_string())?;
                                        }
                                    }
                                    seen = newest;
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
        "study" => crate::agents::study::study(rt, &args.strategy, args.group, data)?,
        "trade" => crate::agents::trade::trade(rt, Duration::from_secs(every.max(1)), data)?,
        other => anyhow::bail!("norsty run watch|study|trade, not {other}"),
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

    let state = norsty_agents::state::State::open(data).map_err(anyhow::Error::msg)?;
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
    crate::api::agents::process_table(data)
}

/// Queues a signal for a process of the running host (applied within a second).
pub fn send_signal(data: &Path, pid: u64, signal: &str) -> anyhow::Result<()> {
    let mut settings = crate::api::config::Settings::load();
    settings.data = data.to_path_buf();
    crate::api::Api::new(settings).signal(pid, signal)?;
    Ok(())
}

pub fn ps(as_json: bool) -> anyhow::Result<()> {
    let data = crate::api::config::Settings::load().data;
    let Some(ps) = ps_value(&data)? else {
        println!("no host running (norsty run)");
        return Ok(());
    };
    if as_json {
        println!("{}", serde_json::to_string(&ps)?);
        return Ok(());
    }
    let head = format!(
        "{:>5} {:>6} {:<24} {:<8} {:<12} {:<16} {:>5} {:>8} {:>8}",
        "PID", "PARENT", "NAME", "GROUP", "PRIORITY", "STATE", "CALLS", "TOKENS", "USD"
    );
    println!("{}", quiet(&head));
    for process in &ps.processes {
        println!(
            "{:>5} {:>6} {} {:<8} {:<12} {} {:>5} {:>8} {}",
            process.pid,
            process.parent.map_or("-".to_owned(), |parent| parent.to_string()),
            title(&format!("{:<24}", process.name)),
            process.group,
            process.priority.name(),
            accent(&format!("{:<16}", process.state.label())),
            process.calls,
            process.tokens,
            strong(&format!("{:>8.4}", process.usd)),
        );
    }
    Ok(())
}

pub fn kill(args: &KillArgs) -> anyhow::Result<()> {
    let data = crate::api::config::Settings::load().data;
    send_signal(&data, args.pid, &args.signal)?;
    println!("{} sent to {} (the host applies it within a second)", args.signal, args.pid);
    Ok(())
}
