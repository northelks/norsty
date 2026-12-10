//! `norsty backtest SYMBOL`: runs the first strategy (`strategies/pnf_trend`) over the
//! local store's daily bars as traded, with splits applied as they became known and Alpaca's
//! fees. With `--grid` it tries the chapter-8 boxes, writes every try to the trial ledger
//! (`data/trials.jsonl`) and judges the best with the deflated Sharpe. No order is sent.

use norsty_backtest::ledger::{self, Trial};
use norsty_backtest::{Config, Input, Report, run};
use norsty_pnf::Bar;
use norsty_pnf::adjust::Split;
use norsty_strategies::pnf_trend;

#[derive(Debug, clap::Args)]
pub struct Args {
    symbol: String,
    /// The box in percent.
    #[arg(long = "box", default_value_t = 1.0)]
    box_pct: f64,
    /// Try boxes 0.5..5.0 by 0.25 and record each try in the ledger.
    #[arg(long)]
    grid: bool,
    /// Bars from this day (YYYY-MM-DD) on.
    #[arg(long)]
    from: Option<String>,
    /// Also run it on a fresh emulated Alpaca account (a temporary ledger) and compare.
    #[arg(long)]
    emu: bool,
    #[arg(long)]
    json: bool,
}

/// The strategy on a fresh emulated account: (final equity, orders filled, orders refused).
fn on_emulator(symbol: &str, box_pct: f64, data: &Loaded) -> anyhow::Result<(f64, usize, usize)> {
    use norsty_backtest::emu::{self, Venue};
    let dir = tempfile::tempdir()?;
    let first = data.times.first().copied().unwrap_or(0);
    let clock = norsty_core::clock::SimClock::at(first);
    let ledger = norsty_emu::Ledger::open(
        &dir.path().join("events.db"),
        std::sync::Arc::new(clock.clone()),
    )?;
    let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    let actions = std::sync::Arc::new(emu::SplitActions::new(symbol, input));
    let mut emulator = norsty_emu::emulator::Emulator::new(ledger, dir.path(), actions);
    let venue = Venue { emulator: &mut emulator, clock: &clock, venue: "alpaca_live_emu", symbol };
    let strategy = pnf_trend::ENTRY
        .make(&norsty_strategies::Params { box_pct: Some(box_pct) })
        .map_err(anyhow::Error::msg)?;
    let report = emu::run(strategy, input, venue, norsty_backtest::Shares::Whole)?;
    let filled = report.sent.iter().filter(|s| s.outcome.is_ok()).count();
    let last = report.equity.last().copied().unwrap_or(0.0);
    Ok((last, filled, report.sent.len() - filled))
}

/// The bars as traded, their times and the splits as bar indices.
pub struct Loaded {
    pub bars: Vec<Bar>,
    pub times: Vec<i64>,
    pub splits: Vec<Split>,
}

pub fn load(symbol: &str, from: Option<&str>) -> anyhow::Result<(Loaded, std::path::PathBuf)> {
    let settings = norsty_core::config::Settings::load();
    Ok((load_from(&settings.data, symbol, from)?, settings.data))
}

/// The bars of `symbol` from the store at `root`.
pub fn load_from(
    root: &std::path::Path,
    symbol: &str,
    from: Option<&str>,
) -> anyhow::Result<Loaded> {
    let store = norsty_data::Store::open(root)?;
    let raw = store.bars(
        symbol,
        "1d",
        from,
        None,
        None,
        norsty_data::SessionSel::Rth,
        norsty_data::Adjust::Raw,
    )?;
    anyhow::ensure!(!raw.c.is_empty(), "no daily bars of {symbol} in {}", root.display());
    let bars: Vec<Bar> = (0..raw.c.len())
        .map(|i| Bar { open: raw.o[i], high: raw.h[i], low: raw.l[i], close: raw.c[i] })
        .collect();
    let dates: Vec<jiff::civil::Date> = raw
        .t
        .iter()
        .map(|t| {
            Ok(jiff::Timestamp::from_second(*t)?.to_zoned_datetime(jiff::tz::TimeZone::UTC).date())
        })
        .collect::<Result<_, jiff::Error>>()?;
    let splits = store
        .splits(symbol)?
        .into_iter()
        .filter_map(|(day, ratio)| {
            let bar = dates.iter().position(|d| *d >= day)?;
            (bar > 0).then_some(Split { bar, ratio })
        })
        .collect();
    Ok(Loaded { bars, times: raw.t, splits })
}

fn trial(symbol: &str, box_pct: f64, report: &Report, config: &Config, at: i64) -> Trial {
    Trial {
        family: "pnf_trend/box".to_owned(),
        symbol: symbol.to_owned(),
        params: format!("box={box_pct}"),
        at,
        bars: report.equity.len(),
        sharpe: ledger::sharpe(&ledger::returns(report, config.cash)),
        total_return: report.metrics.total_return,
        trades: report.metrics.trades,
        world: "history".to_owned(),
        lineage: None,
    }
}

pub fn run_cmd(args: &Args) -> anyhow::Result<()> {
    let symbol = args.symbol.to_uppercase();
    let (data, root) = load(&symbol, args.from.as_deref())?;
    let input = Input { bars: &data.bars, times: &data.times, splits: &data.splits };
    let config = Config::default();
    let now = jiff::Timestamp::now().as_second();
    let boxes: Vec<f64> = if args.grid {
        (0..=18).map(|i| 0.5 + f64::from(i) * 0.25).collect()
    } else {
        vec![args.box_pct]
    };
    let mut runs = Vec::with_capacity(boxes.len());
    for &box_pct in &boxes {
        let strategy = pnf_trend::ENTRY
            .make(&norsty_strategies::Params { box_pct: Some(box_pct) })
            .map_err(anyhow::Error::msg)?;
        let report = run(strategy, input, &config)?;
        runs.push((box_pct, report));
    }
    let trials: Vec<Trial> =
        runs.iter().map(|(b, r)| trial(&symbol, *b, r, &config, now)).collect();
    let mut deflated = None;
    if args.grid {
        let path = root.join("trials.jsonl");
        ledger::append(&path, &trials)?;
        let family: Vec<f64> = ledger::load(&path)?
            .iter()
            .filter(|t| t.family == "pnf_trend/box" && t.symbol == symbol)
            .map(|t| t.sharpe)
            .collect();
        if let Some((_, best)) = runs.iter().max_by(|a, b| {
            ledger::sharpe(&ledger::returns(&a.1, config.cash))
                .total_cmp(&ledger::sharpe(&ledger::returns(&b.1, config.cash)))
        }) {
            deflated = ledger::deflated_sharpe(&ledger::returns(best, config.cash), &family);
        }
    }
    if args.json {
        let out: Vec<_> = runs
            .iter()
            .map(|(b, r)| serde_json::json!({ "box": b, "metrics": r.metrics, "fills": r.fills.len() }))
            .collect();
        println!(
            "{}",
            serde_json::json!({ "symbol": symbol, "runs": out, "deflated_sharpe": deflated })
        );
        return Ok(());
    }
    println!(
        "{symbol}: pnf_trend, {} bars, {} splits, next-open fills, Alpaca fees",
        data.bars.len(),
        data.splits.len()
    );
    println!(
        "{:>6} {:>9} {:>8} {:>8} {:>7} {:>6} {:>8}",
        "box", "return", "cagr", "maxdd", "sharpe", "trades", "fees"
    );
    for (b, r) in &runs {
        let m = r.metrics;
        println!(
            "{b:>6.2} {:>8.1}% {:>7.1}% {:>7.1}% {:>7.2} {:>6} {:>8.2}",
            m.total_return * 100.0,
            m.cagr * 100.0,
            m.max_drawdown * 100.0,
            m.sharpe,
            m.trades,
            m.fees
        );
    }
    if let Some(d) = deflated {
        println!("deflated Sharpe of the best box against every try in the ledger: {d:.3}");
    }
    if args.emu {
        let (equity, filled, refused) = on_emulator(&symbol, args.box_pct, &data)?;
        let backtest = runs.first().and_then(|(_, r)| r.equity.last().copied()).unwrap_or(0.0);
        println!(
            "emulated Alpaca account (box {}): equity {equity:.2} against the backtest's {backtest:.2}, {filled} orders filled, {refused} refused",
            args.box_pct
        );
    }
    Ok(())
}
