//! `norsty optimise`: the book's chapter-8 optimisation over the universe (plan B7). For each
//! of the top symbols the grid (0.5% to 5% by 0.1%, close and high/low, 3-box) runs on the
//! bars before the held-out period with the chapter's dealing (1.5% each way at mid-bar),
//! for the chosen entry. Every grid point of every symbol is a trial: the best is judged by
//! the deflated Sharpe against all of them, and the chosen parameters are then run on the
//! held-out bars beside the grid's average there. Analysis only: nothing here trades.
//! `--record` appends the trials to the store's ledger (family `book/optimise/<entry>`).

use norsty_backtest::ledger::{self, Trial};
use norsty_backtest::optimise::{Dealing, Entry, Grid, Params, Trade, simulate};
use norsty_backtest::stats;
use norsty_pnf::{Method, Series};
use serde_json::json;

#[derive(Debug, clap::Args)]
pub struct Args {
    /// The symbols: the top of the universe by dollar volume.
    #[arg(long, default_value_t = 100)]
    top: usize,
    /// basic (any double, triple or multiple top), triple or catapult.
    #[arg(long, default_value = "basic")]
    entry: String,
    /// Append every trial to the store's ledger.
    #[arg(long)]
    record: bool,
}

/// The held-out period starts here (as the gates': `norsty_programs::gates::HELD_OUT_FROM`).
const HELD_OUT: &str = "2024-01-01";
/// Grid points with fewer closed trades are tries but not candidates.
const MIN_TRADES: usize = 10;

fn entry_of(name: &str) -> anyhow::Result<Entry> {
    match name {
        "basic" => Ok(Entry::Basic),
        "triple" => Ok(Entry::Triple),
        "catapult" => Ok(Entry::Catapult),
        other => anyhow::bail!("no entry {other}: basic, triple or catapult"),
    }
}

/// Compounded return of closed trades, a fraction.
fn compounded(trades: &[Trade]) -> f64 {
    trades.iter().map(|t| 1.0 + t.net).product::<f64>() - 1.0
}

/// One symbol's bars split at the held-out date: (before, after).
struct Split {
    symbol: String,
    before: (Vec<f64>, Vec<f64>, Vec<f64>),
    after: (Vec<f64>, Vec<f64>, Vec<f64>),
}

fn series(cols: &(Vec<f64>, Vec<f64>, Vec<f64>)) -> Series<'_> {
    Series { close: &cols.0, high: Some(&cols.1), low: Some(&cols.2), open: None }
}

fn method_name(m: Method) -> &'static str {
    match m {
        Method::Close => "close",
        Method::HighLow | Method::LowHigh | Method::Ohlc => "hl",
    }
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let entry = entry_of(&args.entry)?;
    let data = norsty_core::config::Settings::load().data;
    let store = norsty_data::Store::open(&data)?;
    let held_out_t = norsty_programs::gates::day(norsty_programs::gates::HELD_OUT_FROM);
    let mut splits = Vec::new();
    for symbol in norsty_api::shapes::universe(&data)?.into_iter().take(args.top) {
        let Ok(bars) = store.bars(
            &symbol,
            "1d",
            None,
            None,
            None,
            norsty_data::SessionSel::Rth,
            norsty_data::Adjust::Split,
        ) else {
            continue;
        };
        let cut = bars.t.partition_point(|t| *t < held_out_t);
        if cut < 500 || bars.c.len() - cut < 60 {
            continue;
        }
        let part = |r: std::ops::Range<usize>| {
            (bars.c[r.clone()].to_vec(), bars.h[r.clone()].to_vec(), bars.l[r].to_vec())
        };
        splits.push(Split { symbol, before: part(0..cut), after: part(cut..bars.c.len()) });
    }
    anyhow::ensure!(!splits.is_empty(), "no symbol with enough daily bars before {HELD_OUT}");
    let grid = Grid::book();
    let dealing = Dealing { entry, ..Dealing::book() };
    let points = grid.points();
    let now = jiff::Timestamp::now().as_second();
    let mut trials: Vec<Trial> = Vec::new();
    // (symbol, params, trade returns before, profit before)
    let mut best_by_symbol: Vec<(String, Params, Vec<f64>, f64)> = Vec::new();
    let mut held_out_rows = Vec::new();
    for s in &splits {
        let mut best: Option<(Params, Vec<f64>, f64)> = None;
        let mut held_out_all = Vec::new();
        for params in &points {
            let trades = simulate(series(&s.before), params, &dealing)?;
            let nets: Vec<f64> = trades.iter().map(|t| t.net).collect();
            let profit = compounded(&trades);
            trials.push(Trial {
                family: format!("book/optimise/{}", args.entry),
                symbol: s.symbol.clone(),
                params: format!("box={} method={}", params.box_pct, method_name(params.method)),
                at: now,
                bars: s.before.0.len(),
                sharpe: stats::sharpe(&nets),
                total_return: profit,
                trades: trades.len(),
                world: "history".to_owned(),
                lineage: None,
                identity: None,
                near: None,
            });
            if trades.len() >= MIN_TRADES && best.as_ref().is_none_or(|b| profit > b.2) {
                best = Some((*params, nets, profit));
            }
            held_out_all.push(compounded(&simulate(series(&s.after), params, &dealing)?));
        }
        let Some((params, nets, profit)) = best else { continue };
        let chosen = compounded(&simulate(series(&s.after), &params, &dealing)?);
        let grid_mean = held_out_all.iter().sum::<f64>() / held_out_all.len().max(1) as f64;
        held_out_rows.push((chosen, grid_mean));
        best_by_symbol.push((s.symbol.clone(), params, nets, profit));
    }
    // The best is chosen among grid points with at least MIN_TRADES trades, so luck is
    // measured among the same: a point of two trades has a per-trade Sharpe of noise.
    let sharpes: Vec<f64> =
        trials.iter().filter(|t| t.trades >= MIN_TRADES).map(|t| t.sharpe).collect();
    let overall = best_by_symbol
        .iter()
        .filter(|b| b.2.len() >= MIN_TRADES)
        .max_by(|a, b| stats::sharpe(&a.2).total_cmp(&stats::sharpe(&b.2)));
    let beats_luck = best_by_symbol
        .iter()
        .filter(|b| stats::deflated_sharpe(&b.2, &sharpes).is_some_and(|d| d >= 0.95))
        .count();
    let n = held_out_rows.len().max(1) as f64;
    let chosen_mean = held_out_rows.iter().map(|r| r.0).sum::<f64>() / n;
    let grid_mean = held_out_rows.iter().map(|r| r.1).sum::<f64>() / n;
    let chosen_better = held_out_rows.iter().filter(|r| r.0 > r.1).count();
    if args.record {
        ledger::append(&data.join("trials.jsonl"), &trials)?;
    }
    let report = json!({
        "entry": args.entry,
        "symbols": best_by_symbol.len(),
        "grid_points": points.len(),
        "trials": trials.len(),
        "before": HELD_OUT,
        "best": overall.map(|b| json!({
            "symbol": b.0, "box_pct": b.1.box_pct, "method": method_name(b.1.method),
            "trades": b.2.len(), "profit": b.3, "sharpe_per_trade": stats::sharpe(&b.2),
            "deflated_sharpe": stats::deflated_sharpe(&b.2, &sharpes),
        })),
        "trials_with_enough_trades": sharpes.len(),
        "luck_sharpe": stats::expected_max_sharpe(&sharpes),
        "symbols_whose_best_beats_luck": beats_luck,
        "held_out": {
            "chosen_mean_profit": chosen_mean,
            "grid_mean_profit": grid_mean,
            "symbols_where_chosen_beat_grid": chosen_better,
        },
        "recorded": args.record,
    });
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
