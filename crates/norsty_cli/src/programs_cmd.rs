//! `norsty programs list|show|submit|gate|export` (plan R4) and the MCP tools a writing agent
//! works with: `validate_dsl`, `compile_dsl`, `simulate_dsl`, `get_pf_sequence`,
//! `program_list`, `program_show`, `program_submit`, `program_gate`.
//!
//! The tools for agents stop at the held-out period: `simulate_dsl` and `get_pf_sequence`
//! refuse any moment from 2024-01-01 on, and `program_show` and `program_gate` give the
//! held-out check as passed or failed only. The store is `data/programs.db`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use norsty_pnf::adjust::as_known_at;
use norsty_pnf::sequence::Sequence;
use norsty_pnf::{Method, ScaleKind};
use norsty_programs::gates::{self, AGENTS_FROM, HELD_OUT_FROM, day};
use norsty_programs::{Gate, Gates, Market, Series, Store, for_agents};
use parking_lot::Mutex;
use serde_json::{Value, json};

/// The local store as the gates' market, each symbol read once.
pub struct StoreMarket {
    root: PathBuf,
    cache: Mutex<HashMap<String, Series>>,
    universe: OnceLock<Vec<String>>,
}

impl StoreMarket {
    #[must_use]
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            cache: Mutex::new(HashMap::new()),
            universe: OnceLock::new(),
        }
    }
}

impl Market for StoreMarket {
    fn universe(&self) -> Result<Vec<String>, String> {
        if let Some(u) = self.universe.get() {
            return Ok(u.clone());
        }
        let list = norsty_ingest::meta::universe(&norsty_ingest::layout::Layout::new(&self.root))
            .map_err(|e| e.to_string())?;
        Ok(self.universe.get_or_init(|| list).clone())
    }

    fn daily(&self, symbol: &str) -> Result<Series, String> {
        if let Some(s) = self.cache.lock().get(symbol) {
            return Ok(s.clone());
        }
        let loaded =
            crate::backtest_cmd::load_from(&self.root, symbol, None).map_err(|e| e.to_string())?;
        let series = Series { bars: loaded.bars, times: loaded.times, splits: loaded.splits };
        self.cache.lock().insert(symbol.to_owned(), series.clone());
        Ok(series)
    }
}

fn data() -> PathBuf {
    norsty_core::config::Settings::load().data
}

pub fn store_path(data: &Path) -> PathBuf {
    data.join("programs.db")
}

fn now_ms() -> i64 {
    norsty_core::clock::Clock::now_ms(&norsty_core::clock::SystemClock)
}

/// `name` or `name@version`.
fn name_version(text: &str) -> anyhow::Result<(String, Option<u32>)> {
    match text.split_once('@') {
        Some((name, v)) => Ok((name.to_owned(), Some(v.parse()?))),
        None => Ok((text.to_owned(), None)),
    }
}

/// A version's gates, with the outcome of the last gate reached.
fn summary(store: &Store, stored: &norsty_programs::Stored) -> anyhow::Result<Value> {
    let rows = store.gates(&stored.name, stored.version)?;
    let at = rows.last().map(|r| json!({ "gate": r.gate, "outcome": r.outcome }));
    Ok(json!({
        "program": stored.id(), "author": stored.author, "thesis": stored.thesis,
        "parent": stored.parent, "created_ms": stored.created_ms, "at": at,
    }))
}

#[derive(Debug, clap::Args)]
pub struct Args {
    /// list | show | submit | gate | export | theses | gatekeeper
    what: String,
    /// `show|gate|export`: NAME or NAME@VERSION; `submit`: a .nrs file.
    target: Option<String>,
    #[arg(long, default_value = "user")]
    author: String,
    #[arg(long, default_value = "")]
    thesis: String,
    /// `gate`: the last gate to run (checker, scenarios, simulation, held-out, emulator,
    /// shadow, paper).
    #[arg(long, default_value = "emulator")]
    through: String,
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let data = data();
    let store = Store::open(&store_path(&data))?;
    let target =
        || args.target.clone().ok_or_else(|| anyhow::anyhow!("name a program (or a file)"));
    let out = match args.what.as_str() {
        "list" => {
            let all = store.list()?;
            json!(all.iter().map(|s| summary(&store, s)).collect::<anyhow::Result<Vec<_>>>()?)
        }
        "show" => {
            let (name, version) = name_version(&target()?)?;
            let stored =
                store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
            let rows = store.gates(&stored.name, stored.version)?;
            json!({ "program": stored, "gates": rows })
        }
        "submit" => {
            let text = std::fs::read_to_string(target()?)?;
            let stored = store.submit(&text, &args.author, &args.thesis, now_ms())?;
            json!({ "submitted": stored.id(), "parent": stored.parent })
        }
        "gate" => {
            let (name, version) = name_version(&target()?)?;
            let through = Gate::parse(&args.through)
                .ok_or_else(|| anyhow::anyhow!("no gate {}", args.through))?;
            let market = StoreMarket::new(&data);
            let gates = Gates {
                store: &store,
                market: &market,
                ledger: data.join("trials.jsonl"),
                now_ms: now_ms(),
            };
            let (stored, rows) = gates.run(&name, version, through)?;
            json!({ "program": stored.id(), "gates": rows })
        }
        "export" => {
            let (name, version) = name_version(&target()?)?;
            let stored =
                store.get(&name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
            let path = export(&store, &stored)?;
            json!({ "exported": path.display().to_string() })
        }
        "theses" => json!(store.theses()?),
        "gatekeeper" => {
            let symbol = target()?;
            let gate = norsty_programs::gatekeeper::Gatekeeper::open(&data);
            let at = now_ms() / 1000;
            let (permission, why) = gate.permission(&symbol, at);
            json!({ "symbol": symbol.to_uppercase(), "permission": permission, "why": why })
        }
        other => anyhow::bail!(
            "norsty programs list|show|submit|gate|export|theses|gatekeeper, not {other}"
        ),
    };
    println!("{out}");
    Ok(())
}

/// Writes a version that passed shadow to `strategies/<name>.nrs`, so git shows it and its
/// diffs.
pub fn export(store: &Store, stored: &norsty_programs::Stored) -> anyhow::Result<PathBuf> {
    let passed = store
        .gates(&stored.name, stored.version)?
        .iter()
        .any(|r| r.gate == Gate::Shadow && r.outcome == norsty_programs::Outcome::Passed);
    anyhow::ensure!(
        passed,
        "{} has not passed shadow: only programs through the gates leave the store",
        stored.id()
    );
    let path = norsty_core::config::repo_root()
        .join("strategies")
        .join(format!("{}.nrs", stored.name.replace('-', "_")));
    std::fs::write(&path, &stored.source)?;
    Ok(path)
}

// ── MCP ────────────────────────────────────────────────────────────────────

/// The DSL and program tools.
#[must_use]
pub fn tools() -> Vec<Value> {
    let object = |properties: Value, required: Value| json!({ "type": "object", "properties": properties, "required": required });
    let source = json!({ "type": "string", "description": "the program's text (S-expressions)" });
    vec![
        json!({ "name": "validate_dsl", "description": "Checks a strategy program in Norsty Lisp: ok, or every error with its line and column, what was expected and a hint. Read-only.", "inputSchema": object(json!({ "source": source }), json!(["source"])) }),
        json!({ "name": "compile_dsl", "description": "A program's canonical text, its checked form and the blocks a knockout may switch off; errors as validate_dsl. Read-only.", "inputSchema": object(json!({ "source": source }), json!(["source"])) }),
        json!({ "name": "simulate_dsl", "description": "Runs a program on the top 100 symbols over the agents' period (2016-2023; nothing later is reachable): trades, Sharpe, drawdown against SPY's. Read-only, no ledger trial.", "inputSchema": object(json!({ "source": source, "from": { "type": "string", "description": "YYYY-MM-DD, default 2016-01-01" }, "to": { "type": "string", "description": "YYYY-MM-DD, at most 2024-01-01 (excluded)" } }), json!(["source"])) }),
        json!({ "name": "get_pf_sequence", "description": "A symbol's daily P&F chart as of a day before 2024 as its token string (X7 O3 X5), splits as known then. Read-only.", "inputSchema": object(json!({ "symbol": { "type": "string" }, "as_of": { "type": "string", "description": "YYYY-MM-DD, before 2024-01-01" }, "box_pct": { "type": "number", "description": "default 1" }, "reversal": { "type": "integer", "description": "default 3" }, "last": { "type": "integer", "description": "only the last N columns" } }), json!(["symbol", "as_of"])) }),
        json!({ "name": "program_list", "description": "The programs in the store: each version with its author, thesis, parent and the last gate it reached. Read-only.", "inputSchema": object(json!({}), json!([])) }),
        json!({ "name": "program_show", "description": "A program version's text and its gates (the held-out check as passed or failed only). Read-only.", "inputSchema": object(json!({ "name": { "type": "string" }, "version": { "type": "integer" } }), json!(["name"])) }),
        json!({ "name": "program_submit", "description": "Keeps a new program version (its version above every earlier one of its name) with its author and thesis, then runs the checker and the scenarios gates.", "inputSchema": object(json!({ "source": source, "author": { "type": "string" }, "thesis": { "type": "string" } }), json!(["source", "author", "thesis"])) }),
        json!({ "name": "program_gate", "description": "Runs a version through the gates up to the emulator: simulation on the agents' period, the held-out check (passed or failed only, a few per family), the emulator. Shadow and paper wait on time and the user.", "inputSchema": object(json!({ "name": { "type": "string" }, "version": { "type": "integer" } }), json!(["name"])) }),
    ]
}

fn source(args: &Value) -> anyhow::Result<&str> {
    args.get("source")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("give the program's source"))
}

fn errors(text: &str, diagnostics: &[norsty_dsl::Diagnostic]) -> Value {
    json!({ "ok": false, "errors": diagnostics, "rendered": norsty_dsl::render(text, diagnostics) })
}

/// A day before the held-out period, epoch seconds.
fn agents_day(text: &str) -> anyhow::Result<i64> {
    let date: jiff::civil::Date = text.parse()?;
    let t = norsty_core::time::ny_midnight(date);
    anyhow::ensure!(
        t < day(HELD_OUT_FROM),
        "{text} is in the held-out period (from 2024-01-01): agents never see it"
    );
    Ok(t)
}

/// Answers a DSL or program tool; `None` when `name` is not one.
pub fn call(name: &str, args: &Value) -> Option<anyhow::Result<Value>> {
    let answer = match name {
        "validate_dsl" => source(args).map(|text| match norsty_dsl::parse(text) {
            Ok(_) => json!({ "ok": true }),
            Err(e) => errors(text, &e),
        }),
        "compile_dsl" => source(args).and_then(|text| {
            Ok(match norsty_dsl::parse(text) {
                Ok(program) => json!({
                    "ok": true,
                    "canonical": norsty_dsl::canonical(text).map_err(|e| anyhow::anyhow!("{e}"))?,
                    "blocks": program.blocks(),
                    "program": program,
                }),
                Err(e) => errors(text, &e),
            })
        }),
        "simulate_dsl" => simulate(args),
        "get_pf_sequence" => sequence(args),
        "program_list" => {
            Store::open(&store_path(&data())).map_err(anyhow::Error::from).and_then(|store| {
                let all = store.list()?;
                Ok(json!(
                    all.iter().map(|s| summary(&store, s)).collect::<anyhow::Result<Vec<_>>>()?
                ))
            })
        }
        "program_show" => show(args),
        "program_submit" => submit(args),
        "program_gate" => gate(args),
        _ => return None,
    };
    Some(answer)
}

fn simulate(args: &Value) -> anyhow::Result<Value> {
    let text = source(args)?;
    let program = match norsty_dsl::parse(text) {
        Ok(p) => p,
        Err(e) => return Ok(errors(text, &e)),
    };
    let from = args
        .get("from")
        .and_then(Value::as_str)
        .map(agents_day)
        .transpose()?
        .unwrap_or(day(AGENTS_FROM));
    let to = match args.get("to").and_then(Value::as_str) {
        Some(t) => {
            let date: jiff::civil::Date = t.parse()?;
            norsty_core::time::ny_midnight(date).min(day(HELD_OUT_FROM))
        }
        None => day(HELD_OUT_FROM),
    };
    anyhow::ensure!(from < to, "from must be before to");
    let market = StoreMarket::new(&data());
    let m = gates::measure(&program, &market, from, to).map_err(anyhow::Error::msg)?;
    Ok(json!({ "ok": true, "measure": m }))
}

fn sequence(args: &Value) -> anyhow::Result<Value> {
    let symbol = args
        .get("symbol")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("give a symbol"))?
        .to_uppercase();
    let as_of = agents_day(
        args.get("as_of").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("give as_of"))?,
    )?;
    let box_pct = args.get("box_pct").and_then(Value::as_f64).unwrap_or(1.0);
    let reversal = args.get("reversal").and_then(Value::as_i64).unwrap_or(3);
    let series = StoreMarket::new(&data()).daily(&symbol).map_err(anyhow::Error::msg)?;
    // Bars that closed before the day, priced with the splits known by then.
    let end = series.times.partition_point(|t| *t < as_of);
    anyhow::ensure!(end > 0, "no bars of {symbol} before then");
    let closes: Vec<f64> = series.bars[..end].iter().map(|b| b.close).collect();
    let known = as_known_at(&closes, &series.splits, end - 1);
    let chart = norsty_pnf::build(
        norsty_pnf::Series { close: &known, high: None, low: None, open: None },
        box_pct,
        reversal,
        Method::Close,
        ScaleKind::Pct,
    )?;
    let tokens = Sequence::of(&chart).tokens;
    let last = args
        .get("last")
        .and_then(Value::as_u64)
        .map_or(tokens.len(), |n| usize::try_from(n).unwrap_or(usize::MAX));
    let shown: Vec<String> =
        tokens[tokens.len().saturating_sub(last)..].iter().map(|t| t.text()).collect();
    Ok(json!({ "symbol": symbol, "columns": tokens.len(), "tokens": shown.join(" ") }))
}

fn show(args: &Value) -> anyhow::Result<Value> {
    let store = Store::open(&store_path(&data()))?;
    let name =
        args.get("name").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("give a name"))?;
    let version = args.get("version").and_then(Value::as_u64).map(u32::try_from).transpose()?;
    let stored = store.get(name, version)?.ok_or_else(|| anyhow::anyhow!("no program {name}"))?;
    let rows = store.gates(&stored.name, stored.version)?;
    Ok(json!({ "program": stored, "gates": for_agents(&rows) }))
}

fn submit(args: &Value) -> anyhow::Result<Value> {
    let text = source(args)?;
    if let Err(e) = norsty_dsl::parse(text) {
        return Ok(errors(text, &e));
    }
    let author = args.get("author").and_then(Value::as_str).unwrap_or("agent");
    let thesis = args.get("thesis").and_then(Value::as_str).unwrap_or("");
    let data = data();
    let store = Store::open(&store_path(&data))?;
    let stored = store.submit(text, author, thesis, now_ms())?;
    let market = StoreMarket::new(&data);
    let gates = Gates {
        store: &store,
        market: &market,
        ledger: data.join("trials.jsonl"),
        now_ms: now_ms(),
    };
    let (stored, rows) = gates.run(&stored.name, Some(stored.version), Gate::Scenarios)?;
    Ok(
        json!({ "ok": true, "program": stored.id(), "parent": stored.parent, "gates": for_agents(&rows) }),
    )
}

fn gate(args: &Value) -> anyhow::Result<Value> {
    let name =
        args.get("name").and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("give a name"))?;
    let version = args.get("version").and_then(Value::as_u64).map(u32::try_from).transpose()?;
    let data = data();
    let store = Store::open(&store_path(&data))?;
    let market = StoreMarket::new(&data);
    let gates = Gates {
        store: &store,
        market: &market,
        ledger: data.join("trials.jsonl"),
        now_ms: now_ms(),
    };
    let (stored, rows) = gates.run(name, version, Gate::Emulator)?;
    Ok(json!({ "program": stored.id(), "gates": for_agents(&rows) }))
}
