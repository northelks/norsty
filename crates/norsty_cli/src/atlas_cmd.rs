//! `norsty atlas`: the small atlas (plan L7): what followed each chapter-3 pattern and each
//! chapter-5 count over the local universe, by box, reversal and regime (the stance against
//! the main 45° line at the event's bar), before 2023 and on the held-out period apart.
//!
//! Every group of a variant with enough events is a trial in the ledger (`data/trials.jsonl`,
//! family `atlas/events`), so the best group is judged by the deflated Sharpe against all of
//! them. Each variant is a research step in the journal, kept with its provenance (the data
//! version, the commit, the parameters) and not recomputed while those stay the same.
//! Analysis only: nothing here trades.

use std::collections::BTreeMap;
use std::path::Path;

use norsty_backtest::ledger::{self, Trial};
use norsty_backtest::study;
use norsty_pnf::patterns::{self, Rules};
use norsty_pnf::trendlines::{Trend, main_at, main_lines};
use norsty_pnf::{Method, ScaleKind};
use norsty_runtime::journal::{Journal, Provenance};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const HORIZON: usize = 20;
const ROUND_TRIP_BPS: f64 = 10.0;
/// Groups smaller than this are reported but not tried.
const MIN_EVENTS: usize = 30;
/// The variants: box in percent and reversal.
const VARIANTS: [(f64, i64); 6] = [(0.5, 3), (1.0, 3), (2.0, 3), (1.0, 1), (2.0, 1), (1.0, 2)];

#[derive(Debug, clap::Args)]
pub struct Args {
    /// Compute again even when the journal keeps the result.
    #[arg(long)]
    fresh: bool,
}

/// A group's figures in one period.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
struct Figures {
    n: usize,
    mean: f64,
    sd: f64,
    hit_rate: f64,
    mean_adverse: f64,
    /// Net returns, rounded, for the deflated Sharpe (kept before 2023 only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    returns: Vec<f64>,
}

fn figures(outcomes: &[study::Outcome], keep_returns: bool) -> Figures {
    let n = outcomes.len();
    if n == 0 {
        return Figures::default();
    }
    let rets: Vec<f64> = outcomes.iter().map(|o| o.ret).collect();
    let mean = rets.iter().sum::<f64>() / n as f64;
    let sd = if n > 1 {
        (rets.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (n - 1) as f64).sqrt()
    } else {
        0.0
    };
    Figures {
        n,
        mean,
        sd,
        hit_rate: rets.iter().filter(|r| **r > 0.0).count() as f64 / n as f64,
        mean_adverse: outcomes.iter().map(|o| o.adverse).sum::<f64>() / n as f64,
        returns: if keep_returns {
            rets.iter().map(|r| (r * 1e5).round() / 1e5).collect()
        } else {
            Vec::new()
        },
    }
}

/// The newest write under `data/bars` and the number of files: the data's version.
fn data_version(data: &Path) -> String {
    let (mut newest, mut files) = (0u64, 0usize);
    let mut stack = vec![data.join("bars")];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if let Ok(modified) = entry.metadata().and_then(|m| m.modified()) {
                files += 1;
                let secs =
                    modified.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                newest = newest.max(secs);
            }
        }
    }
    format!("bars:{files}:{newest}")
}

pub fn commit() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map_or_else(|| "unknown".to_owned(), |s| s.trim().to_owned())
}

/// One variant over the universe: groups keyed `pattern side regime`, each before 2023 and
/// held out; and the counts by kind in both periods.
fn variant(box_pct: f64, reversal: i64, held_out: i64) -> anyhow::Result<Value> {
    let settings = norsty_core::config::Settings::load();
    let store = norsty_data::Store::open(&settings.data)?;
    let layout = norsty_ingest::layout::Layout::new(&settings.data);
    let mut before: BTreeMap<String, Vec<study::Outcome>> = BTreeMap::new();
    let mut after: BTreeMap<String, Vec<study::Outcome>> = BTreeMap::new();
    let mut counts_before = Vec::new();
    let mut counts_after = Vec::new();
    let mut symbols = 0usize;
    for sym in norsty_ingest::meta::universe(&layout)? {
        let Ok(bars) = store.bars(
            &sym,
            "1d",
            None,
            None,
            None,
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        ) else {
            continue;
        };
        let s = norsty_pnf::Series { close: &bars.c, high: None, low: None, open: None };
        let Ok(chart) = norsty_pnf::build(s, box_pct, reversal, Method::Close, ScaleKind::Pct)
        else {
            continue;
        };
        symbols += 1;
        let events = patterns::find(&chart, &Rules::default());
        let mains = main_lines(&chart, &events);
        for (key, outcomes) in study::events(&events, &bars.c, HORIZON, ROUND_TRIP_BPS) {
            for o in outcomes {
                let regime = match main_at(&mains, o.bar).map(|l| l.trend) {
                    Some(Trend::Bull) => "bull",
                    Some(Trend::Bear) => "bear",
                    None => "none",
                };
                let group = format!("{} {} {regime}", key.pattern, key.side);
                let late = bars.t.get(o.bar).is_some_and(|t| *t >= held_out);
                if late { &mut after } else { &mut before }.entry(group).or_default().push(o);
            }
        }
        for c in norsty_pnf::counts::find(&chart, &events) {
            let Some(active) = c.activated else { continue };
            let late = bars.t.get(active).is_some_and(|t| *t >= held_out);
            if late { counts_after.push(c) } else { counts_before.push(c) }
        }
    }
    let groups: BTreeMap<String, Value> = before
        .keys()
        .chain(after.keys())
        .map(|g| {
            let b = before.get(g).map(|o| figures(o, true)).unwrap_or_default();
            let a = after.get(g).map(|o| figures(o, false)).unwrap_or_default();
            (g.clone(), json!({ "before": b, "held_out": a }))
        })
        .collect();
    Ok(json!({
        "box_pct": box_pct, "reversal": reversal, "symbols": symbols,
        "groups": groups,
        "counts": { "before": study::counts(&counts_before), "held_out": study::counts(&counts_after) },
    }))
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let settings = norsty_core::config::Settings::load();
    let data = settings.data;
    let journal = Journal::open(&crate::run_cmd::journal_path(&data))?;
    let held_out = jiff::civil::date(2023, 1, 1)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)?
        .timestamp()
        .as_second();
    let now = jiff::Timestamp::now();
    let (version, code) = (data_version(&data), commit());
    let mut variants = Vec::new();
    for (box_pct, reversal) in VARIANTS {
        let provenance = Provenance {
            data_version: version.clone(),
            commit: code.clone(),
            params: json!({ "box_pct": box_pct, "reversal": reversal, "horizon": HORIZON, "round_trip_bps": ROUND_TRIP_BPS, "held_out_from": "2023-01-01", "fresh": args.fresh.then_some(now.as_second()) }),
        };
        let step = journal.step("atlas", &provenance, now.as_millisecond(), || {
            variant(box_pct, reversal, held_out).map_err(|e| e.to_string())
        })?;
        eprintln!("box {box_pct}% x {reversal}: {}", if step.cached { "kept" } else { "computed" });
        variants.push((step.result, step.cached));
    }

    // Every group with enough events before 2023 is a trial.
    let mut trials = Vec::new();
    let mut best: Option<(String, Vec<f64>, f64)> = None;
    let mut rows = Vec::new();
    for (v, cached) in &variants {
        let name = format!("box={}% rev={}", v["box_pct"], v["reversal"]);
        let Some(groups) = v["groups"].as_object() else { continue };
        for (group, g) in groups {
            let b: Figures = serde_json::from_value(g["before"].clone())?;
            let a: Figures = serde_json::from_value(g["held_out"].clone())?;
            if b.n < MIN_EVENTS {
                continue;
            }
            let sharpe = if b.sd > 0.0 { b.mean / b.sd } else { 0.0 };
            // A kept variant's trials are in the ledger from the run that computed it.
            if !*cached {
                trials.push(Trial {
                    family: "atlas/events".into(),
                    symbol: "universe".into(),
                    params: format!("{name} {group}"),
                    at: now.as_second(),
                    bars: b.n,
                    sharpe,
                    total_return: b.mean,
                    trades: b.n,
                    world: "history".into(),
                    lineage: None,
                    identity: None,
                    near: None,
                });
            }
            if best.as_ref().is_none_or(|(_, _, s)| sharpe > *s) {
                best = Some((format!("{name} {group}"), b.returns.clone(), sharpe));
            }
            rows.push(json!({
                "variant": name, "group": group,
                "before": { "n": b.n, "mean": b.mean, "hit_rate": b.hit_rate, "mean_adverse": b.mean_adverse },
                "held_out": { "n": a.n, "mean": a.mean, "hit_rate": a.hit_rate },
                "holds": b.mean > 0.0 && a.n >= MIN_EVENTS && a.mean > 0.0,
            }));
        }
    }
    let ledger_path = data.join("trials.jsonl");
    ledger::append(&ledger_path, &trials)?;
    let family: Vec<f64> = ledger::family(&ledger::load(&ledger_path)?, "atlas/events")
        .iter()
        .map(|t| t.sharpe)
        .collect();
    let deflated =
        best.as_ref().and_then(|(_, returns, _)| ledger::deflated_sharpe(returns, &family));
    let report = json!({
        "horizon_bars": HORIZON, "round_trip_bps": ROUND_TRIP_BPS, "held_out_from": "2023-01-01",
        "data_version": version, "commit": code,
        "trials_now": trials.len(), "trials_in_family": family.len(),
        "best_before": best.as_ref().map(|(g, _, s)| json!({ "group": g, "sharpe_per_event": s })),
        "best_deflated_sharpe": deflated,
        "rows": rows,
        "counts": variants.iter().map(|(v, _)| json!({ "box_pct": v["box_pct"], "reversal": v["reversal"], "counts": v["counts"] })).collect::<Vec<_>>(),
    });
    let out = data.join("lab/atlas.json");
    std::fs::write(&out, serde_json::to_string_pretty(&report)?)?;
    println!(
        "{}",
        json!({ "report": out, "trials_added": trials.len(), "family": family.len(), "best": report["best_before"], "deflated": deflated })
    );
    Ok(())
}
