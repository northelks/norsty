//! One agent or function agent in full, and what the user set for it. The settings live in
//! `state.db`: the instructions join the prompts, the limits are the host's when the command
//! names no others.

use std::collections::BTreeMap;
use std::path::Path;

use norsty_agents::functions::{self, Card};
use norsty_agents::lfn::cache::{Cache, Entry};
use norsty_agents::lfn::{InputTrust, ModelClass};
use norsty_agents::runtime::journal::Journal;
use norsty_agents::state::State;
use norsty_backtest::strategies::all;
use norsty_proto::agents::{
    AgentKind, AgentSettings, CallRow, Detail, FunctionCard, FunctionRow, Link, RunRow, SetArgs,
    Step,
};

use crate::agents::host::{EVERY, IN_FLIGHT, USD_PER_DAY};
use crate::agents::models::{FAST, SMART};
use crate::api::agents::{KINDS, Kind, kind_of};
use crate::api::{Api, paths};

const AREA: &str = "agents.settings";
/// The longest instructions kept.
const LONGEST: usize = 4_000;
/// The calls and the runs shown.
const SHOWN: usize = 40;

/// What the user set for `name`.
#[must_use]
pub fn settings(data: &Path, name: &str) -> AgentSettings {
    State::open(data)
        .ok()
        .and_then(|state| state.get(AREA, name))
        .and_then(|kept| serde_json::from_value(kept).ok())
        .unwrap_or_default()
}

/// The user's words to each function.
#[must_use]
pub fn instructions(data: &Path) -> BTreeMap<String, String> {
    functions::NAMES
        .iter()
        .map(|&name| (name.to_owned(), settings(data, name).instructions))
        .filter(|(_, words)| !words.trim().is_empty())
        .collect()
}

/// The words to the functions the agent `what` calls: those to the function, then those to
/// the agent.
#[must_use]
pub fn instructions_for(data: &Path, what: &str) -> BTreeMap<String, String> {
    let mut all = instructions(data);
    let own = settings(data, what).instructions;
    if own.trim().is_empty() {
        return all;
    }
    let called = KINDS.iter().filter(|kind| kind.name == what).flat_map(|kind| kind.steps);
    for function in called.filter_map(|(_, function)| *function) {
        let words = all.entry(function.to_owned()).or_default();
        if !words.is_empty() {
            words.push('\n');
        }
        words.push_str(own.trim());
    }
    all
}

const fn model(class: ModelClass) -> &'static str {
    match class {
        ModelClass::Fast => FAST,
        ModelClass::Smart => SMART,
    }
}

fn call_of(entry: Entry) -> CallRow {
    CallRow {
        at_ms: entry.at * 1000,
        function: entry.function,
        model: entry.model,
        usd: entry.usd,
        ms: entry.ms,
        tokens: entry.input_tokens + entry.output_tokens,
        input: entry.input,
        output: Some(entry.output),
    }
}

/// The strategies that ask the function `name`.
fn askers(name: &str) -> Vec<Link> {
    all()
        .filter(|strategy| strategy.functions.contains(&name))
        .map(|strategy| Link { name: strategy.name.to_owned(), why: strategy.what.to_owned() })
        .collect()
}

impl Api {
    /// `agents.functions`.
    pub fn functions(&self) -> anyhow::Result<Vec<FunctionRow>> {
        let cache = Cache::open(self.data())?;
        Ok(functions::NAMES
            .iter()
            .filter_map(|&name| functions::card(name))
            .map(|card| {
                let kept = cache.of(&card.manifest.id());
                FunctionRow {
                    name: card.manifest.name.to_owned(),
                    about: card.about.to_owned(),
                    input: card.types.0.to_owned(),
                    output: card.types.1.to_owned(),
                    answers: kept.len() as u64,
                    usd: kept.iter().fold(0.0, |all, entry| all + entry.usd),
                }
            })
            .collect())
    }

    /// `agents.set`.
    pub fn set_agent(&self, args: &SetArgs) -> anyhow::Result<()> {
        anyhow::ensure!(
            functions::NAMES.contains(&args.name.as_str())
                || KINDS.iter().any(|kind| kind.name == args.name),
            "no agent {}",
            args.name
        );
        let set = &args.settings;
        anyhow::ensure!(
            set.instructions.chars().count() <= LONGEST,
            "instructions of at most {LONGEST} characters"
        );
        anyhow::ensure!(
            set.usd_per_day.is_none_or(|usd| (0.0..=100.0).contains(&usd)),
            "a day's limit goes from 0 to 100 dollars"
        );
        anyhow::ensure!(
            set.in_flight.is_none_or(|calls| (1..=8).contains(&calls)),
            "1 to 8 calls at once"
        );
        anyhow::ensure!(
            set.every.is_none_or(|seconds| (10..=86_400).contains(&seconds)),
            "10 seconds to a day between looks"
        );
        State::open(self.data())
            .and_then(|state| {
                state.put(AREA, &args.name, &serde_json::to_value(set).unwrap_or_default())
            })
            .map_err(anyhow::Error::msg)
    }

    /// `agents.detail`.
    pub fn agent_detail(&self, name: &str) -> anyhow::Result<Detail> {
        if let Some(kind) = KINDS.iter().find(|kind| kind.name == name) {
            return self.agent(kind);
        }
        let card = functions::card(name).ok_or_else(|| anyhow::anyhow!("no agent {name}"))?;
        self.function(card)
    }

    fn agent(&self, kind: &Kind) -> anyhow::Result<Detail> {
        let journal = Journal::open(&paths::journal(self.data()))?;
        let mut names = BTreeMap::new();
        let mut runs = Vec::new();
        for run in journal.runs()? {
            let of = journal.names(&run.run)?;
            if of.iter().any(|(_, process)| kind_of(process).is_some_and(|k| k.name == kind.name)) {
                runs.push(RunRow {
                    run: run.run.clone(),
                    started_ms: run.started_ms,
                    ended_ms: run.ended_ms,
                    what: run.what,
                    calls: run.calls,
                });
            }
            names.insert(run.run, of);
        }
        runs.sort_by_key(|run| std::cmp::Reverse(run.started_ms));
        runs.truncate(SHOWN);
        let ours = |run: &str, pid: u64| {
            names.get(run).is_some_and(|of| {
                of.iter().any(|(p, process)| {
                    *p == pid && kind_of(process).is_some_and(|k| k.name == kind.name)
                })
            })
        };
        let mut calls: Vec<CallRow> = journal
            .activity(5000)?
            .into_iter()
            .filter(|(run, e)| e["event"] == "call" && ours(run, e["pid"].as_u64().unwrap_or(0)))
            .map(|(_, e)| CallRow {
                at_ms: e["at"].as_i64().unwrap_or(0),
                function: e["function"].as_str().unwrap_or("").to_owned(),
                model: e["model"].as_str().unwrap_or("").to_owned(),
                usd: e["usd"].as_f64().unwrap_or(0.0),
                ms: e["ms"].as_u64().unwrap_or(0),
                tokens: e["tokens"].as_u64().unwrap_or(0),
                input: e["input"].clone(),
                output: (!e["output"].is_null()).then(|| e["output"].clone()),
            })
            .collect();
        calls.sort_by_key(|call| std::cmp::Reverse(call.at_ms));
        calls.truncate(SHOWN);
        Ok(Detail {
            name: kind.name.to_owned(),
            kind: AgentKind::Agent,
            about: kind.role.to_owned(),
            steps: kind
                .steps
                .iter()
                .map(|(what, function)| Step {
                    what: (*what).to_owned(),
                    function: function.map(str::to_owned),
                })
                .collect(),
            capabilities: kind.capabilities.iter().map(|&c| c.to_owned()).collect(),
            never: kind.never.iter().map(|&n| n.to_owned()).collect(),
            limits: vec![
                ("dollars a day".to_owned(), format!("${USD_PER_DAY:.0}")),
                ("calls at once".to_owned(), IN_FLIGHT.to_string()),
                ("looks every".to_owned(), format!("{EVERY} s")),
            ],
            settings: settings(self.data(), kind.name),
            takes: kind.takes.iter().map(|&t| t.to_owned()).collect(),
            strategies: self.worked_with(kind)?,
            callers: Vec::new(),
            calls,
            runs,
            function: None,
        })
    }

    /// The strategies an agent works with, and what for.
    fn worked_with(&self, kind: &Kind) -> anyhow::Result<Vec<Link>> {
        let found = |name: &str| {
            self.results().map(|all| {
                all.results.iter().filter(|r| r.agent == "study" && r.subject == name).count()
            })
        };
        match kind.name {
            "study" => all()
                .map(|strategy| {
                    let studied = match found(strategy.name)? {
                        0 => "not studied yet".to_owned(),
                        1 => "studied once".to_owned(),
                        times => format!("studied {times} times"),
                    };
                    Ok(Link {
                        name: strategy.name.to_owned(),
                        why: format!("tests it, then judges the test · {studied}"),
                    })
                })
                .collect(),
            "trade" => {
                let paper = self.paper_status()?;
                let on = paper.plan.map(|plan| plan.strategy).or(paper.switch.map(|s| s.strategy));
                Ok(on
                    .map(|name| Link {
                        name,
                        why: "sends its orders to the paper account".to_owned(),
                    })
                    .into_iter()
                    .collect())
            }
            _ => Ok(Vec::new()),
        }
    }

    fn function(&self, card: Card) -> anyhow::Result<Detail> {
        let manifest = card.manifest;
        let mut calls: Vec<CallRow> =
            Cache::open(self.data())?.of(&manifest.id()).into_iter().map(call_of).collect();
        calls.sort_by_key(|call| std::cmp::Reverse(call.at_ms));
        calls.truncate(SHOWN);
        let callers = KINDS
            .iter()
            .flat_map(|kind| kind.steps.iter().map(move |(what, function)| (kind, what, function)))
            .filter(|(_, _, function)| **function == Some(manifest.name))
            .map(|(kind, what, _)| Link { name: kind.name.to_owned(), why: (*what).to_owned() })
            .collect();
        Ok(Detail {
            name: manifest.name.to_owned(),
            kind: AgentKind::Function,
            about: card.about.to_owned(),
            steps: Vec::new(),
            capabilities: manifest.capabilities.iter().map(|c| format!("{c:?}")).collect(),
            never: Vec::new(),
            limits: vec![
                ("answer, tokens".to_owned(), manifest.budget.output_tokens.to_string()),
                ("a call, dollars".to_owned(), format!("${:.2}", manifest.budget.usd)),
                ("a call, seconds".to_owned(), manifest.budget.wall.as_secs().to_string()),
                (
                    "after a bad answer".to_owned(),
                    format!("asked again, up to {} times", manifest.retries),
                ),
            ],
            settings: settings(self.data(), manifest.name),
            takes: Vec::new(),
            strategies: askers(manifest.name),
            callers,
            calls,
            runs: Vec::new(),
            function: Some(FunctionCard {
                input: card.types.0.to_owned(),
                output: card.types.1.to_owned(),
                input_schema: card.input,
                output_schema: card.output,
                prompt: card.prompt,
                version: manifest.version,
                model: model(manifest.class).to_owned(),
                untrusted: manifest.input == InputTrust::Untrusted,
                golden: card.golden.into_iter().map(str::to_owned).collect(),
            }),
        })
    }
}
