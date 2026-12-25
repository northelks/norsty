//! The engine without a store: a made-up market of two stocks and a strategy that holds the
//! one that rose more over the last 20 days.

use norsty_backtest::market::{Bar, Market, Stock, View};
use norsty_backtest::portfolio::{Dealing, Strategy, run};
use norsty_market::Tf;
use norsty_proto::strategies::Choice;

const LOOK_BACK: usize = 20;

struct Stronger;

impl Strategy for Stronger {
    fn name(&self) -> &str {
        "stronger"
    }

    fn settings(&self) -> String {
        format!("look_back={LOOK_BACK}")
    }

    fn timeframe(&self) -> Tf {
        Tf::D1
    }

    fn decide(&mut self, now: &View<'_>) -> Option<Vec<Choice>> {
        let rose = |stock| {
            let closes = now.closes(stock, LOOK_BACK)?;
            Some(closes.last()? / closes.first()? - 1.0)
        };
        let (stock, score) = now
            .members()
            .filter_map(|stock| Some((stock, rose(stock)?)))
            .max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(vec![Choice {
            symbol: now.symbol(stock).to_owned(),
            score: Some(score),
            weight: 1.0,
            why: format!("rose {:.1}% in {LOOK_BACK} days", score * 100.0),
        }])
    }
}

/// A stock that grows by `daily` a day and swings around that.
fn stock(symbol: &str, days: u32, daily: f64, swing: f64) -> Stock {
    let close = |day: u32| {
        let day = f64::from(day);
        100.0 * (1.0 + daily).powf(day) * (1.0 + swing * (day / 9.0).sin())
    };
    let bars = (0..days)
        .map(|day| {
            let (open, close) = (close(day.saturating_sub(1)), close(day));
            let (high, low) = (open.max(close), open.min(close));
            Some(Bar { open, high, low, close, volume: 1e6 })
        })
        .collect();
    Stock {
        symbol: symbol.to_owned(),
        bars,
        splits: Vec::new(),
        dividends: Vec::new(),
        member: Vec::new(),
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Midnight in New York of 250 days in a row from 3 January 2022.
    let days: Vec<i64> = (0..250).map(|day| 1_641_186_000 + day * 86_400).collect();
    let stocks = vec![stock("CALM", 250, 0.0004, 0.01), stock("WAVE", 250, 0.0002, 0.08)];
    let market = Market::new(days, stocks)?;
    let run = run(&mut Stronger, &market, &Dealing::default())?;
    println!("{} decisions, {} fills", run.decisions.len(), run.fills.len());
    if let (Some(end), Some(last)) = (run.equity.last(), run.decisions.last()) {
        println!("$100000 became ${end:.0}");
        for choice in &last.choices {
            println!("the last decision: {}, {}", choice.symbol, choice.why);
        }
    }
    Ok(())
}
