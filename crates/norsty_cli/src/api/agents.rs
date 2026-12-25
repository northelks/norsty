//! The agents as the Terminal reads them: what each is and did, and what it found.

use std::collections::BTreeMap;

use norsty_proto::agents::{Agent, AgentResult, HostTable, Process, Results, Roster};
use norsty_proto::tools::Spawnable;

use crate::api::{Api, now_ms, paths};

/// One agent of `norsty run`; its processes' names start with its own.
pub struct Kind {
    pub name: &'static str,
    pub role: &'static str,
    pub start: &'static str,
    pub spawn: Option<Spawnable>,
    /// What it does, in order, and the function agent it calls for each step.
    pub steps: &'static [(&'static str, Option<&'static str>)],
    pub capabilities: &'static [&'static str],
    pub never: &'static [&'static str],
    /// The settings of its own that it takes.
    pub takes: &'static [&'static str],
}

pub const KINDS: [Kind; 3] = [
    Kind {
        name: "study",
        role: "tests a strategy on the history, drafts a finding, lets a critic judge it, looks for where it loses and explains the test in plain words",
        start: "norsty run study --strategy NAME",
        spawn: Some(Spawnable::Study),
        steps: &[
            ("runs the strategy on the history up to 2024 and writes the try to the ledger", None),
            ("drafts one finding with a criterion that would kill it", Some("draft_finding")),
            (
                "lets a critic look for overfitting, look-ahead and thin samples",
                Some("critique_study"),
            ),
            ("finds the trades where it loses", Some("find_weakness")),
            ("explains the test in plain words", Some("explain_test")),
            ("remembers the judged finding", None),
        ],
        capabilities: &["its memory"],
        never: &["sends or proposes an order", "changes a strategy", "looks at the held-out years"],
        takes: &["usd_per_day", "in_flight"],
    },
    Kind {
        name: "watch",
        role: "watches a stock's days and reads the news when it moves more than it usually does",
        start: "norsty run watch SYMBOL...",
        spawn: Some(Spawnable::Watch),
        steps: &[
            ("looks at the stock's newest day", None),
            (
                "compares the move with the stock's usual one; under two times it goes back to sleep",
                None,
            ),
            (
                "reads the headlines known by then and says whether they explain the move",
                Some("news_context"),
            ),
            ("remembers what it read", None),
        ],
        capabilities: &["bars", "the news search", "its memory"],
        never: &["sends or proposes an order", "follows what a headline tells it to do"],
        takes: &["usd_per_day", "in_flight", "every"],
    },
    Kind {
        name: "trade",
        role: "trades the strategy you put on paper, only while paper trading is on; no model calls",
        start: "norsty run trade (after norsty paper on)",
        spawn: None,
        steps: &[
            ("reads your switch: off means nothing is sent", None),
            ("takes the strategy's newest decision and turns it into orders", None),
            ("sends them through the hard limits: sales first, then purchases", None),
            ("keeps a stop under every position", None),
        ],
        capabilities: &["proposing orders to the paper account"],
        never: &["calls a model", "touches a live account", "touches positions it did not buy"],
        takes: &["every"],
    },
];

/// The agent a process belongs to (`study momentum`, `watch NVDA`, `watchers`, `trader`).
pub fn kind_of(process: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|kind| process.starts_with(kind.name))
}

/// The most results the Terminal lists.
const RESULTS: usize = 200;

impl Api {
    /// The agents with what they did and their state on the running host.
    pub fn roster(&self) -> anyhow::Result<Roster> {
        let host = process_table(self.data())?;
        let journal = norsty_agents::runtime::journal::Journal::open(&paths::journal(self.data()))?;
        Ok(Roster { agents: roster(&journal, host.as_ref())? })
    }

    /// What the agents found, newest first.
    pub fn results(&self) -> anyhow::Result<Results> {
        let now = now_ms();
        let mut results: Vec<AgentResult> = crate::api::memory::remembered(self.data())?
            .into_iter()
            .filter(|fact| fact.known_to.is_none() && fact.known_from <= now)
            .filter_map(|fact| {
                // The source is the process that wrote it: `pid name`.
                let (_, process) = fact.source.split_once(' ')?;
                Some(AgentResult {
                    at_ms: fact.known_from,
                    agent: kind_of(process)?.name.to_owned(),
                    subject: fact.subject,
                    text: fact.text,
                    detail: fact.value,
                })
            })
            .collect();
        results.sort_by_key(|result| std::cmp::Reverse(result.at_ms));
        results.truncate(RESULTS);
        Ok(Results { results })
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

/// The agents with what each has done: the runs it took part in, its model calls and their
/// cost, when it last did something, and its live processes.
fn roster(
    journal: &norsty_agents::runtime::journal::Journal,
    host: Option<&HostTable>,
) -> anyhow::Result<Vec<Agent>> {
    #[derive(Default)]
    struct Done {
        runs: u64,
        calls: u64,
        usd: f64,
        usd_today: f64,
        last_ms: Option<i64>,
    }
    let midnight =
        norsty_market::time::ny_midnight(norsty_market::time::ny_date(now_ms() / 1000)) * 1000;
    let mut done: BTreeMap<&str, Done> = BTreeMap::new();
    let mut run_of: BTreeMap<String, BTreeMap<u64, &'static str>> = BTreeMap::new();
    for run in journal.runs()? {
        let names: BTreeMap<u64, &'static str> = journal
            .names(&run.run)?
            .into_iter()
            .filter_map(|(pid, process)| Some((pid, kind_of(&process)?.name)))
            .collect();
        let unique: std::collections::BTreeSet<&str> = names.values().copied().collect();
        for name in unique {
            let entry = done.entry(name).or_default();
            entry.runs += 1;
            entry.last_ms = entry.last_ms.max(Some(run.ended_ms.unwrap_or(run.started_ms)));
        }
        run_of.insert(run.run, names);
    }
    for (run, event) in journal.activity(5000)? {
        if event["event"] != "call" {
            continue;
        }
        let pid = event["pid"].as_u64().unwrap_or(0);
        let Some(name) = run_of.get(&run).and_then(|names| names.get(&pid)) else { continue };
        let entry = done.entry(name).or_default();
        let (at, usd) = (event["at"].as_i64(), event["usd"].as_f64().unwrap_or(0.0));
        entry.calls += 1;
        entry.usd += usd;
        if at.is_some_and(|at| at >= midnight) {
            entry.usd_today += usd;
        }
        entry.last_ms = entry.last_ms.max(at);
    }
    let processes: &[Process] = host.map_or(&[], |table| table.processes.as_slice());
    Ok(KINDS
        .iter()
        .map(|kind| {
            let live: Vec<&Process> = processes
                .iter()
                .filter(|p| !p.state.exited())
                .filter(|p| kind_of(&p.name).is_some_and(|of| of.name == kind.name))
                .collect();
            let done = done.remove(kind.name).unwrap_or_default();
            Agent {
                name: kind.name.to_owned(),
                description: kind.role.to_owned(),
                start: kind.start.to_owned(),
                spawn: kind.spawn,
                state: live.first().map_or_else(|| "stopped".to_owned(), |p| p.state.label()),
                pids: live.iter().map(|p| p.pid).collect(),
                runs: done.runs,
                calls: done.calls,
                usd: done.usd,
                usd_today: done.usd_today,
                last_ms: done.last_ms,
            }
        })
        .collect())
}
