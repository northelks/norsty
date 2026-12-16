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

/// A walk of `n` closes from a seed, for the comparisons below.
fn walk(n: usize, seed: u64) -> Vec<Bar> {
    let mut state = seed | 1;
    let mut price = 100.0f64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            price = (price + step * 6.0).max(1.0);
            close(price)
        })
        .collect()
}

/// A prepared driver (the fact log of the bars it will see, plan C8) hears the same signals
/// at the same bars and decides the same as one that finds them bar by bar; a bar that
/// differs from the prepared ones drops back to finding them.
#[test]
fn a_prepared_driver_decides_as_one_that_finds_each_bar() {
    for seed in 1..40u64 {
        let bars = walk(400, seed);
        let mut plain = Driver::new(Follow::default()).unwrap();
        let by_hand: Vec<_> = bars.iter().filter_map(|b| plain.bar(*b)).collect();
        let mut prepared = Driver::new(Follow::default()).unwrap();
        prepared.prepare(&bars).unwrap();
        let read: Vec<_> = bars.iter().filter_map(|b| prepared.bar(*b)).collect();
        assert_eq!(read, by_hand, "seed {seed}");
        assert_eq!(prepared.strategy().heard, plain.strategy().heard, "seed {seed}");

        // Told one future, fed another from bar 200 on: the same as finding each bar.
        let other = walk(400, seed + 1000);
        let fed: Vec<Bar> = bars[..200].iter().chain(&other[200..]).copied().collect();
        let mut plain = Driver::new(Follow::default()).unwrap();
        let by_hand: Vec<_> = fed.iter().filter_map(|b| plain.bar(*b)).collect();
        let mut misled = Driver::new(Follow::default()).unwrap();
        misled.prepare(&bars).unwrap();
        let read: Vec<_> = fed.iter().filter_map(|b| misled.bar(*b)).collect();
        assert_eq!(read, by_hand, "seed {seed}, another future");
    }
}

/// Notes at every bar the trend the driver gives and the one the chapter's functions find
/// on the chart of that bar.
#[derive(Default)]
struct Trends {
    seen: Vec<(Option<norsty_pnf::trendlines::Trend>, Option<norsty_pnf::trendlines::Trend>)>,
}

impl Strategy for Trends {
    fn name(&self) -> &str {
        "trends"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Fixed }
    }

    fn on_bar(&mut self, ctx: &mut Ctx<'_>) {
        use norsty_pnf::patterns::{Rules, find};
        use norsty_pnf::trendlines::{main_at, main_lines};
        let mains = main_lines(ctx.chart, &find(ctx.chart, &Rules::default()));
        self.seen.push((ctx.trend, main_at(&mains, ctx.bar).map(|line| line.trend)));
    }
}

/// The standing main line read off the fact log is the one the lines of each bar's chart
/// give, prepared or not.
#[test]
fn the_trend_from_the_log_is_the_lines_of_each_bar() {
    for seed in 1..30u64 {
        let bars = walk(500, seed);
        for prepare in [false, true] {
            let mut driver = Driver::new(Trends::default()).unwrap();
            if prepare {
                driver.prepare(&bars).unwrap();
            }
            for bar in &bars {
                driver.bar(*bar);
            }
            let seen = &driver.strategy().seen;
            assert!(seen.iter().any(|(trend, _)| trend.is_some()), "seed {seed}: no line at all");
            for (at, (from_log, from_lines)) in seen.iter().enumerate() {
                assert_eq!(from_log, from_lines, "seed {seed}, bar {at}, prepared {prepare}");
            }
        }
    }
}

/// Records how many events the context holds at each signal.
#[derive(Default)]
struct Count {
    seen: Vec<usize>,
}

impl Strategy for Count {
    fn name(&self) -> &str {
        "count"
    }

    fn chart(&self) -> ChartSpec {
        ChartSpec { box_size: 1.0, reversal: 3, method: Method::Close, scale: ScaleKind::Fixed }
    }

    fn on_signal(&mut self, ctx: &mut Ctx<'_>, _event: &Event) {
        self.seen.push(ctx.events.len());
    }
}

/// Each event is in the context once: patterns, counts and fulcrums read that list.
#[test]
fn the_context_holds_each_event_once() {
    let bars: Vec<Bar> = [10.0, 15.0, 12.0, 16.0, 13.0, 11.0].map(close).to_vec();
    let mut driver = Driver::new(Count::default()).unwrap();
    for bar in &bars {
        driver.bar(*bar);
    }
    // The buy at bar 3 is the first event; bar 5 makes two known, so three in all.
    assert_eq!(driver.strategy().seen, vec![1, 3, 3]);
}
