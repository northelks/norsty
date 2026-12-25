//! A strategy's test put into the words and figures the agents read. Every number here is
//! counted by code; the agents only say what they make of it.

use std::collections::BTreeMap;

use norsty_agents::functions::draft_finding::StudySummary;
use norsty_agents::functions::find_weakness::{CardGroup, CardSummary};
use norsty_proto::strategies::{Metrics, Run, Tested, Trade};

/// What `study` agents read of one test.
#[derive(Debug, Clone, PartialEq)]
pub struct Study {
    pub summary: StudySummary,
    pub trades: CardSummary,
}

fn line(name: &str, m: &Metrics) -> String {
    format!(
        "{name}: {:+.1}% in all, {:+.1}% a year, volatility {:.1}%, Sharpe {:.2}, deepest fall {:.1}%, {} closed trades of which {:.0}% won, turnover {:.1} times a year",
        m.total_return * 100.0,
        m.cagr * 100.0,
        m.volatility * 100.0,
        m.sharpe,
        m.max_drawdown * 100.0,
        m.trades,
        m.win_rate * 100.0,
        m.turnover,
    )
}

fn grouped(trades: &[Trade], of: impl Fn(&Trade) -> String) -> Vec<CardGroup> {
    let mut groups: BTreeMap<String, Vec<&Trade>> = BTreeMap::new();
    for trade in trades {
        groups.entry(of(trade)).or_default().push(trade);
    }
    groups
        .into_iter()
        .map(|(group, trades)| {
            let n = trades.len() as f64;
            CardGroup {
                group,
                trades: trades.len(),
                mean_return_pct: trades.iter().map(|t| t.ret).sum::<f64>() / n * 100.0,
                hit_rate: trades.iter().filter(|t| t.profit > 0.0).count() as f64 / n,
                profit: trades.iter().map(|t| t.profit).sum(),
            }
        })
        .collect()
}

/// The year a bar of the run fell in; its bars are counted from the market's first.
fn year(run: &Run, bar: usize) -> String {
    bar.checked_sub(run.start)
        .and_then(|i| run.times.get(i))
        .map_or_else(|| "?".to_owned(), |t| norsty_market::time::ny_date(*t).year().to_string())
}

/// How many of the run's days began between two of its bars.
fn days_between(run: &Run, from: usize, to: usize) -> usize {
    let day = |bar: usize| {
        let time = bar.checked_sub(run.start).and_then(|i| run.times.get(i));
        time.map_or(0, |t| run.days.partition_point(|day| day <= t))
    };
    day(to).saturating_sub(day(from))
}

fn held(run: &Run, trade: &Trade) -> String {
    match days_between(run, trade.entry_bar, trade.exit_bar) {
        0 => "held within a day",
        1..=21 => "held up to a month",
        22..=63 => "held one to three months",
        64..=252 => "held three months to a year",
        _ => "held over a year",
    }
    .to_owned()
}

/// The study of `tested`, a strategy on the `group` most traded stocks.
#[must_use]
pub fn of(tested: &Tested, group: usize) -> Study {
    let run = &tested.run;
    let (first, last) = (year(run, run.start), year(run, run.start + run.times.len() - 1));
    let mut groups = grouped(&run.trades, |t| format!("ended in {}", year(run, t.exit_bar)));
    groups.extend(grouped(&run.trades, |t| held(run, t)));
    let name = format!("{} ({})", run.strategy, run.settings);
    Study {
        summary: StudySummary {
            name: name.clone(),
            method: format!(
                "{} of the {group} most traded US stocks, the group chosen anew each month, the stocks that later left the exchange included; decisions after a bar's close, fills at the next bar's open with Alpaca's fees and slippage; {first} to {last}, from {} on held out",
                if run.timeframe == "1d" {
                    "daily bars".to_owned()
                } else {
                    format!("{} bars", run.timeframe)
                },
                norsty_market::HELD_OUT_FROM
            ),
            trials: tested.tries,
            deflated_sharpe: tested.best_beats_luck,
            rows: vec![
                line("the strategy", &run.metrics),
                line("the same group in equal parts", &tested.group.metrics),
            ],
        },
        trades: CardSummary {
            strategy: name,
            run: format!("{group} US stocks, {first} to {last}"),
            groups,
        },
    }
}
