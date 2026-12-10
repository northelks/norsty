//! `norsty mcp`: the MCP server over stdio for Claude (plans P3 and L8).
//!
//! - P&F: readings (chapter 11), the scan (chapter 12), strategy traces.
//! - LLM functions: every `lfn` as a tool `lfn_<name>` with its input's schema, answered
//!   through the cache (a repeat costs nothing).
//! - The runtime: `runtime_ps`, `runtime_spawn` (a host of read, watch, research, analyse
//!   or shadow agents, started in the background), `runtime_kill` (a signal), the journal
//!   (`journal_list`, `journal_show`) and memory (`memory_facts`, `memory_recall`).
//!
//! No tool trades or proposes an order: agents a tool spawns hold no order capability, and
//! orders come only from strategies the user starts.

use std::io::{BufRead, Write};

use norsty_pnf::patterns::Rules;
use norsty_pnf::reading::{Reading, read};
use norsty_pnf::scan::{ScanRules, classify};
use norsty_pnf::{Method, ScaleKind};
use serde_json::{Value, json};

/// Serves JSON-RPC requests, one per line, until stdin closes.
pub fn run() -> anyhow::Result<()> {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let reply = match serde_json::from_str::<Value>(&line) {
            Ok(message) => answer(&message),
            Err(error) => Some(json!({
                "jsonrpc": "2.0", "id": null,
                "error": { "code": -32700, "message": format!("parse error: {error}") },
            })),
        };
        if let Some(reply) = reply {
            writeln!(out, "{reply}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// The reply to one message; notifications get none.
fn answer(message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message.get("method").and_then(Value::as_str).unwrap_or_default();
    let params = message.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-06-18"),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "norsty", "version": env!("CARGO_PKG_VERSION") },
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => Ok(call(&params)),
        other => Err(json!({ "code": -32601, "message": format!("no method {other}") })),
    };
    Some(match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err(error) => json!({ "jsonrpc": "2.0", "id": id, "error": error }),
    })
}

fn tools() -> Value {
    let mut all = p_and_f_tools();
    if let Some(list) = all.as_array_mut() {
        list.extend(runtime_tools());
        list.extend(crate::programs_cmd::tools());
        list.extend(norsty_agents::functions::tools());
    }
    all
}

fn runtime_tools() -> Vec<Value> {
    let object = |properties: Value, required: Value| json!({ "type": "object", "properties": properties, "required": required });
    vec![
        json!({
            "name": "runtime_ps",
            "description": "The agent runtime's process table: each process with its pid, parent, name, quota group, priority, state, model calls, tokens and dollars, and the quota usage. Empty when no host runs.",
            "inputSchema": object(json!({}), json!([])),
        }),
        json!({
            "name": "runtime_spawn",
            "description": "Start a host of agents in the background (one host at a time): read or watch SYMBOLS with LLM functions, research (researcher and critic over the atlas), analyse SYMBOLS (a pinned strategy's trade cards, then the analyst), shadow SYMBOLS (a pinned strategy's decisions recorded, no orders). Model calls spend the subscription within the group's daily dollars.",
            "inputSchema": object(json!({
                "what": { "type": "string", "enum": ["read", "watch", "research", "analyse", "shadow"] },
                "symbols": { "type": "array", "items": { "type": "string" } },
                "strategy": { "type": "string", "description": "for analyse and shadow, default pnf_trend" },
                "local": { "type": "string", "description": "run on a local model: 4b, 1.7b or 8b" },
                "every": { "type": "integer", "description": "seconds between a watcher's looks, default 60" }
            }), json!(["what"])),
        }),
        json!({
            "name": "runtime_kill",
            "description": "Send a signal to a process of the running host: kill (ends it, after a model call in flight), term (no new work), stop, cont.",
            "inputSchema": object(json!({
                "pid": { "type": "integer" },
                "signal": { "type": "string", "enum": ["kill", "term", "stop", "cont"] }
            }), json!(["pid"])),
        }),
        json!({
            "name": "journal_list",
            "description": "The runs in the runtime's journal: id, start and end, what was run, events and model calls.",
            "inputSchema": object(json!({}), json!([])),
        }),
        json!({
            "name": "journal_show",
            "description": "A run's events in order (spawns, states, model calls with input and answer, memory changes, signals); filter by kind.",
            "inputSchema": object(json!({
                "run": { "type": "string" },
                "kind": { "type": "string", "description": "only events of this kind: call, memory, state, spawned, signalled, alarm" },
                "limit": { "type": "integer", "description": "default 200" }
            }), json!(["run"])),
        }),
        json!({
            "name": "memory_facts",
            "description": "The agents' facts known and true at a moment (now by default), bitemporal: a past moment shows what was known then.",
            "inputSchema": object(json!({
                "scope": { "type": "string", "description": "group:watch (default), group:research, shared:NAME" },
                "subject": { "type": "string" },
                "as_of_ms": { "type": "integer" }
            }), json!([])),
        }),
        json!({
            "name": "memory_recall",
            "description": "The agents' facts nearest in meaning to a text, as of now.",
            "inputSchema": object(json!({
                "scope": { "type": "string" },
                "text": { "type": "string" }
            }), json!(["text"])),
        }),
    ]
}

fn p_and_f_tools() -> Value {
    json!([
        {
            "name": "pnf_reading",
            "description": "Read a Point & Figure chart of a symbol from the local store in the order of du Plessis' chapter 11: the standing 45° trend line, the last signal and its stance, open counts with targets, entries and stops, and the current column. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "box_pct": { "type": "number", "description": "box in percent (log scale), default 1" },
                    "reversal": { "type": "integer", "description": "default 3" },
                    "method": { "type": "string", "enum": ["close", "hl", "lh", "ohlc"], "description": "default close" },
                    "tf": { "type": "string", "description": "1d (default) or an intraday timeframe the store holds" },
                    "from": { "type": "string", "description": "YYYY-MM-DD" }
                },
                "required": ["symbol"]
            }
        },
        {
            "name": "run_trace",
            "description": "Run a registered strategy over one symbol's daily history and return its trace: each step with the date, the P&F events that became known at that bar, the last column (X7, O3), the position before, the new target and the strategy's reasons; and the trades. For debugging and explaining a strategy. Read-only, no orders.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "strategy": { "type": "string", "description": "a name from strategies/ (pnf_trend)" },
                    "symbol": { "type": "string" },
                    "box_pct": { "type": "number" },
                    "from": { "type": "string", "description": "YYYY-MM-DD" },
                    "only": { "type": "string", "enum": ["decisions", "all"], "description": "default decisions: steps that changed the target or carry a reason" }
                },
                "required": ["strategy", "symbol"]
            }
        },
        {
            "name": "explain_decision",
            "description": "The decision of a strategy on a symbol on or before a date, with the eight steps before it and the trade it belongs to: what was known at that bar and why the strategy acted. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "strategy": { "type": "string" },
                    "symbol": { "type": "string" },
                    "date": { "type": "string", "description": "YYYY-MM-DD" },
                    "box_pct": { "type": "number" }
                },
                "required": ["strategy", "symbol", "date"]
            }
        },
        {
            "name": "pnf_scan",
            "description": "Divide symbols into buy, buy-watch, sell, sell-watch and neither lists (chapter 12): a fresh 3-box signal on the box_pct chart, the 45° trend agreeing, and a half-box chart confirming. Read-only.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "symbols": { "type": "array", "items": { "type": "string" } },
                    "box_pct": { "type": "number", "description": "default 1" }
                },
                "required": ["symbols"]
            }
        }
    ])
}

/// A tool result: the JSON as text, or the error with `isError`.
fn call(params: &Value) -> Value {
    let name = params.get("name").and_then(Value::as_str).unwrap_or_default();
    let args = params.get("arguments").cloned().unwrap_or(Value::Null);
    let outcome = match name {
        "pnf_reading" => reading_tool(&args),
        "pnf_scan" => scan_tool(&args),
        "run_trace" => run_trace_tool(&args),
        "explain_decision" => explain_tool(&args),
        "runtime_ps" => ps_tool(),
        "runtime_spawn" => spawn_tool(&args),
        "runtime_kill" => kill_tool(&args),
        "journal_list" => journal_list_tool(),
        "journal_show" => journal_show_tool(&args),
        "memory_facts" => memory_facts_tool(&args),
        "memory_recall" => memory_recall_tool(&args),
        other => match (other.strip_prefix("lfn_"), crate::programs_cmd::call(other, &args)) {
            (Some(function), _) => lfn_tool(function, args),
            (None, Some(answer)) => answer,
            (None, None) => Err(anyhow::anyhow!("no tool {other}")),
        },
    };
    match outcome {
        Ok(value) => json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
        Err(error) => {
            json!({ "content": [{ "type": "text", "text": error.to_string() }], "isError": true })
        }
    }
}

/// The settings a reading needs.
struct Spec<'a> {
    symbol: String,
    box_pct: f64,
    reversal: i64,
    method: Method,
    tf: &'a str,
    from: Option<&'a str>,
}

impl<'a> Spec<'a> {
    fn of(args: &'a Value, symbol: &str) -> anyhow::Result<Self> {
        let method_name = args.get("method").and_then(Value::as_str).unwrap_or("close");
        Ok(Self {
            symbol: symbol.to_uppercase(),
            box_pct: args.get("box_pct").and_then(Value::as_f64).unwrap_or(1.0),
            reversal: args.get("reversal").and_then(Value::as_i64).unwrap_or(3),
            method: Method::parse(method_name)
                .ok_or_else(|| anyhow::anyhow!("method close|hl|lh|ohlc, not {method_name}"))?,
            tf: args.get("tf").and_then(Value::as_str).unwrap_or("1d"),
            from: args.get("from").and_then(Value::as_str),
        })
    }
}

/// Reads the chart of a spec, with the time of each bar.
fn load(store: &norsty_data::Store, spec: &Spec<'_>) -> anyhow::Result<(Reading, Vec<String>)> {
    let bars = store.bars(
        &spec.symbol,
        spec.tf,
        spec.from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    anyhow::ensure!(!bars.c.is_empty(), "no {} bars of {} in the store", spec.tf, spec.symbol);
    let series = norsty_pnf::Series {
        close: &bars.c,
        high: Some(&bars.h),
        low: Some(&bars.l),
        open: Some(&bars.o),
    };
    let chart =
        norsty_pnf::build(series, spec.box_pct, spec.reversal, spec.method, ScaleKind::Pct)?;
    let times = bars.t.iter().map(ToString::to_string).collect();
    Ok((read(&chart, &Rules::default()), times))
}

/// A reading with levels turned into prices and bars into times.
fn summary(reading: &Reading, times: &[String]) -> Value {
    let price = |level: i64| reading.scale.price(level);
    let when = |bar: usize| times.get(bar).cloned();
    json!({
        "as_of": when(reading.bar),
        "trend": reading.trend.map(|l| json!({
            "trend": l.trend, "from": price(l.level), "drawn_at": when(l.drawn), "touches": l.touches,
        })),
        "last_signal": reading.last_signal.map(|e| json!({
            "pattern": e.pattern, "side": e.side, "price": price(e.level), "known_at": when(e.bar),
        })),
        "stance": reading.stance,
        "current_column": reading.column.map(|c| json!({
            "kind": c.kind, "edge": price(c.edge), "beyond_previous": c.beyond_previous,
        })),
        "open_counts": reading.open_counts.iter().map(|k| json!({
            "side": k.side, "measure": k.measure, "target": price(k.target),
            "entry": price(k.entry), "stops": k.stops.map(price),
            "active": k.activated.is_some(), "reward_to_risk": k.reward_to_risk(&reading.scale),
        })).collect::<Vec<_>>(),
        "counts_met": reading.achieved.len(),
        "counts_cancelled": reading.negated.len(),
    })
}

fn str_arg<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| anyhow::anyhow!("{key} is required"))
}

fn is_decision(step: &Value) -> bool {
    !step["target"].is_null() || step["notes"].as_array().is_some_and(|n| !n.is_empty())
}

fn run_trace_tool(args: &Value) -> anyhow::Result<Value> {
    let (steps, trades) = crate::decisions::trace(
        str_arg(args, "strategy")?,
        str_arg(args, "symbol")?,
        args.get("box_pct").and_then(Value::as_f64),
        args.get("from").and_then(Value::as_str),
    )?;
    let all = args.get("only").and_then(Value::as_str) == Some("all");
    let steps: Vec<Value> = steps.into_iter().filter(|s| all || is_decision(s)).collect();
    Ok(json!({ "steps": steps, "trades": trades }))
}

fn explain_tool(args: &Value) -> anyhow::Result<Value> {
    let date = str_arg(args, "date")?;
    let (steps, trades) = crate::decisions::trace(
        str_arg(args, "strategy")?,
        str_arg(args, "symbol")?,
        args.get("box_pct").and_then(Value::as_f64),
        None,
    )?;
    let at = steps
        .iter()
        .rposition(|s| s["date"].as_str().is_some_and(|d| d <= date) && is_decision(s))
        .ok_or_else(|| anyhow::anyhow!("no decision on or before {date}"))?;
    let day = steps[at]["date"].as_str().unwrap_or_default().to_owned();
    let trade = trades.as_array().into_iter().flatten().find(|t| {
        let (entry, exit) = (t["entry"].as_str().unwrap_or(""), t["exit"].as_str().unwrap_or(""));
        entry <= day.as_str() && day.as_str() <= exit
    });
    Ok(json!({
        "decision": steps[at],
        "before": steps[at.saturating_sub(8)..at],
        "trade": trade,
    }))
}

fn open_store() -> anyhow::Result<norsty_data::Store> {
    let settings = norsty_core::config::Settings::load();
    Ok(norsty_data::Store::open(&settings.data)?)
}

fn reading_tool(args: &Value) -> anyhow::Result<Value> {
    let symbol = args
        .get("symbol")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow::anyhow!("symbol is required"))?;
    let spec = Spec::of(args, symbol)?;
    let (reading, times) = load(&open_store()?, &spec)?;
    Ok(summary(&reading, &times))
}

fn scan_tool(args: &Value) -> anyhow::Result<Value> {
    let symbols: Vec<&str> = args
        .get("symbols")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    anyhow::ensure!(!symbols.is_empty(), "symbols is required");
    let store = open_store()?;
    let mut out = Vec::new();
    for symbol in symbols {
        let medium = Spec::of(args, symbol)?;
        let mut short = Spec::of(args, symbol)?;
        short.box_pct = medium.box_pct / 2.0;
        let verdict = load(&store, &medium).and_then(|(m, _)| {
            let (s, _) = load(&store, &short)?;
            Ok(classify(&m, &s, None, &ScanRules::default()))
        });
        out.push(match verdict {
            Ok(v) => json!({ "symbol": medium.symbol, "verdict": v }),
            Err(error) => json!({ "symbol": medium.symbol, "error": error.to_string() }),
        });
    }
    Ok(Value::Array(out))
}

fn data() -> std::path::PathBuf {
    norsty_core::config::Settings::load().data
}

fn lfn_tool(function: &str, input: Value) -> anyhow::Result<Value> {
    let runner = crate::lfn_cmd::runner(norsty_lfn::cache::Mode::Auto)?;
    let rt = tokio::runtime::Runtime::new()?;
    Ok(rt.block_on(norsty_agents::functions::call(&runner, function, input))?)
}

fn ps_tool() -> anyhow::Result<Value> {
    Ok(crate::run_cmd::ps_value(&data())?
        .unwrap_or_else(|| json!({ "host": null, "processes": [] })))
}

/// The commands a spawned host may run; none sends or proposes an order.
const SPAWNABLE: [&str; 5] = ["read", "watch", "research", "analyse", "shadow"];

fn spawn_tool(args: &Value) -> anyhow::Result<Value> {
    let what = str_arg(args, "what")?;
    anyhow::ensure!(SPAWNABLE.contains(&what), "spawn one of {SPAWNABLE:?}, not {what}");
    let data = data();
    if let Some(ps) = crate::run_cmd::ps_value(&data)? {
        anyhow::bail!("a host runs already (pid {}): kill its agents first", ps["host"]);
    }
    let symbols: Vec<String> = args["symbols"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str())
        .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .map(str::to_uppercase)
        .collect();
    anyhow::ensure!(what == "research" || !symbols.is_empty(), "{what} needs symbols");
    let mut command = std::process::Command::new(std::env::current_exe()?);
    command.arg("run").arg(what).args(&symbols);
    if let Some(strategy) = args["strategy"].as_str() {
        command.args(["--strategy", strategy]);
    }
    if let Some(local) = args["local"].as_str() {
        command.args(["--local", local]);
    }
    if let Some(every) = args["every"].as_u64() {
        command.args(["--every", &every.to_string()]);
    }
    let log_path = data.join(format!("runtime/host-{}.log", jiff::Timestamp::now().as_second()));
    let log = std::fs::File::create(&log_path)?;
    let child =
        command.stdin(std::process::Stdio::null()).stdout(log.try_clone()?).stderr(log).spawn()?;
    Ok(json!({ "host_pid": child.id(), "log": log_path, "what": what, "symbols": symbols }))
}

fn kill_tool(args: &Value) -> anyhow::Result<Value> {
    let pid = args["pid"].as_u64().ok_or_else(|| anyhow::anyhow!("a pid"))?;
    let signal = args["signal"].as_str().unwrap_or("kill");
    crate::run_cmd::send_signal(&data(), pid, signal)?;
    Ok(json!({ "sent": signal, "pid": pid }))
}

fn journal() -> anyhow::Result<norsty_runtime::journal::Journal> {
    Ok(norsty_runtime::journal::Journal::open(&crate::run_cmd::journal_path(&data()))?)
}

fn journal_list_tool() -> anyhow::Result<Value> {
    Ok(json!(journal()?.runs()?))
}

fn journal_show_tool(args: &Value) -> anyhow::Result<Value> {
    let run = str_arg(args, "run")?;
    let limit = usize::try_from(args["limit"].as_u64().unwrap_or(200)).unwrap_or(200);
    let kind = args["kind"].as_str();
    let events: Vec<Value> = journal()?
        .events(run)?
        .into_iter()
        .filter(|e| kind.is_none_or(|k| e["event"] == k))
        .take(limit)
        .collect();
    Ok(json!(events))
}

fn memory_facts_tool(args: &Value) -> anyhow::Result<Value> {
    let scope = args["scope"].as_str().unwrap_or("group:watch");
    let at = args["as_of_ms"].as_i64().unwrap_or_else(|| jiff::Timestamp::now().as_millisecond());
    let memory = crate::memory_cmd::open(&data())?;
    Ok(json!(memory.facts(
        scope,
        args["subject"].as_str(),
        None,
        norsty_runtime::memory::AsOf::at(at)
    )?))
}

fn memory_recall_tool(args: &Value) -> anyhow::Result<Value> {
    let scope = args["scope"].as_str().unwrap_or("group:watch");
    let text = str_arg(args, "text")?;
    let now = jiff::Timestamp::now().as_millisecond();
    let memory = crate::memory_cmd::open(&data())?;
    let hits = memory.recall(scope, text, norsty_runtime::memory::AsOf::at(now), 8)?;
    Ok(json!(
        hits.into_iter().map(|(f, score)| json!({ "score": score, "fact": f })).collect::<Vec<_>>()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn initialize_and_list_tools() {
        let init =
            answer(&json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} }));
        let init = init.unwrap_or_default();
        assert_eq!(init["result"]["serverInfo"]["name"], "norsty");
        let list = answer(&json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
            .unwrap_or_default();
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["name"].as_str())
            .collect();
        assert_eq!(
            names[..11],
            [
                "pnf_reading",
                "run_trace",
                "explain_decision",
                "pnf_scan",
                "runtime_ps",
                "runtime_spawn",
                "runtime_kill",
                "journal_list",
                "journal_show",
                "memory_facts",
                "memory_recall",
            ]
        );
        assert!(names.contains(&"lfn_read_chart") && names.contains(&"lfn_news_context"));
        // Every tool's input is an object schema.
        for tool in list["result"]["tools"].as_array().into_iter().flatten() {
            assert_eq!(tool["inputSchema"]["type"], "object", "{}", tool["name"]);
        }
        // Notifications get no reply.
        assert!(
            answer(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none()
        );
    }

    #[test]
    fn dsl_tools_answer_errors_for_agents_and_refuse_the_held_out_period() {
        let r = call(
            &json!({ "name": "validate_dsl", "arguments": { "source": "(strategy \"t\" (version 1)" } }),
        );
        let text = r["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("never closed") && text.contains("\"ok\":false"), "{text}");
        let r = call(
            &json!({ "name": "get_pf_sequence", "arguments": { "symbol": "SPY", "as_of": "2024-03-01" } }),
        );
        assert_eq!(r["isError"], true);
        assert!(r["content"][0]["text"].as_str().unwrap().contains("held-out"));
        let r = call(
            &json!({ "name": "simulate_dsl", "arguments": { "source": include_str!("../../../strategies/pnf_trend.nrs"), "from": "2024-02-01" } }),
        );
        assert_eq!(r["isError"], true);
    }

    #[test]
    fn a_bad_call_is_a_tool_error() {
        let r = call(&json!({ "name": "pnf_reading", "arguments": {} }));
        assert_eq!(r["isError"], true);
        let r = call(&json!({ "name": "place_order", "arguments": {} }));
        assert_eq!(r["isError"], true);
        let r = call(&json!({ "name": "runtime_spawn", "arguments": { "what": "trade" } }));
        assert_eq!(r["isError"], true, "only analysis hosts spawn");
        let r = call(&json!({ "name": "lfn_no_such", "arguments": {} }));
        assert_eq!(r["isError"], true);
    }
}
