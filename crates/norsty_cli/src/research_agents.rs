//! The research agents as processes of `norsty run` (plan L7): the researcher and the critic
//! over the atlas, the analyst over a pinned strategy's trade cards, and the trading agent
//! in shadow. Analysis only: none of them holds the order capability, so none can send or
//! propose an order; the shadow agent records what the strategy would do.

use std::path::Path;
use std::time::Duration;

use norsty_agents::functions::critique_study::{CritiqueStudy, Draft};
use norsty_agents::functions::draft_finding::{DraftFinding, StudySummary};
use norsty_agents::functions::find_weakness::{CardGroup, CardSummary, FindWeakness};
use norsty_backtest::{Config, Input, Report};
use norsty_lfn::Capability;
use norsty_runtime::memory::{NewFact, Scope};
use norsty_runtime::{Priority, Runtime, Spawn};
use norsty_strategy::Trace;
use serde_json::{Value, json};

/// The atlas as the researcher reads it: the method, the trial count, the deflated
/// Sharpe, and the groups that hold best and worst out of sample.
pub fn atlas_summary(data: &Path) -> anyhow::Result<StudySummary> {
    let text = std::fs::read_to_string(data.join("lab/atlas.json"))
        .map_err(|e| anyhow::anyhow!("no atlas report ({e}): run norsty atlas"))?;
    let atlas: Value = serde_json::from_str(&text)?;
    let mut rows: Vec<&Value> =
        atlas["rows"].as_array().map(|r| r.iter().collect()).unwrap_or_default();
    let mean = |r: &Value, p: &str| r[p]["mean"].as_f64().unwrap_or(0.0);
    rows.sort_by(|a, b| mean(b, "held_out").total_cmp(&mean(a, "held_out")));
    let line = |r: &Value| {
        format!(
            "{} {}: before n={} mean {:+.2}% hit {:.2}; held out n={} mean {:+.2}% hit {:.2}",
            r["variant"].as_str().unwrap_or(""),
            r["group"].as_str().unwrap_or(""),
            r["before"]["n"],
            mean(r, "before") * 100.0,
            r["before"]["hit_rate"].as_f64().unwrap_or(0.0),
            r["held_out"]["n"],
            mean(r, "held_out") * 100.0,
            r["held_out"]["hit_rate"].as_f64().unwrap_or(0.0),
        )
    };
    let n = rows.len();
    let picked: Vec<String> =
        rows.iter().take(8).chain(rows.iter().skip(n.saturating_sub(4))).map(|r| line(r)).collect();
    Ok(StudySummary {
        name: "atlas".into(),
        method: format!(
            "today's listed symbols, daily closes on 6 box and reversal variants, the return {} bars after each chapter-3 event net of {} bp, groups by pattern, side and regime (the stance against the main 45-degree line), tried before 2023, held out from 2023; best group by Sharpe before 2023: {}",
            atlas["horizon_bars"], atlas["round_trip_bps"], atlas["best_before"]["group"]
        ),
        trials: usize::try_from(atlas["trials_in_family"].as_u64().unwrap_or(0)).unwrap_or(0),
        deflated_sharpe: atlas["best_deflated_sharpe"].as_f64(),
        rows: picked,
    })
}

/// The researcher drafts a finding, the critic judges it; both go to the journal.
pub fn research(rt: &Runtime, data: &Path) -> anyhow::Result<()> {
    let summary = atlas_summary(data)?;
    let spec = Spawn::new("research atlas", "research", Priority::Batch).with(Capability::Memory);
    rt.spawn(spec, None, move |ctx| async move {
        let finding = ctx.llm(&DraftFinding, &summary).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "researcher": finding.output }));
        let draft = Draft { study: summary, finding: finding.output };
        let critique = ctx.llm(&CritiqueStudy, &draft).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "critic": critique.output }));
        let text = format!(
            "atlas finding: {} (critic: {:?})",
            draft.finding.claim, critique.output.judgement
        );
        let fact = NewFact::new(
            "atlas",
            "finding",
            json!({ "finding": draft.finding, "critique": critique.output }),
            &text,
        );
        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
        Ok(())
    });
    Ok(())
}

/// Trade cards by code from a traced run, grouped by entry signal and exit reason.
fn card_groups(report: &Report, closes: &[f64], opens: &[f64]) -> Vec<CardGroup> {
    let signal_at = |bar: usize| -> String {
        report
            .trace
            .iter()
            .rev()
            .find(|s| s.bar <= bar && s.target.is_some())
            // The basic signal the strategy acted on, when the bar had one, else its last event.
            .and_then(|s| {
                s.events
                    .iter()
                    .rev()
                    .find(|e| norsty_agents::blind::basic(e.pattern))
                    .or_else(|| s.events.last())
            })
            .map_or_else(
                || "no signal".to_owned(),
                |e| {
                    let debug = format!("{:?}", e.pattern);
                    format!("{} {:?}", debug.split([' ', '{']).next().unwrap_or_default(), e.side)
                },
            )
    };
    let mut groups: std::collections::BTreeMap<String, Vec<(f64, f64, f64)>> =
        std::collections::BTreeMap::new();
    for t in &report.trades {
        let Some(&entry) = opens.get(t.entry_bar) else { continue };
        if entry <= 0.0 || t.exit_bar < t.entry_bar {
            continue;
        }
        let path = &closes[t.entry_bar..=t.exit_bar.min(closes.len() - 1)];
        let mae = path.iter().map(|c| c / entry - 1.0).fold(0.0, f64::min);
        let mfe = path.iter().map(|c| c / entry - 1.0).fold(0.0, f64::max);
        let key = format!(
            "entry {}, exit {}",
            signal_at(t.entry_bar.saturating_sub(1)),
            signal_at(t.exit_bar.saturating_sub(1))
        );
        groups.entry(key).or_default().push((t.ret, mae, mfe));
    }
    groups
        .into_iter()
        .map(|(group, v)| {
            let n = v.len() as f64;
            CardGroup {
                group,
                trades: v.len(),
                mean_return_pct: v.iter().map(|x| x.0).sum::<f64>() / n * 100.0,
                hit_rate: v.iter().filter(|x| x.0 > 0.0).count() as f64 / n,
                mean_mae_pct: v.iter().map(|x| x.1).sum::<f64>() / n * 100.0,
                mean_mfe_pct: v.iter().map(|x| x.2).sum::<f64>() / n * 100.0,
            }
        })
        .collect()
}

/// The analyst: a pinned strategy over `symbols` on history, its trade cards by code, and
/// `find_weakness` over their summary.
pub fn analyse(rt: &Runtime, strategy: &str, symbols: &[String]) -> anyhow::Result<()> {
    let entry = norsty_strategies::find(strategy)
        .ok_or_else(|| anyhow::anyhow!("no strategy {strategy}"))?;
    let mut config = Config::default();
    config.trace = Trace::On;
    let mut groups: std::collections::BTreeMap<String, (CardGroup, f64)> =
        std::collections::BTreeMap::new();
    for symbol in symbols {
        let (data, _) = crate::backtest_cmd::load(&symbol.to_uppercase(), None)?;
        let strategy =
            entry.make(&norsty_strategies::Params::default()).map_err(anyhow::Error::msg)?;
        let report = norsty_backtest::run(
            strategy,
            Input { bars: &data.bars, times: &data.times, splits: &data.splits },
            &config,
        )?;
        let closes: Vec<f64> = data.bars.iter().map(|b| b.close).collect();
        let opens: Vec<f64> = data.bars.iter().map(|b| b.open).collect();
        // Pool the symbols' groups, weighting by trades.
        for g in card_groups(&report, &closes, &opens) {
            let slot = groups.entry(g.group.clone()).or_insert_with(|| {
                (
                    CardGroup {
                        trades: 0,
                        mean_return_pct: 0.0,
                        hit_rate: 0.0,
                        mean_mae_pct: 0.0,
                        mean_mfe_pct: 0.0,
                        group: g.group.clone(),
                    },
                    0.0,
                )
            });
            let (w0, w1) = (slot.1, g.trades as f64);
            let mix = |a: f64, b: f64| (a * w0 + b * w1) / (w0 + w1);
            slot.0 = CardGroup {
                group: g.group.clone(),
                trades: slot.0.trades + g.trades,
                mean_return_pct: mix(slot.0.mean_return_pct, g.mean_return_pct),
                hit_rate: mix(slot.0.hit_rate, g.hit_rate),
                mean_mae_pct: mix(slot.0.mean_mae_pct, g.mean_mae_pct),
                mean_mfe_pct: mix(slot.0.mean_mfe_pct, g.mean_mfe_pct),
            };
            slot.1 = w0 + w1;
        }
    }
    let summary = CardSummary {
        strategy: format!("{}@{}", entry.name, crate::atlas_cmd::commit()),
        run: format!("{} on daily history, next-open fills, Alpaca fees", symbols.join(" ")),
        groups: groups.into_values().map(|g| g.0).collect(),
    };
    println!("{}", json!({ "cards": summary }));
    let spec = Spawn::new(&format!("analyse {}", entry.name), "research", Priority::Batch)
        .with(Capability::Memory);
    rt.spawn(spec, None, move |ctx| async move {
        let found = ctx.llm(&FindWeakness, &summary).await.map_err(|e| e.to_string())?;
        println!("{}", json!({ "analyst": found.output }));
        let text = format!(
            "{} weaknesses: {}",
            summary.strategy,
            found
                .output
                .hypotheses
                .iter()
                .map(|h| h.weakness.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
        let fact = NewFact::new(
            &summary.strategy,
            "weaknesses",
            serde_json::to_value(&found.output).unwrap_or_default(),
            &text,
        );
        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
        Ok(())
    });
    Ok(())
}

/// The trading agent in shadow: a pinned strategy on a symbol's bars as they close, each
/// new decision recorded (memory and stdout), no order capability. Paper with orders comes
/// only after the user's word.
pub fn shadow(rt: &Runtime, strategy: &str, symbol: &str, every: Duration) -> anyhow::Result<()> {
    let entry = norsty_strategies::find(strategy)
        .ok_or_else(|| anyhow::anyhow!("no strategy {strategy}"))?;
    let symbol = symbol.to_uppercase();
    let name = entry.name;
    let program =
        entry.program(&norsty_strategies::Params::default()).map_err(anyhow::Error::msg)?;
    let spec = Spawn::new(&format!("shadow {name} {symbol}"), "watch", Priority::Trading)
        .with(Capability::Bars)
        .with(Capability::Memory);
    rt.spawn(spec, None, move |ctx| async move {
        // At the start only the decision in force is recorded; afterwards every new one.
        let mut seen: Option<usize> = None;
        while !ctx.terminating() {
            let bars = ctx.bars(&symbol, "1d").await.map_err(|e| e.to_string())?;
            let ohlc: Vec<norsty_pnf::Bar> = (0..bars.len())
                .map(|i| norsty_pnf::Bar { open: bars.o[i], high: bars.h[i], low: bars.l[i], close: bars.c[i] })
                .collect();
            // The strategy is rebuilt from the bars each look: it holds no state across awaits.
            let mut running = norsty_dsl::Running::new(program.clone());
            if let Some(benchmark) = &program.relative
                && let Ok(b) = ctx.bars(benchmark, "1d").await
            {
                running = running.with_benchmark(norsty_programs::relative::aligned(&bars.t, &b.t, &b.c));
            }
            let decisions = norsty_strategy::run(running, &ohlc).map_err(|e| e.to_string())?;
            let from = seen.unwrap_or_else(|| decisions.len().saturating_sub(1));
            for d in decisions.iter().skip(from) {
                let at = bars.t.get(d.bar).copied().unwrap_or_default();
                println!("{}", json!({ "shadow": name, "symbol": symbol, "bar": d.bar, "t": at, "target": d.target }));
                let text = format!("{name} on {symbol} would hold {} from bar {}", d.target, d.bar);
                let mut fact = NewFact::new(&symbol, &format!("shadow:{name}"), json!({ "target": d.target, "bar": d.bar, "t": at }), &text);
                // True in the market from the decision's bar, known from now.
                fact.valid_from = Some(at * 1000);
                ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
            }
            seen = Some(decisions.len());
            ctx.sleep(every).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    Ok(())
}

/// The writing agent (plan R5): `write_program` turns `thesis` into the next version of
/// `name` (the compiler's errors go back to the model within the call), the store keeps
/// it, and the gates run it through the emulator. It sees the earlier version, what the
/// gates said of it (the held-out check as passed or failed only) and nothing of the
/// market. Its outcome is remembered.
pub fn write(rt: &Runtime, name: &str, thesis: &str, data: &Path) -> anyhow::Result<()> {
    use norsty_agents::functions::write_program::{WriteProgram, WriteRequest};

    let store = norsty_programs::Store::open(&crate::programs_cmd::store_path(data))?;
    let latest = store.get(name, None)?;
    let mut notes: Vec<String> = match &latest {
        Some(l) => norsty_programs::for_agents(&store.gates(&l.name, l.version)?)
            .iter()
            .map(|g| format!("{} {}: {}", g["gate"], g["outcome"], g["details"]))
            .collect(),
        None => Vec::new(),
    };
    // Lessons of theses made before the held-out period only (plan R6), the nearest in
    // meaning to this thesis (A2r.2).
    notes.extend(
        api_over(data).lessons_for(thesis, rt.now())?.into_iter().map(|l| format!("lesson: {l}")),
    );
    // Programs close to this thesis already stored (plan Q2): the writer sees what was
    // tried, so a variant is new rules rather than the same ones renamed.
    let similar = norsty_proto::research::SimilarProgramsArgs {
        text: thesis.to_owned(),
        k: Some(3),
        as_of_ms: Some(rt.now()),
        source: None,
    };
    notes.extend(
        api_over(data)
            .similar_programs(&similar)?
            .into_iter()
            .map(|p| format!("tried already: {} — {}", p.program, p.explain)),
    );
    let request = WriteRequest {
        name: name.to_owned(),
        version: latest.as_ref().map_or(1, |l| l.version + 1),
        thesis: thesis.to_owned(),
        previous: latest.map(|l| l.source),
        notes,
    };
    let (name, thesis, data) = (name.to_owned(), thesis.to_owned(), data.to_path_buf());
    let spec = Spawn::new(&format!("write {name}"), "write", Priority::Interactive)
        .with(Capability::Memory);
    rt.spawn(spec, None, move |ctx| async move {
        let written = ctx.llm(&WriteProgram, &request).await.map_err(|e| e.to_string())?;
        let author = format!("writer:{}", written.model);
        let source = written.output.source.clone();
        let (thesis_kept, data_kept) = (thesis.clone(), data.clone());
        let now = ctx.runtime().now();
        // The gates read the store and run backtests: blocking work, off the runtime's threads.
        let outcome = tokio::task::spawn_blocking(move || -> anyhow::Result<Value> {
            let store = norsty_programs::Store::open(&crate::programs_cmd::store_path(&data_kept))?;
            let stored = store.submit(&source, &author, &thesis_kept, now)?;
            let market = crate::programs_cmd::StoreMarket::new(&data_kept);
            let gates = norsty_programs::Gates {
                store: &store,
                market: &market,
                ledger: data_kept.join("trials.jsonl"),
                now_ms: now,
            };
            // Through shadow: a program the emulator passed starts its shadow at this moment.
            let (stored, rows) = gates.run(&stored.name, Some(stored.version), norsty_programs::Gate::Shadow)?;
            Ok(json!({ "program": stored.id(), "author": stored.author, "attempts": written.attempts, "usd": written.usd, "gates": norsty_programs::for_agents(&rows) }))
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
        println!("{outcome}");
        let last = outcome["gates"].as_array().and_then(|g| g.last()).cloned().unwrap_or_default();
        let text = format!("{} reached {} ({})", outcome["program"], last["gate"], last["outcome"]);
        let fact = NewFact::new(&name, "gates", outcome, &text);
        ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
        Ok(())
    });
    Ok(())
}

/// A blind view of `bars` (1% x 3, the last 24 columns) and the chart's columns.
/// The service layer over the store at `data`.
fn api_over(data: &Path) -> norsty_api::Api {
    let mut settings = norsty_core::config::Settings::load();
    settings.data = data.to_path_buf();
    norsty_api::Api::new(settings)
}

/// Analogues a reader sees beside a symbol's blind chart at `now_ms` (plan A2r.3): five
/// stretches of other symbols, without their names or dates. Context only, so a failed
/// search is logged and the chart goes without them.
async fn analogues(
    api: &norsty_api::Api,
    symbol: &str,
    now_ms: i64,
) -> Vec<norsty_agents::blind::Analogue> {
    const ANALOGUES: usize = 5;
    let (api, symbol) = (api.clone(), symbol.to_owned());
    let found =
        tokio::task::spawn_blocking(move || api.analogues_learnt(&symbol, now_ms, ANALOGUES)).await;
    match found {
        Ok(Ok(found)) => found
            .into_iter()
            .map(|a| norsty_agents::blind::Analogue {
                tokens: a.tokens,
                followed_bp: a.return_fraction.map(|r| (r * 10_000.0).round() as i64),
            })
            .collect(),
        Ok(Err(e)) => {
            eprintln!("{}", json!({ "analogues": e.to_string() }));
            Vec::new()
        }
        Err(e) => {
            eprintln!("{}", json!({ "analogues": e.to_string() }));
            Vec::new()
        }
    }
}

fn blind_view(
    bars: &norsty_core::bars::Bars,
) -> Result<(norsty_agents::blind::BlindChart, norsty_pnf::Chart), String> {
    let chart = norsty_agents::blind::chart(&bars.c, 1.0, 3).ok_or("no chart")?;
    let view =
        norsty_agents::blind::BlindChart::of(&chart, 1.0, 24, 6).ok_or("fewer than six columns")?;
    Ok((view, chart))
}

/// The research loop (plan R6) on the runtime's clock, live or on history: a researcher
/// reads each symbol's blind chart every `every` and states a thesis when it leans one way
/// with confidence (the critic's rule, by code: under 0.55 or flat, no thesis and no further
/// call); an auditor wakes on the same clock, audits the theses that came due (three new
/// columns or twenty days), keeps the verdict and a lesson from `write_lesson`, and
/// remembers it.
pub fn think(rt: &Runtime, symbols: &[String], every: Duration, data: &Path) {
    use norsty_agents::functions::read_chart::{Direction as Read, ReadChart};
    use norsty_agents::functions::write_lesson::{Audit, WriteLesson};
    use norsty_programs::theses::{Direction, NewThesis, due, verdict};

    let path = crate::programs_cmd::store_path(data);
    let symbols: Vec<String> = symbols.iter().map(|s| s.to_uppercase()).collect();
    let researcher = Spawn::new("researcher", "research", Priority::Batch).with(Capability::Bars);
    let (r_path, r_symbols, api) = (path.clone(), symbols, api_over(data));
    rt.spawn(researcher, None, move |ctx| async move {
        let store = norsty_programs::Store::open(&r_path).map_err(|e| e.to_string())?;
        while !ctx.terminating() {
            let now = ctx.runtime().now();
            let pending = store.pending_theses(now).map_err(|e| e.to_string())?;
            for symbol in &r_symbols {
                if pending.iter().any(|t| &t.symbol == symbol) {
                    continue;
                }
                let bars = ctx.bars(symbol, "1d").await.map_err(|e| e.to_string())?;
                let Ok((mut view, _)) = blind_view(&bars) else { continue };
                view.analogues = analogues(&api, symbol, now).await;
                let read = ctx.llm(&ReadChart, &view).await.map_err(|e| e.to_string())?;
                let direction = match read.output.direction {
                    Read::Up => Direction::Up,
                    Read::Down => Direction::Down,
                    Read::Flat => continue,
                };
                if read.output.confidence < 0.55 {
                    println!("{}", json!({ "critic": "dropped", "symbol": symbol, "confidence": read.output.confidence }));
                    continue;
                }
                let thesis = NewThesis {
                    symbol: symbol.clone(),
                    direction,
                    claim: read.output.reason.clone(),
                    columns: 3,
                    days: 20,
                    author: format!("researcher:{}", read.model),
                    made_ms: now,
                    made_close: bars.c.last().copied().unwrap_or(0.0),
                };
                let id = store.add_thesis(&thesis).map_err(|e| e.to_string())?;
                println!("{}", json!({ "thesis": id, "symbol": symbol, "direction": direction, "confidence": read.output.confidence, "at": now }));
            }
            ctx.sleep(every).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    let auditor = Spawn::new("auditor", "research", Priority::Batch)
        .with(Capability::Bars)
        .with(Capability::Memory);
    let api = api_over(data);
    rt.spawn(auditor, None, move |ctx| async move {
        let store = norsty_programs::Store::open(&path).map_err(|e| e.to_string())?;
        while !ctx.terminating() {
            let now = ctx.runtime().now();
            for thesis in store.pending_theses(now).map_err(|e| e.to_string())? {
                let bars = ctx.bars(&thesis.symbol, "1d").await.map_err(|e| e.to_string())?;
                let Ok((now_view, chart)) = blind_view(&bars) else { continue };
                let new_columns = chart
                    .columns
                    .iter()
                    .filter(|c| bars.t.get(c.i0).is_some_and(|t| t * 1000 > thesis.made_ms))
                    .count();
                if !due(&thesis, new_columns, now) {
                    continue;
                }
                let made = bars.t.partition_point(|t| t * 1000 <= thesis.made_ms);
                let Ok((then_view, _)) = blind_view(&bars.prefix(made)) else { continue };
                let v = verdict(thesis.direction, thesis.made_close, bars.c.last().copied().unwrap_or(0.0), 1.0);
                let audit = Audit {
                    direction: thesis.direction.name().to_owned(),
                    claim: thesis.claim.clone(),
                    then: then_view,
                    now: now_view,
                    moved_boxes: (v.moved_boxes * 10.0).round() / 10.0,
                    verdict: v.status.name().to_owned(),
                };
                let lesson = ctx.llm(&WriteLesson, &audit).await.map_err(|e| e.to_string())?;
                let text = lesson.output.text();
                // A lesson that says what an earlier one said strengthens it (A2r.5); the
                // embedding is CPU work, off the runtime's threads.
                let (repeat_api, repeat_text, id) = (api.clone(), text.clone(), thesis.id);
                let repeats = tokio::task::spawn_blocking(move || repeat_api.lesson_repeats(id, &repeat_text, now))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?;
                store.audit_thesis(thesis.id, v, &text, repeats, now).map_err(|e| e.to_string())?;
                let value = json!({ "thesis": thesis.id, "verdict": v.status, "moved_boxes": v.moved_boxes, "cause": lesson.output.cause, "held_out": thesis.held_out, "repeats": repeats });
                println!("{}", json!({ "audit": value, "lesson": text }));
                let fact = NewFact::new(&thesis.symbol, &format!("lesson:{}", thesis.id), value, &text);
                ctx.remember(&Scope::Own, &fact).await.map_err(|e| e.to_string())?;
            }
            ctx.sleep(every).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
}

/// The trading agent of the autonomous paper mode (plan R7): every `every` it reads the
/// user's switch and, when it is on, takes one look (`autonomy::step`): retirements, then
/// each ticker's plan through the order path of the paper account (the halt, the limits, a
/// stop at the broker, idempotent ids). Off, it sends nothing. Each action is proposed
/// through the runtime (`order.propose`), so the journal holds it.
pub fn trade(rt: &Runtime, every: Duration, data: &Path) -> anyhow::Result<()> {
    use norsty_alpaca::trading::{AlpacaTrading, Auth};

    anyhow::ensure!(
        rt.clock().pace() == norsty_runtime::clock::Pace::Live,
        "the trading agent runs live only: a run on history trades nothing"
    );
    let data = data.to_path_buf();
    let spec = Spawn::new("trader", "trade", Priority::Trading)
        .with(Capability::Bars)
        .with(Capability::ProposeOrder);
    rt.spawn(spec, None, move |ctx| async move {
        let store = norsty_programs::Store::open(&crate::programs_cmd::store_path(&data))
            .map_err(|e| e.to_string())?;
        let market = crate::programs_cmd::StoreMarket::new(&data);
        while !ctx.terminating() {
            let switch = norsty_programs::autonomy::load_switch(&data);
            match switch.filter(|s| s.on) {
                None => println!(
                    "{}",
                    json!({ "trader": "the autonomous paper mode is off: nothing sent" })
                ),
                Some(switch) => {
                    let accounts = norsty_orders::accounts::configured()?;
                    let account =
                        norsty_orders::accounts::find(&accounts, &switch.account)?.clone();
                    let settings = norsty_core::config::Settings::load();
                    let broker = AlpacaTrading::new(
                        &settings.alpaca_paper_url,
                        Auth::Keys {
                            id: settings.alpaca_paper_key_id.clone(),
                            secret: settings.alpaca_paper_secret.clone(),
                        },
                    );
                    let path = norsty_orders::OrderPath::new(account, broker)
                        .map_err(|e| e.to_string())?;
                    let day_pnl =
                        norsty_orders::limits::day_pnl_or_worst(path.broker().day_pnl().await);
                    let gatekeeper = norsty_programs::gatekeeper::Gatekeeper::open(&data);
                    let now = ctx.runtime().now();
                    match norsty_programs::autonomy::step(
                        &path,
                        &market,
                        &store,
                        &gatekeeper,
                        &switch,
                        &data,
                        now,
                        day_pnl,
                    )
                    .await
                    {
                        Ok(actions) => {
                            for action in actions {
                                println!("{action}");
                                ctx.propose_order(action).await.map_err(|e| e.to_string())?;
                            }
                        }
                        Err(e) => println!("{}", json!({ "trader": e })),
                    }
                }
            }
            ctx.sleep(every).await.map_err(|e| e.to_string())?;
        }
        Ok(())
    });
    Ok(())
}
