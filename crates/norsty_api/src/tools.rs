//! The research and runtime tools: a chart's reading and the scan, a strategy's trace and
//! its decisions explained, the process table, spawning and signalling agents, the journal
//! and the memory. Claude reaches them over MCP, the Terminal over `serve`; none trades or
//! proposes an order.

use norsty_backtest::{Config, Input, run};
use norsty_pnf::patterns::Rules;
use norsty_pnf::reading::{Reading, read};
use norsty_pnf::scan::{ScanRules, classify};
use norsty_pnf::{Method, ScaleKind};
use norsty_proto::tools::{
    ExplainArgs, JournalShowArgs, KillArgs, MemoryFactsArgs, MemoryRecallArgs, ReadingArgs,
    ScanArgs, SpawnArgs, Spawnable, TraceArgs, TraceSteps,
};
use serde_json::{Value, json};

use crate::{Api, now_ms, paths};

/// The settings a reading needs.
struct Spec<'a> {
    symbol: String,
    box_pct: f64,
    reversal: i64,
    method: Method,
    timeframe: &'a str,
    from: Option<&'a str>,
}

impl<'a> Spec<'a> {
    fn of(
        symbol: &str,
        box_pct: Option<f64>,
        reversal: Option<i64>,
        method: Option<&str>,
        timeframe: Option<&'a str>,
        from: Option<&'a str>,
    ) -> anyhow::Result<Self> {
        let method_name = method.unwrap_or("close");
        Ok(Self {
            symbol: symbol.to_uppercase(),
            box_pct: box_pct.unwrap_or(1.0),
            reversal: reversal.unwrap_or(3),
            method: Method::parse(method_name)
                .ok_or_else(|| anyhow::anyhow!("method close|hl|lh|ohlc, not {method_name}"))?,
            timeframe: timeframe.unwrap_or("1d"),
            from,
        })
    }
}

/// Reads the chart of a spec, with the time of each bar.
fn read_chart(
    store: &norsty_data::Store,
    spec: &Spec<'_>,
) -> anyhow::Result<(Reading, Vec<String>)> {
    let bars = store.bars(
        &spec.symbol,
        spec.timeframe,
        spec.from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Split,
    )?;
    anyhow::ensure!(
        !bars.c.is_empty(),
        "no {} bars of {} in the store",
        spec.timeframe,
        spec.symbol
    );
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
/// The chart of `symbol`'s daily closes over `benchmark`'s on the days both have one (a 2%
/// box, close only, 3-box), read as of its last bar.
fn relative_reading(
    store: &norsty_data::Store,
    symbol: &str,
    benchmark: &str,
    from: Option<&str>,
) -> anyhow::Result<Reading> {
    let daily = |s: &str| {
        store.bars(
            &s.to_uppercase(),
            "1d",
            from,
            None,
            None,
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        )
    };
    let (mine, theirs) = (daily(symbol)?, daily(benchmark)?);
    let by_day: std::collections::HashMap<i64, f64> =
        theirs.t.iter().map(|t| t.div_euclid(86_400)).zip(theirs.c.iter().copied()).collect();
    let (a, b): (Vec<f64>, Vec<f64>) = mine
        .t
        .iter()
        .zip(&mine.c)
        .filter_map(|(t, c)| by_day.get(&t.div_euclid(86_400)).map(|x| (*c, *x)))
        .unzip();
    anyhow::ensure!(a.len() >= 2, "{symbol} and {benchmark} share no days in the store");
    // The plain ratio, not one normalised at the first day: on a log box the grid then
    // depends on the prices alone, so readers with different spans of history agree.
    let line: Vec<f64> = a.iter().zip(&b).map(|(x, y)| x / y * 100.0).collect();
    let chart = norsty_pnf::indicators::chart(&line, 2.0, 3, ScaleKind::Pct)?
        .ok_or_else(|| anyhow::anyhow!("no relative-strength line of {symbol} over {benchmark}"))?;
    Ok(read(&chart, &Rules::default()))
}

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

fn is_decision(step: &Value) -> bool {
    !step["target"].is_null() || step["notes"].as_array().is_some_and(|n| !n.is_empty())
}

impl Api {
    fn store(&self) -> anyhow::Result<norsty_data::Store> {
        Ok(norsty_data::Store::open(self.data())?)
    }

    /// A chart's reading in the order of chapter 11: the standing 45° line, the last signal
    /// and its stance, the open counts with targets, entries and stops, the current column.
    pub fn pnf_reading(&self, args: &ReadingArgs) -> anyhow::Result<Value> {
        let spec = Spec::of(
            &args.symbol,
            args.box_pct,
            args.reversal,
            args.method.as_deref(),
            args.tf.as_deref(),
            args.from.as_deref(),
        )?;
        let store = self.store()?;
        let (reading, times) = read_chart(&store, &spec)?;
        let mut out = summary(&reading, &times);
        if let Some(benchmark) = &args.benchmark {
            let relative = relative_reading(&store, &spec.symbol, benchmark, spec.from)?;
            let agrees = reading.side().is_some() && reading.side() == relative.side();
            out["relative"] = json!({
                "benchmark": benchmark.to_uppercase(),
                "last_signal": relative.last_signal.map(|e| json!({ "pattern": e.pattern, "side": e.side })),
                "stance": relative.stance,
                "current_column": relative.column.map(|c| c.kind),
                "agrees_with_price": agrees,
            });
        }
        Ok(out)
    }

    /// The chapter-12 scan: each symbol's list on its chart, confirmed by a half-box chart.
    pub fn pnf_scan(&self, args: &ScanArgs) -> anyhow::Result<Value> {
        anyhow::ensure!(!args.symbols.is_empty(), "symbols is required");
        let store = self.store()?;
        let mut out = Vec::new();
        for symbol in &args.symbols {
            let spec = |box_pct: Option<f64>| {
                Spec::of(
                    symbol,
                    box_pct,
                    args.reversal,
                    args.method.as_deref(),
                    args.tf.as_deref(),
                    args.from.as_deref(),
                )
            };
            let medium = spec(args.box_pct)?;
            let short = spec(Some(medium.box_pct / 2.0))?;
            let verdict = read_chart(&store, &medium).and_then(|(m, _)| {
                let (s, _) = read_chart(&store, &short)?;
                Ok(classify(&m, &s, None, &ScanRules::default()))
            });
            out.push(match verdict {
                Ok(v) => json!({ "symbol": medium.symbol, "verdict": v }),
                Err(error) => json!({ "symbol": medium.symbol, "error": error.to_string() }),
            });
        }
        Ok(Value::Array(out))
    }

    /// The steps of a strategy's run with their dates, and the run's trades.
    pub fn trace(
        &self,
        strategy: &str,
        symbol: &str,
        box_pct: Option<f64>,
        from: Option<&str>,
    ) -> anyhow::Result<(Vec<Value>, Value)> {
        let Some(entry) = norsty_strategies::find(strategy) else {
            anyhow::bail!("no strategy {strategy}");
        };
        let data = crate::bars::load(self.data(), &symbol.to_uppercase(), from)?;
        let mut config = Config::default();
        config.trace = norsty_strategy::Trace::On;
        let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
        let params = norsty_strategies::Params { box_pct };
        let report = run(entry.make(&params).map_err(anyhow::Error::msg)?, input, &config)?;
        let date = |bar: usize| {
            data.times.get(bar).map_or_else(String::new, |t| {
                jiff::Timestamp::from_second(*t)
                    .map(|ts| ts.to_zoned_datetime(jiff::tz::TimeZone::UTC).date().to_string())
                    .unwrap_or_default()
            })
        };
        let steps = report
            .trace
            .iter()
            .map(|step| {
                let mut value = serde_json::to_value(step)?;
                value["date"] = json!(date(step.bar));
                Ok(value)
            })
            .collect::<anyhow::Result<_>>()?;
        let trades = json!(
            report
                .trades
                .iter()
                .map(|t| json!({
                    "entry": date(t.entry_bar), "exit": date(t.exit_bar), "ret": t.ret, "pl": t.pl
                }))
                .collect::<Vec<_>>()
        );
        Ok((steps, trades))
    }

    /// A strategy's trace on a symbol: its decisions (or every step) and its trades.
    pub fn run_trace(&self, args: &TraceArgs) -> anyhow::Result<Value> {
        let (steps, trades) =
            self.trace(&args.strategy, &args.symbol, args.box_pct, args.from.as_deref())?;
        let all = args.only == TraceSteps::All;
        let steps: Vec<Value> = steps.into_iter().filter(|s| all || is_decision(s)).collect();
        Ok(json!({ "steps": steps, "trades": trades }))
    }

    /// The decision on or before a date, the eight steps before it and its trade.
    pub fn explain_decision(&self, args: &ExplainArgs) -> anyhow::Result<Value> {
        let date = args.date.as_str();
        let (steps, trades) = self.trace(&args.strategy, &args.symbol, args.box_pct, None)?;
        let at = steps
            .iter()
            .rposition(|s| s["date"].as_str().is_some_and(|d| d <= date) && is_decision(s))
            .ok_or_else(|| anyhow::anyhow!("no decision on or before {date}"))?;
        let day = steps[at]["date"].as_str().unwrap_or_default().to_owned();
        let trade = trades.as_array().into_iter().flatten().find(|t| {
            let (entry, exit) =
                (t["entry"].as_str().unwrap_or(""), t["exit"].as_str().unwrap_or(""));
            entry <= day.as_str() && day.as_str() <= exit
        });
        Ok(json!({
            "decision": steps[at],
            "before": steps[at.saturating_sub(8)..at],
            "trade": trade,
        }))
    }

    /// The running host's process table, when a host runs.
    pub fn processes(&self) -> anyhow::Result<Option<norsty_proto::agents::HostTable>> {
        crate::agents::process_table(self.data())
    }

    /// Starts a host of agents in the background with the `norsty` binary at `binary`; one
    /// host at a time. Its output goes to a log under `runtime/`.
    pub fn spawn(&self, binary: &std::path::Path, args: &SpawnArgs) -> anyhow::Result<Value> {
        let data = self.data();
        if let Some(table) = crate::agents::process_table(data)? {
            anyhow::bail!("a host runs already (pid {}): kill its agents first", table.host);
        }
        let what = args.what.name();
        let symbols: Vec<String> = args
            .symbols
            .iter()
            .filter(|s| s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'))
            .map(|s| s.to_uppercase())
            .collect();
        anyhow::ensure!(
            args.what == Spawnable::Research || !symbols.is_empty(),
            "{what} needs symbols"
        );
        let mut command = std::process::Command::new(binary);
        command.arg("run").arg(what).args(&symbols);
        if let Some(strategy) = &args.strategy {
            command.args(["--strategy", strategy]);
        }
        if let Some(local) = &args.local {
            command.args(["--local", local]);
        }
        if let Some(every) = args.every {
            command.args(["--every", &every.to_string()]);
        }
        let log_path = data.join(format!("runtime/host-{}.log", now_ms() / 1000));
        let log = std::fs::File::create(&log_path)?;
        let child = command
            .stdin(std::process::Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .spawn()?;
        Ok(json!({ "host_pid": child.id(), "log": log_path, "what": what, "symbols": symbols }))
    }

    /// A signal to a process of the running host (kill by default).
    pub fn kill(&self, args: &KillArgs) -> anyhow::Result<Value> {
        let signal = args.signal.as_deref().unwrap_or("kill");
        self.signal(args.pid, signal)?;
        Ok(json!({ "sent": signal, "pid": args.pid }))
    }

    fn journal(&self) -> anyhow::Result<norsty_runtime::journal::Journal> {
        Ok(norsty_runtime::journal::Journal::open(&paths::journal(self.data()))?)
    }

    /// The runs in the journal.
    pub fn journal_runs(&self) -> anyhow::Result<Value> {
        Ok(json!(self.journal()?.runs()?))
    }

    /// A run's events in order, of one kind when asked.
    pub fn journal_events(&self, args: &JournalShowArgs) -> anyhow::Result<Value> {
        let limit = usize::try_from(args.limit.unwrap_or(200)).unwrap_or(200);
        let events: Vec<Value> = self
            .journal()?
            .events(&args.run)?
            .into_iter()
            .filter(|e| args.kind.as_deref().is_none_or(|k| e["event"] == k))
            .take(limit)
            .collect();
        Ok(json!(events))
    }

    /// The facts of a scope known and true at a moment (now by default).
    pub fn memory_facts(&self, args: &MemoryFactsArgs) -> anyhow::Result<Value> {
        let scope = args.scope.as_deref().unwrap_or("group:watch");
        let at = args.as_of_ms.unwrap_or_else(now_ms);
        let memory = crate::memory::open(self.data())?;
        Ok(json!(memory.facts(
            scope,
            args.subject.as_deref(),
            None,
            norsty_runtime::memory::AsOf::at(at)
        )?))
    }

    /// The facts of a scope nearest in meaning to a text, as of now.
    pub fn memory_recall(&self, args: &MemoryRecallArgs) -> anyhow::Result<Value> {
        let scope = args.scope.as_deref().unwrap_or("group:watch");
        let memory = crate::memory::open(self.data())?;
        let hits =
            memory.recall(scope, &args.text, norsty_runtime::memory::AsOf::at(now_ms()), 8)?;
        Ok(json!(
            hits.into_iter()
                .map(|(fact, score)| json!({ "score": score, "fact": fact }))
                .collect::<Vec<_>>()
        ))
    }
}
