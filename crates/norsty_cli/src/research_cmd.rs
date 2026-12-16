//! `norsty research --strategy NAME [SYMBOL...]` (also `norsty lab`): one backtest of a
//! strategy per symbol, as the Terminal's Research section draws it: the candles with the fills, the equity against buy and hold,
//! the P&F chart with its signals, the metrics and the trades. Symbols default to the
//! strategy's `[package.metadata.norsty] symbols` in its `Cargo.toml`. No order is sent.

use std::path::PathBuf;

use norsty_backtest::{Config, Input, Report, run};
use norsty_charts::{Chart, Mark, Marker, Ohlc, Panel, PnfColumn, XKind};
use norsty_pnf::construction::Kind;
use norsty_pnf::patterns::{self, Rules, Side};
use norsty_pnf::{Live, Method, ScaleKind};
use norsty_strategy::Strategy;
use serde_json::{Value, json};

use crate::backtest_cmd::{Loaded, load};

#[derive(Debug, clap::Args)]
pub struct Args {
    /// The strategy's name in the registry of `strategies/` (pnf_trend).
    #[arg(long)]
    strategy: String,
    symbols: Vec<String>,
    /// The box in percent, for strategies that take one.
    #[arg(long = "box")]
    box_pct: Option<f64>,
    #[arg(long)]
    from: Option<String>,
}

fn strategies_dir() -> PathBuf {
    std::env::var_os("NORSTY_ROOT")
        .map_or_else(|| PathBuf::from("."), PathBuf::from)
        .join("strategies")
}

/// The P&F chart the strategy read at the last bar, with its basic signals as markers.
fn pnf_chart<S: Strategy>(strategy: &S, data: &Loaded) -> anyhow::Result<Chart> {
    let spec = strategy.chart();
    let mut live = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
    for bar in adjusted(data) {
        live.push(bar);
    }
    let chart = live.chart();
    let price = |level: i64| chart.scale.price(level);
    let cols: Vec<PnfColumn> = chart
        .columns
        .iter()
        .map(|c| PnfColumn { up: c.kind == Kind::X, lo: price(c.lo), hi: price(c.hi) })
        .collect();
    let points = patterns::find(&chart, &Rules::default())
        .iter()
        .map(|e| Marker {
            i: e.column,
            y: price(e.level),
            up: e.side == Side::Buy,
            label: Some(
                format!("{:?}", e.pattern).split([' ', '{']).next().unwrap_or_default().to_owned(),
            ),
        })
        .collect();
    let log = spec.scale == ScaleKind::Pct;
    Ok(Chart {
        title: Some(format!("{} × {} {}", spec.box_size, spec.reversal, method_name(spec.method))),
        x: XKind::Columns,
        times: Vec::new(),
        panels: vec![Panel::new(vec![
            Mark::Columns { cols, box_size: spec.box_size, log },
            Mark::Markers { points },
        ])],
    })
}

const fn method_name(m: Method) -> &'static str {
    match m {
        Method::Close => "close",
        Method::HighLow => "high/low",
        Method::LowHigh => "low/high",
        Method::Ohlc => "OHLC",
    }
}

/// The bars adjusted for every split known at the last bar.
fn adjusted(data: &Loaded) -> Vec<norsty_pnf::Bar> {
    data.bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let f: f64 = data.splits.iter().filter(|s| s.bar > i).map(|s| s.ratio).product();
            norsty_pnf::Bar {
                open: b.open / f,
                high: b.high / f,
                low: b.low / f,
                close: b.close / f,
            }
        })
        .collect()
}

/// One symbol's run as the Research section reads it.
fn lab_run<S: Strategy>(
    symbol: &str,
    strategy: S,
    data: &Loaded,
    config: &Config,
) -> anyhow::Result<Value> {
    let pnf = pnf_chart(&strategy, data)?;
    let strategy_spec = strategy.chart();
    let report = run(
        strategy,
        Input { bars: &data.bars, times: &data.times, splits: &data.splits },
        config,
    )?;
    let candles: Vec<Ohlc> =
        data.bars.iter().map(|b| Ohlc { o: b.open, h: b.high, l: b.low, c: b.close }).collect();
    let fills: Vec<Marker> = report
        .fills
        .iter()
        .map(|f| Marker { i: f.bar, y: f.price, up: f.qty > 0.0, label: None })
        .collect();
    let price = Chart {
        title: Some(symbol.to_owned()),
        x: XKind::Index,
        times: data.times.clone(),
        panels: vec![Panel::new(vec![
            Mark::Candles { bars: candles },
            Mark::Markers { points: fills },
        ])],
    };
    let adjusted = adjusted(data);
    let first = adjusted.first().map_or(1.0, |b| b.open);
    let bench: Vec<f64> = adjusted.iter().map(|b| config.cash * b.close / first).collect();
    let equity = Chart::equity(&report.equity, Some(&bench), data.times.clone());
    let buy_hold = bench.last().map_or(0.0, |b| b / config.cash - 1.0);
    let m = report.metrics;
    Ok(json!({
        "symbol": symbol,
        "charts": { "price": price, "equity": equity, "pnf": pnf },
        "metrics": {
            "trades": m.trades, "total_return": m.total_return, "buy_hold": buy_hold, "cagr": m.cagr,
            "sharpe": m.sharpe, "max_drawdown": m.max_drawdown, "exposure": m.exposure,
            "win_rate": m.win_rate, "fees": m.fees,
        },
        "trades": trades(&report, &data.times),
        "log": why_log(&pnf_events(&strategy_spec, data)?, &report, data),
    }))
}

/// The chapter-3 events of the strategy's chart (adjusted for every split known at the
/// end), each with the bar it became known.
fn pnf_events(
    spec: &norsty_strategy::ChartSpec,
    data: &Loaded,
) -> anyhow::Result<Vec<patterns::Event>> {
    let mut live = Live::new(spec.box_size, spec.reversal, spec.method, spec.scale)?;
    for bar in adjusted(data) {
        live.push(bar);
    }
    Ok(patterns::find(&live.chart(), &Rules::default()))
}

/// The run's log: for each bar, the events that became known at it (acted on when the
/// strategy changed its target at that bar) and the decision.
fn why_log(events: &[patterns::Event], report: &Report, data: &Loaded) -> Value {
    let bars: Vec<Value> = data
        .bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let decision = report.decisions.iter().find(|d| d.bar == i);
            let state = if decision.is_some() { "held" } else { "blocked" };
            let mut rules: Vec<Value> = events
                .iter()
                .filter(|e| e.bar == i)
                .map(|e| {
                    let name = format!("{:?}", e.pattern);
                    let short = name.split([' ', '{']).next().unwrap_or_default();
                    json!({
                        "rule": format!("{short} {:?}", e.side), "state": state,
                        "conds": [
                            { "group": "column", "text": e.column.to_string(), "state": "held" },
                            { "group": "trend", "text": format!("{:?}", e.context), "state": "held" },
                        ],
                    })
                })
                .collect();
            // The event that made the decision names it; its conditions follow it in the log.
            let decided = decision.map(|d| {
                let target = format!("target {:.0}%", d.target * 100.0);
                rules.first().and_then(|r| r["rule"].as_str()).map_or(target.clone(), |r| format!("{r} → {target}"))
            });
            if let (Some(name), Some(first)) = (decided.as_deref(), rules.first_mut()) {
                first["rule"] = json!(name);
            }
            json!({
                "i": i, "date": day(data.times.get(i).copied().unwrap_or(0)), "close": b.close,
                "rules": rules, "decided": decided,
            })
        })
        .collect();
    json!({ "bars": bars })
}

fn day(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .map(|ts| ts.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The trades with their fill prices and times; an open position has no exit.
fn trades(report: &Report, times: &[i64]) -> Vec<Value> {
    let fill_at = |bar: usize| report.fills.iter().find(|f| f.bar == bar);
    let mut out: Vec<Value> = report
        .trades
        .iter()
        .map(|t| {
            let entry = fill_at(t.entry_bar);
            json!({
                "entry_t": times.get(t.entry_bar), "exit_t": times.get(t.exit_bar),
                "entry": entry.map(|f| f.price), "exit": fill_at(t.exit_bar).map(|f| f.price),
                "qty": entry.map(|f| f.qty), "ret": t.ret, "pl": t.pl, "reason": "sell signal",
            })
        })
        .collect();
    let closed = report.trades.last().map_or(0, |t| t.exit_bar + 1);
    if let Some(open) = report.fills.iter().find(|f| f.bar >= closed && f.qty > 0.0) {
        out.push(json!({
            "entry_t": times.get(open.bar), "exit_t": null, "entry": open.price, "exit": null,
            "qty": open.qty, "ret": 0.0, "reason": "open",
        }));
    }
    out
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let names: Vec<&str> = norsty_strategies::all().iter().map(|e| e.name).collect();
    let Some(entry) = norsty_strategies::find(&args.strategy) else {
        anyhow::bail!("no strategy {} (strategies/: {})", args.strategy, names.join(", "));
    };
    let file = strategies_dir().join("src").join(format!("{}.rs", entry.name));
    let mut symbols: Vec<String> = args.symbols.iter().map(|s| s.to_uppercase()).collect();
    if symbols.is_empty() {
        symbols = entry.symbols.iter().map(|s| (*s).to_owned()).collect();
    }
    anyhow::ensure!(!symbols.is_empty(), "no symbols: give some or list them in its entry");
    let params = norsty_strategies::Params { box_pct: args.box_pct };
    let config = Config::default();
    let mut runs = Vec::new();
    let mut errors = Vec::new();
    for symbol in &symbols {
        let outcome = load(symbol, args.from.as_deref()).and_then(|(data, _)| {
            lab_run(symbol, entry.make(&params).map_err(anyhow::Error::msg)?, &data, &config)
        });
        match outcome {
            Ok(v) => runs.push(v),
            Err(e) => errors.push(json!({ "symbol": symbol, "message": e.to_string() })),
        }
    }
    let params = args.box_pct.map_or_else(|| json!({}), |b| json!({ "box": b }));
    println!(
        "{}",
        json!({
            "file": file,
            "blocks": [{ "title": args.strategy, "params": params, "ranges": {}, "runs": runs }],
            "errors": errors,
        })
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backtest_cmd::load_from;

    #[test]
    fn a_lab_run_on_the_demo_market_through_a_split() {
        let dir = tempfile::tempdir().unwrap();
        let spec = norsty_data::demo::Spec {
            seed: 13,
            start: jiff::civil::date(2023, 1, 3),
            end: jiff::civil::date(2025, 6, 30),
        };
        norsty_data::demo::build(dir.path(), &spec).unwrap();
        let data = load_from(dir.path(), "NVDA", None).unwrap();
        assert_eq!(data.splits.len(), 1, "the demo's 10:1 split");
        let strategy = norsty_strategies::pnf_trend::ENTRY
            .make(&norsty_strategies::Params::default())
            .unwrap();
        let v = lab_run("NVDA", strategy, &data, &Config::default()).unwrap();
        assert_eq!(v["charts"]["price"]["times"].as_array().map(Vec::len), Some(data.bars.len()));
        assert!(
            v["charts"]["pnf"]["panels"][0]["marks"][0]["cols"]
                .as_array()
                .is_some_and(|c| c.len() > 5)
        );
        let price: Chart = serde_json::from_value(v["charts"]["price"].clone()).unwrap();
        assert_eq!(price.panels.len(), 1);
        // The split is no fall on the adjusted P&F chart: every column stays above a tenth of
        // the pre-split price level.
        let lows: Vec<f64> = v["charts"]["pnf"]["panels"][0]["marks"][0]["cols"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|c| c["lo"].as_f64())
            .collect();
        let first = lows[0];
        assert!(lows.iter().all(|l| *l > first / 5.0));
    }
}
