//! How fast P&F runs over a universe (plan P4, idea 8): ten years of daily bars for one
//! symbol, built in one go and bar by bar, plus the chapter-3 to chapter-5 readers.
//! `cargo bench -p norsty_backtest`; multiply by the universe size for a full scan.

use norsty_pnf::patterns::{self, Rules};
use norsty_pnf::{Bar, Live, Method, ScaleKind, Series, build, counts, trendlines};

fn main() {
    divan::main();
}

/// A deterministic random walk of `n` closes.
fn walk(n: usize) -> Vec<f64> {
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut p = 100.0f64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let u = (state >> 11) as f64 / (1u64 << 53) as f64;
            p *= 1.0 + (u - 0.5) * 0.04;
            p
        })
        .collect()
}

const BARS: usize = 2520;

#[divan::bench]
fn build_ten_years() -> usize {
    let closes = walk(BARS);
    let s = Series { close: &closes, high: None, low: None, open: None };
    build(divan::black_box(s), 1.0, 3, Method::Close, ScaleKind::Pct).map_or(0, |c| c.columns.len())
}

#[divan::bench]
fn live_ten_years() -> usize {
    let closes = walk(BARS);
    let Ok(mut live) = Live::new(1.0, 3, Method::Close, ScaleKind::Pct) else { return 0 };
    for &c in &closes {
        live.push(Bar { open: c, high: c, low: c, close: c });
    }
    live.chart().columns.len()
}

#[divan::bench]
fn read_ten_years() -> usize {
    let closes = walk(BARS);
    let s = Series { close: &closes, high: None, low: None, open: None };
    let Ok(chart) = build(s, 1.0, 3, Method::Close, ScaleKind::Pct) else { return 0 };
    let events = patterns::find(&chart, &Rules::default());
    let lines = trendlines::main_lines(&chart, &events);
    let targets = counts::find(&chart, &events);
    events.len() + lines.len() + targets.len()
}

/// Buys on a buy signal, sells on a sell: the least a strategy reads.
struct Follow;

impl norsty_strategy::Strategy for Follow {
    fn name(&self) -> &str {
        "follow"
    }

    fn chart(&self) -> norsty_strategy::ChartSpec {
        norsty_strategy::ChartSpec {
            box_size: 1.0,
            reversal: 3,
            method: Method::Close,
            scale: ScaleKind::Pct,
        }
    }

    fn on_signal(&mut self, ctx: &mut norsty_strategy::Ctx<'_>, event: &patterns::Event) {
        ctx.target(match event.side {
            patterns::Side::Buy => 1.0,
            patterns::Side::Sell => 0.0,
        });
    }
}

/// A strategy driven bar by bar over ten years: what a backtest pays per symbol.
#[divan::bench]
fn drive_ten_years() -> usize {
    let closes = walk(BARS);
    let bars: Vec<Bar> =
        closes.iter().map(|&c| Bar { open: c, high: c, low: c, close: c }).collect();
    norsty_strategy::run(Follow, divan::black_box(&bars)).map_or(0, |d| d.len())
}

/// The fact log of ten years, whole and bar by bar (plan C8).
#[divan::bench]
fn facts_ten_years_whole() -> usize {
    let closes = walk(BARS);
    let s = Series { close: &closes, high: None, low: None, open: None };
    let Ok(chart) = build(s, 1.0, 3, Method::Close, ScaleKind::Pct) else { return 0 };
    norsty_pnf::facts::FactLog::of_chart(&chart, &Rules::default()).all().len()
}

#[divan::bench]
fn facts_ten_years_live() -> usize {
    let closes = walk(BARS);
    let Ok(mut live) =
        norsty_pnf::facts::LiveFacts::new(1.0, 3, Method::Close, ScaleKind::Pct, Rules::default())
    else {
        return 0;
    };
    for &c in &closes {
        live.push(Bar { open: c, high: c, low: c, close: c });
    }
    live.log().all().len()
}
