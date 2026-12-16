//! The interpreter against an independent reading of the same rules (plan N6): pnf-trend
//! written by hand as a `Strategy` decides as the program does, bar for bar, on random
//! markets.

use norsty_pnf::patterns::{Event, Pattern, Side};
use norsty_pnf::trendlines::Trend;
use norsty_pnf::{Bar, Kind, Method, ScaleKind};
use norsty_strategy::{ChartSpec, Ctx, Strategy, run};
use proptest::prelude::*;

const PNF_TREND: &str = include_str!("golden/pnf-trend.nrs");

/// pnf-trend by hand: long on a basic buy while a bullish 45° line stands, a stop a box
/// under the last O column, 0.5% of equity at risk; out on a basic sell or at the stop.
#[derive(Default)]
struct ByHand {
    position: Option<(f64, usize)>,
    closed_at: Option<usize>,
}

const fn basic(p: Pattern) -> bool {
    matches!(p, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
}

impl Strategy for ByHand {
    fn name(&self) -> &str {
        "by-hand"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Pct }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        if !basic(event.pattern) {
            return;
        }
        match (self.position, event.side) {
            (Some(_), Side::Sell) => {
                ctx.target(0.0);
                self.position = None;
                self.closed_at = Some(ctx.bar);
            }
            (None, Side::Buy)
                if ctx.trend == Some(Trend::Bull) && self.closed_at != Some(ctx.bar) =>
            {
                let Some(o) = ctx.chart.columns.iter().rev().find(|c| c.kind == Kind::O) else {
                    return;
                };
                let stop = ctx.chart.scale.price(o.lo) / 1.01;
                let close = ctx.ohlc.close;
                if stop < close && stop > 0.0 {
                    ctx.target((0.005 / ((close - stop) / close)).min(1.0));
                    self.position = Some((stop, ctx.bar));
                }
            }
            (Some(_), Side::Buy) | (None, Side::Sell) | (None, Side::Buy) => {}
        }
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        if let Some((stop, since)) = self.position
            && since < ctx.bar
            && ctx.ohlc.low <= stop
        {
            ctx.target(0.0);
            self.position = None;
            self.closed_at = Some(ctx.bar);
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn the_program_decides_as_the_rules_by_hand(seed in 1u64..10_000) {
        let bars: Vec<Bar> = norsty_sim::market::random_walk(seed, 600, 0.0003, 0.02);
        let program = run(norsty_dsl::compile(PNF_TREND).unwrap(), &bars).unwrap();
        let by_hand = run(ByHand::default(), &bars).unwrap();
        prop_assert_eq!(program.len(), by_hand.len(), "{:?}\n{:?}", program, by_hand);
        for (a, b) in program.iter().zip(&by_hand) {
            prop_assert_eq!(a.bar, b.bar);
            prop_assert!((a.target - b.target).abs() < 1e-9, "{:?} {:?}", a, b);
        }
    }
}
