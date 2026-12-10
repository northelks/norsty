//! What the Terminal's Lab draws (plan L10), as `norsty data atlas | ledger | agents |
//! evals | memory`: JSON views over the files the Lab's commands write. Read-only.

use std::collections::BTreeMap;
use std::path::Path;

use norsty_backtest::ledger;
use serde_json::{Value, json};

/// The atlas report (`norsty atlas`), its rows sorted by the held-out mean.
pub fn atlas(data: &Path) -> anyhow::Result<Value> {
    let path = data.join("lab/atlas.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Ok(json!({ "missing": "run norsty atlas" }));
    };
    let mut report: Value = serde_json::from_str(&text)?;
    if let Some(rows) = report["rows"].as_array_mut() {
        rows.sort_by(|a, b| {
            let mean = |r: &Value| r["held_out"]["mean"].as_f64().unwrap_or(0.0);
            mean(b).total_cmp(&mean(a))
        });
    }
    Ok(report)
}

/// The trial ledger by family: tries, the best, and its family's spread of Sharpes.
pub fn ledger(data: &Path) -> anyhow::Result<Value> {
    let trials = ledger::load(&data.join("trials.jsonl"))?;
    let mut families: BTreeMap<String, Vec<&ledger::Trial>> = BTreeMap::new();
    for t in &trials {
        families.entry(t.family.clone()).or_default().push(t);
    }
    let rows: Vec<Value> = families
        .iter()
        .map(|(family, ts)| {
            let line = ledger::family(&trials, family);
            let best = ts.iter().max_by(|a, b| a.sharpe.total_cmp(&b.sharpe).then(a.total_return.total_cmp(&b.total_return)));
            json!({
                "family": family, "trials": ts.len(), "line_of_versions": line.len(),
                "worlds": ts.iter().map(|t| t.world.clone()).collect::<std::collections::BTreeSet<_>>(),
                "best": best.map(|b| json!({ "params": b.params, "symbol": b.symbol, "sharpe": b.sharpe, "return": b.total_return, "trades": b.trades })),
                "last_at": ts.iter().map(|t| t.at).max(),
            })
        })
        .collect();
    Ok(json!({ "trials": trials.len(), "families": rows }))
}

/// One kind of agent of `norsty run`: how its processes are named, what it does, the LLM
/// functions it calls and the command that starts it.
struct Kind {
    key: &'static str,
    /// The process name, or its first word followed by a space (`write catapult`).
    name: &'static str,
    group: &'static str,
    role: &'static str,
    functions: &'static [&'static str],
    start: &'static str,
}

const KINDS: [Kind; 8] = [
    Kind {
        key: "researcher",
        name: "researcher",
        group: "research",
        role: "reads the P&F chart of each symbol blind and states a thesis: up or down, and why; the critic's rule drops the unsure",
        functions: &["read_chart"],
        start: "norsty run think SYMBOL...",
    },
    Kind {
        key: "auditor",
        name: "auditor",
        group: "research",
        role: "checks each thesis when it comes due against what the chart did and writes the lesson to memory",
        functions: &["write_lesson"],
        start: "norsty run think SYMBOL...",
    },
    Kind {
        key: "writer",
        name: "write ",
        group: "write",
        role: "turns a thesis into a P&F program in the DSL; the gates decide whether it may trade",
        functions: &["write_program"],
        start: "norsty run write --name N --thesis T",
    },
    Kind {
        key: "analyst",
        name: "analyse ",
        group: "research",
        role: "reads a strategy's trade cards and finds where it is weak",
        functions: &["find_weakness"],
        start: "norsty run analyse STRATEGY SYMBOL...",
    },
    Kind {
        key: "atlas",
        name: "research atlas",
        group: "research",
        role: "drafts a finding from the atlas of patterns; the critic judges it",
        functions: &["draft_finding", "critique_study"],
        start: "norsty run research",
    },
    Kind {
        key: "shadow",
        name: "shadow ",
        group: "watch",
        role: "runs a program on the live bars beside the market without sending anything",
        functions: &[],
        start: "norsty run shadow STRATEGY SYMBOL",
    },
    Kind {
        key: "trader",
        name: "trader",
        group: "trade",
        role: "trades the programs that passed every gate, only in the autonomous paper mode",
        functions: &["review_trade"],
        start: "norsty run trade (autonomy on)",
    },
    Kind {
        key: "watcher",
        name: "watch",
        group: "watch",
        role: "watches a symbol's chart and reads it when a column turns",
        functions: &["read_chart"],
        start: "norsty run watch SYMBOL...",
    },
];

fn kind_of(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| {
        name == k.name
            || (k.name.ends_with(' ') && name.starts_with(k.name))
            || name.starts_with(&format!("{} ", k.name))
    })
}

/// The agents' log: what they did, newest first, without the scheduler's state changes.
/// Each row: when (seconds), the run, the agent, the kind of event, the symbol when it can
/// be told (a reading's thesis, a lesson's claim, a fact's subject), a title and the why.
pub fn log(data: &Path, symbol: Option<&str>, limit: usize) -> anyhow::Result<Value> {
    let journal = norsty_runtime::journal::Journal::open(&crate::run_cmd::journal_path(data))?;
    let theses = program_store(data).and_then(|s| Ok(s.theses()?)).unwrap_or_default();
    let by_claim: BTreeMap<&str, &str> =
        theses.iter().map(|t| (t.claim.as_str(), t.symbol.as_str())).collect();
    let mut names: BTreeMap<String, BTreeMap<u64, String>> = BTreeMap::new();
    let mut rows = Vec::new();
    // Read more than asked: a symbol filter drops most rows.
    let scan = if symbol.is_some() { limit.saturating_mul(20).max(2000) } else { limit };
    for (run, e) in journal.activity(scan)? {
        if !names.contains_key(&run) {
            names.insert(run.clone(), journal.names(&run)?.into_iter().collect());
        }
        let pid = e["pid"].as_u64().or_else(|| e["from"].as_u64()).unwrap_or(0);
        let agent = names
            .get(&run)
            .and_then(|n| n.get(&pid))
            .cloned()
            .unwrap_or_else(|| if pid == 0 { "runtime".into() } else { format!("pid {pid}") });
        let kind = e["event"].as_str().unwrap_or("").to_owned();
        let (sym, title, text) = describe(&e, &by_claim);
        if let Some(want) = symbol
            && sym.as_deref() != Some(want)
        {
            continue;
        }
        let at_ms = e["at"].as_i64().unwrap_or(0);
        rows.push(json!({
            "at": at_ms / 1000, "at_ms": at_ms, "run": run, "pid": pid, "agent": agent,
            "kind": kind, "symbol": sym, "title": title, "text": text,
            "function": e["function"], "model": e["model"], "tokens": e["tokens"],
            "usd": e["usd"], "ms": e["ms"], "error": e["error"],
        }));
        if rows.len() >= limit {
            break;
        }
    }
    Ok(json!({ "rows": rows }))
}

/// An event in words: its symbol when known, a short title and the longer why.
fn describe(e: &Value, by_claim: &BTreeMap<&str, &str>) -> (Option<String>, String, String) {
    let s = |v: &Value| v.as_str().unwrap_or("").to_owned();
    match e["event"].as_str().unwrap_or("") {
        "call" => {
            let function = s(&e["function"]);
            let base = function.split('@').next().unwrap_or("").to_owned();
            let out = &e["output"];
            if out.is_null() {
                return (None, format!("{base} failed"), s(&e["error"]));
            }
            match base.as_str() {
                "read_chart" => {
                    let reason = s(&out["reason"]);
                    let sym = by_claim.get(reason.as_str()).map(|x| (*x).to_owned());
                    let title = format!(
                        "read{}: {} · {:.0}% sure",
                        sym.as_deref().map(|x| format!(" {x}")).unwrap_or_default(),
                        s(&out["direction"]),
                        out["confidence"].as_f64().unwrap_or(0.0) * 100.0
                    );
                    (sym, title, reason)
                }
                "write_lesson" => {
                    let sym = by_claim
                        .get(e["input"]["claim"].as_str().unwrap_or(""))
                        .map(|x| (*x).to_owned());
                    (
                        sym,
                        format!(
                            "lesson: {} ({})",
                            s(&out["cause"]).replace('_', " "),
                            s(&e["input"]["verdict"])
                        ),
                        s(&out["lesson"]),
                    )
                }
                "write_program" => {
                    (None, format!("wrote {}", s(&e["input"]["name"])), s(&e["input"]["thesis"]))
                }
                _ => (None, base, out.to_string().chars().take(400).collect()),
            }
        }
        "memory" => {
            let fact = &e["change"]["fact"];
            let subject = s(&fact["subject"]);
            let sym = (!subject.is_empty()
                && subject.chars().all(|c| c.is_ascii_uppercase() || c == '.'))
            .then_some(subject);
            (sym, format!("{} {}", s(&e["change"]["change"]), s(&fact["key"])), s(&fact["text"]))
        }
        "spawned" => {
            (None, format!("started {}", s(&e["name"])), format!("group {}", s(&e["group"])))
        }
        "signalled" => (None, format!("signal {}", s(&e["signal"])), String::new()),
        "order_proposed" => (
            e["proposal"]["symbol"].as_str().map(str::to_owned),
            "proposed an order".into(),
            e["proposal"].to_string(),
        ),
        "alarm" => (None, "alarm".into(), s(&e["what"])),
        "tool" => {
            (None, format!("{} · {}", s(&e["server"]), s(&e["tool"])), e["arguments"].to_string())
        }
        other => (None, other.to_owned(), String::new()),
    }
}

/// The agent kinds with what each has done: the runs it took part in, its model calls,
/// tokens and money, when it last did something, and its state when the host runs it.
fn roster(
    journal: &norsty_runtime::journal::Journal,
    runs: &[norsty_runtime::journal::Run],
    ps: Option<&Value>,
) -> anyhow::Result<Vec<Value>> {
    #[derive(Default)]
    struct Seen {
        runs: u64,
        calls: u64,
        tokens: u64,
        usd: f64,
        last_ms: i64,
        last: String,
    }
    let mut seen: BTreeMap<&str, Seen> = BTreeMap::new();
    let mut run_of: BTreeMap<String, BTreeMap<u64, &'static Kind>> = BTreeMap::new();
    for run in runs {
        let kinds: BTreeMap<u64, &'static Kind> = journal
            .names(&run.run)?
            .into_iter()
            .filter_map(|(pid, name)| kind_of(&name).map(|k| (pid, k)))
            .collect();
        let mut keys: Vec<&str> = kinds.values().map(|k| k.key).collect();
        keys.dedup();
        for k in keys {
            let entry = seen.entry(k).or_default();
            entry.runs += 1;
            entry.last_ms = entry.last_ms.max(run.ended_ms.unwrap_or(run.started_ms));
        }
        run_of.insert(run.run.clone(), kinds);
    }
    for (run, e) in journal.activity(5000)? {
        if e["event"] != "call" {
            continue;
        }
        let pid = e["pid"].as_u64().unwrap_or(0);
        let Some(kind) = run_of.get(&run).and_then(|m| m.get(&pid)) else { continue };
        let entry = seen.entry(kind.key).or_default();
        entry.calls += 1;
        entry.tokens += e["tokens"].as_u64().unwrap_or(0);
        entry.usd += e["usd"].as_f64().unwrap_or(0.0);
        let at = e["at"].as_i64().unwrap_or(0);
        if entry.last.is_empty() {
            entry.last = describe(&e, &BTreeMap::new()).1;
            entry.last_ms = entry.last_ms.max(at);
        }
    }
    let procs: Vec<&Value> =
        ps.and_then(|p| p["processes"].as_array()).into_iter().flatten().collect();
    Ok(KINDS
        .iter()
        .map(|k| {
            let live: Vec<&&Value> = procs
                .iter()
                .filter(|p| kind_of(p["name"].as_str().unwrap_or("")).is_some_and(|x| x.key == k.key))
                .collect();
            let state = live
                .first()
                .map_or("stopped".to_owned(), |p| p["state"].as_str().map_or_else(|| p["state"].to_string(), str::to_owned));
            let s = seen.remove(k.key).unwrap_or_default();
            json!({
                "name": k.key, "type": k.group, "description": k.role, "functions": k.functions,
                "start": k.start, "state": if live.is_empty() { "stopped".to_owned() } else { state },
                "running": live.len(), "runs": s.runs, "calls": s.calls, "tokens": s.tokens,
                "usd": s.usd, "last_ms": (s.last_ms > 0).then_some(s.last_ms), "last": s.last,
                "universe": Vec::<String>::new(),
            })
        })
        .collect())
}

/// The runtime: the agent kinds with what they did, the running host's process table and
/// the journal's last runs.
pub fn agents(data: &Path) -> anyhow::Result<Value> {
    let ps = crate::run_cmd::ps_value(data)?;
    let journal = norsty_runtime::journal::Journal::open(&crate::run_cmd::journal_path(data))?;
    let mut runs = journal.runs()?;
    let roster = roster(&journal, &runs, ps.as_ref())?;
    runs.reverse();
    runs.truncate(30);
    // The facts known now, by scope: how much the agents remember.
    let now = jiff::Timestamp::now().as_millisecond();
    let mut scopes: BTreeMap<String, usize> = BTreeMap::new();
    for fact in crate::memory_cmd::open(data)?.all()? {
        if fact.known_to.is_none() && fact.known_from <= now {
            *scopes.entry(fact.scope).or_default() += 1;
        }
    }
    Ok(json!({ "agents": roster, "host": ps, "runs": runs, "memory": scopes }))
}

/// The eval reports (`norsty eval`).
pub fn evals(data: &Path) -> anyhow::Result<Value> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(data.join("lab"))?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with("eval-") && name.ends_with(".json") {
            out.push(json!({ "file": name, "report": serde_json::from_str::<Value>(&std::fs::read_to_string(entry.path())?)? }));
        }
    }
    Ok(json!({ "evals": out }))
}

/// The agents' facts known now, every scope.
pub fn memory(data: &Path) -> anyhow::Result<Value> {
    let memory = crate::memory_cmd::open(data)?;
    let now = jiff::Timestamp::now().as_millisecond();
    let known: Vec<Value> = memory
        .all()?
        .into_iter()
        .filter(|f| f.known_to.is_none() && f.known_from <= now)
        .rev()
        .take(200)
        .map(|f| json!(f))
        .collect();
    Ok(json!({ "facts": known }))
}

/// Lab's Simulation tab: one strategy's run on a symbol with everything the as-of slider
/// needs. The bars come raw with their splits, so the Terminal adjusts them only for the
/// splits known at the slider's bar; the steps of the run trace keep their bar.
pub fn sim(strategy: &str, symbol: &str, from: Option<&str>) -> anyhow::Result<Value> {
    use norsty_backtest::{Config, Input, run};
    use norsty_strategy::Trace;

    let Some(entry) = norsty_strategies::find(strategy) else {
        anyhow::bail!("no strategy {strategy}");
    };
    let (data, _) = crate::backtest_cmd::load(symbol, from)?;
    let mut config = Config::default();
    config.trace = Trace::On;
    let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    let strategy_run =
        entry.make(&norsty_strategies::Params { box_pct: None }).map_err(anyhow::Error::msg)?;
    let spec = strategy_run.chart();
    let report = run(strategy_run, input, &config)?;
    let column = |f: fn(&norsty_pnf::Bar) -> f64| data.bars.iter().map(f).collect::<Vec<f64>>();
    // Buy and hold on prices adjusted as known at each bar: a split never looks like a crash.
    let mut bench = Vec::with_capacity(data.bars.len());
    let mut factor = 1.0;
    let mut first = None;
    for (i, bar) in data.bars.iter().enumerate() {
        factor *= data.splits.iter().filter(|s| s.bar == i).map(|s| s.ratio).product::<f64>();
        let close = bar.close * factor;
        let base = *first.get_or_insert(bar.open * factor);
        bench.push(config.cash * close / base);
    }
    let mut peak = f64::MIN;
    let drawdown: Vec<f64> = report
        .equity
        .iter()
        .map(|e| {
            peak = peak.max(*e);
            if peak > 0.0 { e / peak - 1.0 } else { 0.0 }
        })
        .collect();
    let m = report.metrics;
    Ok(json!({
        "strategy": strategy,
        "symbol": symbol,
        "t": data.times,
        "o": column(|b| b.open), "h": column(|b| b.high), "l": column(|b| b.low), "c": column(|b| b.close),
        "chart": {
            "box": spec.box_size, "reversal": spec.reversal,
            "method": format!("{:?}", spec.method), "scale": format!("{:?}", spec.scale),
        },
        "splits": data.splits.iter().map(|s| json!([s.bar, s.ratio])).collect::<Vec<_>>(),
        "equity": report.equity,
        "bench": bench,
        "drawdown": drawdown,
        "fills": report.fills.iter().map(|f| json!({ "bar": f.bar, "qty": f.qty, "price": f.price, "fees": f.fees })).collect::<Vec<_>>(),
        "trades": report.trades.iter().map(|t| json!({ "entry_bar": t.entry_bar, "exit_bar": t.exit_bar, "ret": t.ret, "pl": t.pl })).collect::<Vec<_>>(),
        "steps": report.trace,
        "metrics": {
            "trades": m.trades, "total_return": m.total_return, "sharpe": m.sharpe,
            "max_drawdown": m.max_drawdown, "exposure": m.exposure, "win_rate": m.win_rate, "fees": m.fees,
        },
    }))
}

/// Lab's Scenarios tab: every synthetic case of a strategy run through its driver, each with
/// its verdict, its bars (closes on made-up days), its decisions and its trace.
pub fn scenarios(strategy: &str) -> anyhow::Result<Value> {
    use norsty_sim::scenario::{self, Arrival};

    let Some(entry) = norsty_strategies::find(strategy) else {
        anyhow::bail!("no strategy {strategy}");
    };
    let params = norsty_strategies::Params { box_pct: None };
    let cases: Vec<Value> = entry
        .scenarios
        .iter()
        .map(|case| {
            let arrival = match case.arrival {
                Arrival::Steady => "steady",
                Arrival::Gap => "gap",
            };
            let mut out = json!({ "name": case.name, "tokens": case.tokens, "arrival": arrival });
            match entry.make(&params).and_then(|s| scenario::run(s, case)) {
                Ok(ran) => {
                    let verdict = (case.expect)(&ran);
                    out["ok"] = json!(verdict.is_ok());
                    out["error"] = json!(verdict.err());
                    out["c"] = json!(ran.bars.iter().map(|b| b.close).collect::<Vec<_>>());
                    out["decisions"] = json!(
                        ran.decisions
                            .iter()
                            .map(|d| json!({ "bar": d.bar, "target": d.target }))
                            .collect::<Vec<_>>()
                    );
                    out["steps"] = json!(ran.trace);
                }
                Err(e) => {
                    out["ok"] = json!(false);
                    out["error"] = json!(format!("the case does not build: {e}"));
                }
            }
            out
        })
        .collect();
    let passed = cases.iter().filter(|c| c["ok"] == true).count();
    Ok(json!({ "strategy": strategy, "passed": passed, "cases": cases }))
}

/// Bars of the Shadow tab's window.
const SHADOW_BARS: usize = 250;
/// Days a record may lag its counterpart on the other track and still be the same decision.
const SHADOW_SLACK_DAYS: i64 = 3;

/// Lab's Shadow tab: what the strategy decided in simulation over the last bars of a symbol
/// against what was recorded live, on three tracks: the simulation, the shadow agent's
/// decisions (memory), and the filled orders of the Alpaca paper account (read only). Each
/// record says whether the other side has the same decision within a few days.
pub fn shadow(strategy: &str, symbol: &str) -> anyhow::Result<Value> {
    use norsty_backtest::{Config, Input, run};

    let Some(entry) = norsty_strategies::find(strategy) else {
        anyhow::bail!("no strategy {strategy}");
    };
    let (data, dir) = crate::backtest_cmd::load(symbol, None)?;
    let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    let report = run(
        entry.make(&norsty_strategies::Params { box_pct: None }).map_err(anyhow::Error::msg)?,
        input,
        &Config::default(),
    )?;
    let from = data.times.len().saturating_sub(SHADOW_BARS);
    let start = data.times.get(from).copied().unwrap_or(0);
    let end = data.times.last().copied().unwrap_or(0);
    // (time, target) of each track.
    let sim: Vec<(i64, f64)> = report
        .decisions
        .iter()
        .filter(|d| d.bar >= from)
        .filter_map(|d| Some((*data.times.get(d.bar)?, d.target)))
        .collect();
    let memory = crate::memory_cmd::open(&dir)?;
    let mut live: Vec<(i64, f64)> = memory
        .all()?
        .into_iter()
        .filter(|f| {
            f.subject == symbol && f.key == format!("shadow:{strategy}") && f.known_to.is_none()
        })
        .filter_map(|f| Some((f.value["t"].as_i64()?, f.value["target"].as_f64()?)))
        .filter(|(t, _)| *t >= start)
        .collect();
    live.sort_by_key(|(t, _)| *t);
    live.dedup();
    let settings = norsty_core::config::Settings::load();
    let after = jiff::Timestamp::from_second(start)?.to_string();
    let (paper, paper_note): (Vec<(i64, f64, f64)>, Option<String>) =
        match crate::store_cmd::paper_get(
            &settings,
            &format!(
                "/v2/orders?status=closed&symbols={symbol}&after={after}&limit=500&direction=asc"
            ),
        ) {
            Ok(orders) => (
                orders
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|o| o["status"] == "filled")
                    .filter_map(|o| {
                        let at: jiff::Timestamp = o["filled_at"].as_str()?.parse().ok()?;
                        let price: f64 = o["filled_avg_price"].as_str()?.parse().ok()?;
                        let target = if o["side"] == "buy" { 1.0 } else { 0.0 };
                        Some((at.as_second(), target, price))
                    })
                    .collect(),
                None,
            ),
            Err(e) => (Vec::new(), Some(format!("paper orders not read: {e}"))),
        };
    let near = |track: &[(i64, f64)], t: i64, target: f64| {
        track
            .iter()
            .any(|(u, g)| (u - t).abs() <= SHADOW_SLACK_DAYS * 86_400 && (g - target).abs() < 1e-9)
    };
    let paper_pairs: Vec<(i64, f64)> = paper.iter().map(|(t, g, _)| (*t, *g)).collect();
    let mut live_all = live.clone();
    live_all.extend(paper_pairs.iter().copied());
    let row = |t: i64, target: f64, matched: bool| json!({ "t": t, "target": target, "matched": matched });
    Ok(json!({
        "strategy": strategy,
        "symbol": symbol,
        "from": start,
        "to": end,
        "slack_days": SHADOW_SLACK_DAYS,
        "sim": sim.iter().map(|(t, g)| row(*t, *g, near(&live_all, *t, *g))).collect::<Vec<_>>(),
        "shadow": live.iter().map(|(t, g)| row(*t, *g, near(&sim, *t, *g))).collect::<Vec<_>>(),
        "paper": paper.iter().map(|(t, g, p)| {
            let mut r = row(*t, *g, near(&sim, *t, *g));
            r["price"] = json!(p);
            r
        }).collect::<Vec<_>>(),
        "paper_note": paper_note,
        "live_started": live.first().map(|(t, _)| *t).or_else(|| paper.first().map(|(t, _, _)| *t)),
    }))
}

// ── the programs, the theses and the autonomous mode (plan R8) ──────────────────────────

fn program_store(data: &Path) -> anyhow::Result<norsty_programs::Store> {
    Ok(norsty_programs::Store::open(&crate::programs_cmd::store_path(data))?)
}

/// Every program's latest version with the last gate it reached (`norsty data programs`).
pub fn programs(data: &Path) -> anyhow::Result<Value> {
    let store = program_store(data)?;
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = Vec::new();
    for p in store.list()? {
        if !seen.insert(p.name.clone()) {
            continue;
        }
        let gates = store.gates(&p.name, p.version)?;
        let last = gates.last().map(|g| json!({ "gate": g.gate, "outcome": g.outcome }));
        let passed: Vec<_> = gates
            .iter()
            .filter(|g| g.outcome == norsty_programs::Outcome::Passed)
            .map(|g| g.gate)
            .collect();
        rows.push(json!({ "name": p.name, "version": p.version, "author": p.author, "thesis": p.thesis, "created_ms": p.created_ms, "last": last, "passed": passed }));
    }
    Ok(json!({ "programs": rows }))
}

/// A line diff (longest common subsequence): `["=", line]`, `["-", line]`, `["+", line]`.
fn line_diff(old: &str, new: &str) -> Vec<Value> {
    let (a, b): (Vec<&str>, Vec<&str>) = (old.lines().collect(), new.lines().collect());
    let mut lcs = vec![vec![0usize; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            lcs[i][j] =
                if a[i] == b[j] { lcs[i + 1][j + 1] + 1 } else { lcs[i + 1][j].max(lcs[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            out.push(json!(["=", a[i]]));
            (i, j) = (i + 1, j + 1);
        } else if j < b.len() && (i == a.len() || lcs[i][j + 1] >= lcs[i + 1][j]) {
            out.push(json!(["+", b[j]]));
            j += 1;
        } else {
            out.push(json!(["-", a[i]]));
            i += 1;
        }
    }
    out
}

/// One program for the reader window (`norsty data program NAME[@V] [SYMBOL]`): its text in
/// classed pieces, the checker's state, its gates, its versions, the diff from its parent,
/// and on a symbol where its rules fired (the decision journal).
pub fn program(data: &Path, target: &str, symbol: Option<&str>) -> anyhow::Result<Value> {
    let store = program_store(data)?;
    let (name, version) = match target.split_once('@') {
        Some((n, v)) => (n.to_owned(), Some(v.parse::<u32>()?)),
        None => (target.to_owned(), None),
    };
    let p = store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
    let pieces: Vec<Value> = norsty_dsl::highlight::pieces(&p.source)
        .into_iter()
        .map(|(c, s)| json!([c.name(), s]))
        .collect();
    let check = match norsty_dsl::parse(&p.source) {
        Ok(program) => json!({ "ok": true, "blocks": program.blocks() }),
        Err(e) => {
            json!({ "ok": false, "errors": e, "rendered": norsty_dsl::render(&p.source, &e) })
        }
    };
    let versions: Vec<Value> = store
        .list()?
        .into_iter()
        .filter(|v| v.name == name)
        .map(|v| json!({ "version": v.version, "author": v.author, "created_ms": v.created_ms }))
        .collect();
    let diff = match p.parent.as_deref().and_then(|id| id.split_once('@')) {
        Some((n, v)) => {
            store.get(n, v.parse().ok())?.map(|parent| line_diff(&parent.source, &p.source))
        }
        None => None,
    };
    let fired = match symbol {
        Some(sym) => {
            let (series, _) = crate::backtest_cmd::load(&sym.to_uppercase(), None)?;
            let mut config = norsty_backtest::Config::default();
            config.trace = norsty_strategy::Trace::On;
            let input = norsty_backtest::Input {
                bars: &series.bars,
                times: &series.times,
                splits: &series.splits,
            };
            let report = norsty_backtest::run(
                norsty_dsl::Running::new(
                    norsty_dsl::parse(&p.source).map_err(|e| anyhow::anyhow!("{e:?}"))?,
                ),
                input,
                &config,
            )?;
            let date = |bar: usize| {
                series
                    .times
                    .get(bar)
                    .and_then(|t| jiff::Timestamp::from_second(*t).ok())
                    .map(|t| t.strftime("%Y-%m-%d").to_string())
            };
            json!(
                report
                    .trace
                    .iter()
                    .filter(|s| !s.notes.is_empty())
                    .rev()
                    .take(40)
                    .map(|s| json!({ "date": date(s.bar), "notes": s.notes, "target": s.target }))
                    .collect::<Vec<_>>()
            )
        }
        None => Value::Null,
    };
    Ok(json!({
        "program": p, "pieces": pieces, "check": check, "gates": store.gates(&p.name, p.version)?,
        "versions": versions, "diff": diff, "fired": fired,
    }))
}

/// The theses and their audits (`norsty data theses`).
pub fn theses(data: &Path) -> anyhow::Result<Value> {
    Ok(json!({ "theses": program_store(data)?.theses()? }))
}

/// The autonomous mode: the switch, the programs in it (`norsty data autonomy`).
pub fn autonomy(data: &Path) -> anyhow::Result<Value> {
    let store = program_store(data)?;
    let active: Vec<String> = norsty_programs::autonomy::active(&store)
        .map_err(anyhow::Error::msg)?
        .iter()
        .map(|a| a.stored.id())
        .collect();
    let owners: Value = std::fs::read(data.join("autonomy-owners.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or(Value::Null);
    Ok(
        json!({ "switch": norsty_programs::autonomy::load_switch(data), "programs": active, "owners": owners }),
    )
}
