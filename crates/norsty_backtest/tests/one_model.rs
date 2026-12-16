//! One strategy written apart from the book's optimisation (plan C1): run through the
//! backtest with the book's dealing (1.5% either way, the middle of the signal's bar, whole
//! equity in fractional shares) it makes the trades and returns of `optimise::simulate`'s
//! grid point, so the grid's rule is the chapter's.

use norsty_backtest::optimise::{Dealing, Params, simulate};
use norsty_backtest::{Config, Fees, FillAt, Input, Shares, run};
use norsty_pnf::patterns::{Event, Pattern, Side};
use norsty_pnf::{Bar, Method, ScaleKind, Series};
use norsty_strategy::{ChartSpec, Ctx, Strategy, Trace};
use proptest::prelude::*;

/// The chapter's rule: long on the first basic buy, out on the first basic sell after it;
/// a new trade waits for a buy after the bar that closed the last.
#[derive(Default)]
struct FirstBasic {
    since: Option<usize>,
    closed_at: Option<usize>,
}

const fn basic(p: Pattern) -> bool {
    matches!(p, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
}

impl Strategy for FirstBasic {
    fn name(&self) -> &str {
        "first-basic"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Pct }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        if !basic(event.pattern) {
            return;
        }
        match (self.since, event.side) {
            (Some(since), Side::Sell) if since < ctx.bar => {
                ctx.target(0.0);
                self.since = None;
                self.closed_at = Some(ctx.bar);
            }
            (None, Side::Buy) if self.closed_at.is_none_or(|b| b < ctx.bar) => {
                ctx.target(1.0);
                self.since = Some(ctx.bar);
            }
            (Some(_), Side::Sell | Side::Buy) | (None, Side::Buy | Side::Sell) => {}
        }
    }
}

fn book() -> Config {
    Config {
        cash: 100_000.0,
        slippage_bps: 0.0,
        fill_at: FillAt::SameMid,
        shares: Shares::Fractional,
        fees: Fees::Percent(1.5),
        bars_per_year: 252.0,
        trace: Trace::Off,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_backtest_makes_the_book_simulators_trades(seed in 1u64..100_000) {
        let bars: Vec<Bar> = norsty_sim::market::random_walk(seed, 700, 0.0002, 0.02);
        let close: Vec<f64> = bars.iter().map(|b| b.close).collect();
        let high: Vec<f64> = bars.iter().map(|b| b.high).collect();
        let low: Vec<f64> = bars.iter().map(|b| b.low).collect();
        let series = Series { close: &close, high: Some(&high), low: Some(&low), open: None };
        let params = Params { box_pct: 1.0, method: Method::Close, reversal: 3, stop_pct: None };
        let expected = simulate(series, &params, &Dealing::book()).unwrap();
        let times: Vec<i64> = (0..bars.len() as i64).map(|i| 1_600_000_000 + i * 86_400).collect();
        let report = run(FirstBasic::default(), Input { bars: &bars, times: &times, splits: &[] }, &book()).unwrap();
        prop_assert_eq!(report.trades.len(), expected.len());
        for (got, want) in report.trades.iter().zip(&expected) {
            prop_assert_eq!((got.entry_bar, got.exit_bar), (want.entry_bar, want.exit_bar));
            prop_assert!((got.ret - want.net).abs() < 1e-9, "{:?} {:?}", got, want);
        }
    }
}

/// The comparison above is not empty: a walk makes several trades.
#[test]
fn a_walk_makes_trades_to_compare() {
    let bars: Vec<Bar> = norsty_sim::market::random_walk(7, 700, 0.0002, 0.02);
    let times: Vec<i64> = (0..bars.len() as i64).map(|i| 1_600_000_000 + i * 86_400).collect();
    let report =
        run(FirstBasic::default(), Input { bars: &bars, times: &times, splits: &[] }, &book())
            .unwrap();
    assert!(report.trades.len() >= 3, "{}", report.trades.len());
}
