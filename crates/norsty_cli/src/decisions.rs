//! The decision journal of a strategy's run: one step per bar at which something happened,
//! read through the MCP tools `run_trace` and `explain_decision` (and later by the auditor
//! and the DSL window, plan R3). Read only: no order is sent.

use norsty_backtest::{Config, Input, run};
use norsty_strategy::{Step, Trace};
use serde_json::{Value, json};

use crate::backtest_cmd::load;

/// The steps of a run with their dates, and the run's trades.
pub fn trace(
    strategy: &str,
    symbol: &str,
    box_pct: Option<f64>,
    from: Option<&str>,
) -> anyhow::Result<(Vec<Value>, Value)> {
    let Some(entry) = norsty_strategies::find(strategy) else {
        anyhow::bail!("no strategy {strategy}");
    };
    let (data, _) = load(&symbol.to_uppercase(), from)?;
    let mut config = Config::default();
    config.trace = Trace::On;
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
        .map(|s: &Step| {
            let mut v = serde_json::to_value(s).unwrap_or(Value::Null);
            v["date"] = json!(date(s.bar));
            v
        })
        .collect();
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
