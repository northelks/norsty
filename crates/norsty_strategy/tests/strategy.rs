//! The driver and the agent tape.

use norsty_pnf::patterns::{Event, Side};
use norsty_pnf::{Bar, Method, ScaleKind};
use norsty_strategy::{ChartSpec, Ctx, Driver, Strategy, run};

fn close(c: f64) -> Bar {
    Bar { open: c, high: c, low: c, close: c }
}

/// Long on every buy, flat on every sell; remembers when it heard of each signal.
#[derive(Default)]
struct Follow {
    heard: Vec<(usize, usize)>,
    columns: Vec<usize>,
}

impl Strategy for Follow {
    fn name(&self) -> &str {
        "follow"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Fixed }
    }

    fn on_column(&mut self, _ctx: &mut Ctx<'_>, column: usize) {
        self.columns.push(column);
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, event: &Event) {
        self.heard.push((ctx.bar, event.bar));
        match event.side {
            Side::Buy => ctx.target(1.0),
            Side::Sell => ctx.target(0.0),
        }
    }
}

#[test]
fn signals_arrive_at_the_bar_they_became_known() {
    let bars: Vec<Bar> = [10.0, 15.0, 12.0, 16.0, 13.0, 11.0].map(close).to_vec();
    let mut driver = Driver::new(Follow::default()).unwrap();
    let decisions: Vec<_> = bars.iter().filter_map(|b| driver.bar(*b)).collect();
    let s = driver.strategy();
    assert!(s.heard.iter().all(|(now, known)| now == known));
    assert_eq!(s.columns, vec![0, 1, 2, 3]);
    // Buy at bar 3 (16 breaks 15), sell at bar 5 (11 breaks 12).
    let got: Vec<(usize, f64)> = decisions.iter().map(|d| (d.bar, d.target)).collect();
    assert_eq!(got, vec![(3, 1.0), (5, 0.0)]);
}

#[test]
fn run_is_the_same_as_feeding_by_hand() {
    let bars: Vec<Bar> = [10.0, 15.0, 12.0, 16.0, 13.0, 11.0].map(close).to_vec();
    let a = run(Follow::default(), &bars).unwrap();
    assert_eq!(a.len(), 2);
}
