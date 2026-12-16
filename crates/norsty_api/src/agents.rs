//! The agents' runtime as the Agents section reads it: the roster of agent kinds, the log,
//! the evals and the memory.

use std::collections::BTreeMap;

use norsty_proto::agents::{
    Agent, EvalReport, Evals, Fact, HostTable, Log, LogRow, Memory, Process, Roster,
};
use norsty_proto::tools::Spawnable;
use serde_json::Value;

use crate::{Api, convert, now_ms, paths};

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
    spawn: Option<Spawnable>,
}

const KINDS: [Kind; 8] = [
    Kind {
        key: "researcher",
        name: "researcher",
        group: "research",
        role: "reads the P&F chart of each symbol blind and states a thesis: up or down, and why; the critic's rule drops the unsure",
        functions: &["read_chart"],
        start: "norsty run think SYMBOL...",
        spawn: None,
    },
    Kind {
        key: "auditor",
        name: "auditor",
        group: "research",
        role: "checks each thesis when it comes due against what the chart did and writes the lesson to memory",
        functions: &["write_lesson"],
        start: "norsty run think SYMBOL...",
        spawn: None,
    },
    Kind {
        key: "writer",
        name: "write ",
        group: "write",
        role: "turns a thesis into a P&F program in the DSL; the gates decide whether it may trade",
        functions: &["write_program"],
        start: "norsty run write --name N --thesis T",
        spawn: None,
    },
    Kind {
        key: "analyst",
        name: "analyse ",
        group: "research",
        role: "reads a strategy's trade cards and finds where it is weak",
        functions: &["find_weakness"],
        start: "norsty run analyse STRATEGY SYMBOL...",
        spawn: Some(Spawnable::Analyse),
    },
    Kind {
        key: "atlas",
        name: "research atlas",
        group: "research",
        role: "drafts a finding from the atlas of patterns; the critic judges it",
        functions: &["draft_finding", "critique_study"],
        start: "norsty run research",
        spawn: Some(Spawnable::Research),
    },
    Kind {
        key: "shadow",
        name: "shadow ",
        group: "watch",
        role: "runs a program on the live bars beside the market without sending anything",
        functions: &[],
        start: "norsty run shadow STRATEGY SYMBOL",
        spawn: Some(Spawnable::Shadow),
    },
    Kind {
        key: "trader",
        name: "trader",
        group: "trade",
        role: "trades the programs that passed every gate, only in the autonomous paper mode",
        functions: &["review_trade"],
        start: "norsty run trade (autonomy on)",
        spawn: None,
    },
    Kind {
        key: "watcher",
        name: "watch",
        group: "watch",
        role: "watches a symbol's chart and reads it when a column turns",
        functions: &["read_chart"],
        start: "norsty run watch SYMBOL...",
        spawn: Some(Spawnable::Watch),
    },
];

fn kind_of(name: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| {
        name == k.name
            || (k.name.ends_with(' ') && name.starts_with(k.name))
            || name.starts_with(&format!("{} ", k.name))
    })
}

impl Api {
    /// The agents' log: what they did, newest first, without the scheduler's state changes;
    /// with a symbol, only the rows about it. Each row: when, the run, the agent, the kind of
    /// event, the symbol when it can be told (a reading's thesis, a lesson's claim, a fact's
    /// subject), a title and the why.
    pub fn log(&self, symbol: Option<&str>, limit: usize) -> anyhow::Result<Log> {
        let data = self.data();
        let journal = norsty_runtime::journal::Journal::open(&paths::journal(data))?;
        let theses = norsty_programs::Store::open(&paths::programs(data))
            .and_then(|store| store.theses())
            .unwrap_or_default();
        let by_claim: BTreeMap<&str, &str> =
            theses.iter().map(|t| (t.claim.as_str(), t.symbol.as_str())).collect();
        let mut names: BTreeMap<String, BTreeMap<u64, String>> = BTreeMap::new();
        let mut rows = Vec::new();
        // Read more than asked: a symbol filter drops most rows.
        let scan = if symbol.is_some() { limit.saturating_mul(20).max(2000) } else { limit };
        for (run, event) in journal.activity(scan)? {
            if !names.contains_key(&run) {
                names.insert(run.clone(), journal.names(&run)?.into_iter().collect());
            }
            let pid = event["pid"].as_u64().or_else(|| event["from"].as_u64()).unwrap_or(0);
            let agent =
                names.get(&run).and_then(|n| n.get(&pid)).cloned().unwrap_or_else(|| {
                    if pid == 0 { "runtime".into() } else { format!("pid {pid}") }
                });
            let (row_symbol, title, text) = describe(&event, &by_claim);
            if let Some(want) = symbol
                && row_symbol.as_deref() != Some(want)
            {
                continue;
            }
            let at_ms = event["at"].as_i64().unwrap_or(0);
            let text_of = |key: &str| event[key].as_str().map(str::to_owned);
            rows.push(LogRow {
                at: at_ms / 1000,
                at_ms,
                run,
                pid,
                agent,
                kind: event["event"].as_str().unwrap_or("").to_owned(),
                symbol: row_symbol,
                title,
                text,
                function: text_of("function"),
                model: text_of("model"),
                tokens: event["tokens"].as_u64(),
                usd: event["usd"].as_f64(),
                ms: event["ms"].as_u64(),
                error: text_of("error"),
            });
            if rows.len() >= limit {
                break;
            }
        }
        Ok(Log { rows })
    }

    /// The runtime: the agent kinds with what they did, the running host's process table,
    /// the journal's last runs and the facts known now by scope.
    pub fn roster(&self) -> anyhow::Result<Roster> {
        let data = self.data();
        let host = process_table(data)?;
        let journal = norsty_runtime::journal::Journal::open(&paths::journal(data))?;
        let mut runs = journal.runs()?;
        let agents = roster(&journal, &runs, host.as_ref())?;
        runs.reverse();
        runs.truncate(30);
        // The facts known now, by scope: how much the agents remember.
        let now = now_ms();
        let mut memory: BTreeMap<String, u64> = BTreeMap::new();
        for fact in crate::memory::remembered(data)? {
            if fact.known_to.is_none() && fact.known_from <= now {
                *memory.entry(fact.scope).or_default() += 1;
            }
        }
        Ok(Roster { agents, host, runs: convert(&runs)?, memory })
    }

    /// The eval reports (`norsty eval`).
    pub fn evals(&self) -> anyhow::Result<Evals> {
        let mut evals = Vec::new();
        for entry in std::fs::read_dir(paths::lab(self.data()))?.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with("eval-") && file.ends_with(".json") {
                let report = serde_json::from_str(&std::fs::read_to_string(entry.path())?)?;
                evals.push(EvalReport { file, report });
            }
        }
        Ok(Evals { evals })
    }

    /// The agents' facts known now, every scope, the journaled runs' included; the newest
    /// 200.
    pub fn memory(&self) -> anyhow::Result<Memory> {
        let now = now_ms();
        let mut known = crate::memory::remembered(self.data())?;
        known.sort_by_key(|fact| fact.known_from);
        let facts: Vec<Fact> = known
            .into_iter()
            .filter(|fact| fact.known_to.is_none() && fact.known_from <= now)
            .rev()
            .take(200)
            .map(|fact| convert(&fact))
            .collect::<anyhow::Result<_>>()?;
        Ok(Memory { facts })
    }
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

/// The running host's process table, when a host runs (its table is fresh).
pub fn process_table(data: &std::path::Path) -> anyhow::Result<Option<HostTable>> {
    /// A table older than this belongs to a host that is gone.
    const STALE_MS: i64 = 5_000;
    let Ok(text) = std::fs::read_to_string(paths::process_table(data)) else {
        return Ok(None);
    };
    let table: HostTable = serde_json::from_str(&text)?;
    let age = now_ms() - table.at;
    Ok((age <= STALE_MS).then_some(table))
}

/// The agent kinds with what each has done: the runs it took part in, its model calls,
/// tokens and money, when it last did something, and its state when the host runs it.
fn roster(
    journal: &norsty_runtime::journal::Journal,
    runs: &[norsty_runtime::journal::Run],
    host: Option<&HostTable>,
) -> anyhow::Result<Vec<Agent>> {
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
            .filter_map(|(pid, name)| kind_of(&name).map(|kind| (pid, kind)))
            .collect();
        let mut keys: Vec<&str> = kinds.values().map(|kind| kind.key).collect();
        keys.dedup();
        for key in keys {
            let entry = seen.entry(key).or_default();
            entry.runs += 1;
            entry.last_ms = entry.last_ms.max(run.ended_ms.unwrap_or(run.started_ms));
        }
        run_of.insert(run.run.clone(), kinds);
    }
    for (run, event) in journal.activity(5000)? {
        if event["event"] != "call" {
            continue;
        }
        let pid = event["pid"].as_u64().unwrap_or(0);
        let Some(kind) = run_of.get(&run).and_then(|by_pid| by_pid.get(&pid)) else { continue };
        let entry = seen.entry(kind.key).or_default();
        entry.calls += 1;
        entry.tokens += event["tokens"].as_u64().unwrap_or(0);
        entry.usd += event["usd"].as_f64().unwrap_or(0.0);
        let at = event["at"].as_i64().unwrap_or(0);
        if entry.last.is_empty() {
            entry.last = describe(&event, &BTreeMap::new()).1;
            entry.last_ms = entry.last_ms.max(at);
        }
    }
    let processes: &[Process] = host.map_or(&[], |table| table.processes.as_slice());
    Ok(KINDS
        .iter()
        .map(|kind| {
            let live: Vec<&Process> = processes
                .iter()
                .filter(|process| kind_of(&process.name).is_some_and(|other| other.key == kind.key))
                .collect();
            let state =
                live.first().map_or_else(|| "stopped".to_owned(), |process| process.state.label());
            let done = seen.remove(kind.key).unwrap_or_default();
            Agent {
                name: kind.key.to_owned(),
                group: kind.group.to_owned(),
                description: kind.role.to_owned(),
                functions: kind.functions.iter().map(|f| (*f).to_owned()).collect(),
                start: kind.start.to_owned(),
                spawn: kind.spawn,
                state,
                running: live.len() as u64,
                runs: done.runs,
                calls: done.calls,
                tokens: done.tokens,
                usd: done.usd,
                last_ms: (done.last_ms > 0).then_some(done.last_ms),
                last: done.last,
                universe: Vec::new(),
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use norsty_runtime::clock::Pace;
    use norsty_runtime::quota::{Limits, Usage};
    use norsty_runtime::{Exit, Pid, Priority, ProcInfo, ProcState};
    use serde_json::json;

    use super::HostTable;

    /// The host writes its table from the runtime's own types; the wire type must read it.
    #[test]
    fn the_host_table_reads_as_the_runtime_writes_it() {
        let process = |pid: u64, state: ProcState| ProcInfo {
            pid: Pid(pid),
            parent: (pid > 1).then_some(Pid(1)),
            name: format!("watcher.{pid}"),
            group: "watch".to_owned(),
            priority: Priority::Trading,
            state,
            started_ms: 10,
            ended_ms: None,
            calls: 3,
            cached: 1,
            tokens: 900,
            usd: 0.01,
        };
        let usage = Usage {
            group: "watch".to_owned(),
            limits: Limits { tokens_per_minute: Some(1000), usd_per_day: None, in_flight: Some(2) },
            minute_tokens: 5,
            reserved_tokens: 0,
            day_usd: 0.5,
            reserved_usd: 0.0,
            in_flight: 1,
        };
        let written = json!({
            "host": 4242,
            "at": 99,
            "pace": Pace::Speed(10.0),
            "what": "watch",
            "until_ms": null,
            "processes": [
                process(1, ProcState::WaitingModel),
                process(2, ProcState::Exited(Exit::Crashed("boom".to_owned()))),
            ],
            "quotas": [usage],
        });
        let table: HostTable = serde_json::from_value(written).unwrap();
        assert_eq!(table.processes.len(), 2);
        assert_eq!(table.processes[0].state.label(), "waiting_model");
        assert_eq!(table.processes[1].state.label(), "exited: crashed");
        assert_eq!(table.processes[1].parent, Some(1));
        assert_eq!(table.quotas[0].limits.in_flight, Some(2));
    }
}
