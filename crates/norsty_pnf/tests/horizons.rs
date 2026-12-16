//! Several charts of one instrument read at one moment (ch. 6).

use norsty_pnf::horizons::{Drawing, Horizon, shared_targets, trends_at};
use norsty_pnf::patterns::{Rules, find};
use norsty_pnf::trendlines::{main_at, main_lines};
use norsty_pnf::{Method, ScaleKind, Series, build};

const DAY: i64 = 86_400;

fn walk(n: usize, seed: u64) -> Vec<f64> {
    let mut state = seed | 1;
    let mut price = 100.0f64;
    (0..n)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let step = (state >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            price = (price * (1.0 + step * 0.05)).max(1.0);
            price
        })
        .collect()
}

fn drawing(box_size: f64) -> Drawing {
    Drawing { box_size, reversal: 3, method: Method::Close, scale: ScaleKind::Pct }
}

fn horizon(name: &str, closes: &[f64], times: &[i64], box_size: f64) -> Horizon {
    let series = Series { close: closes, high: None, low: None, open: None };
    Horizon::new(name, series, times, drawing(box_size), &Rules::default()).unwrap()
}

/// Each horizon's trend at a moment is the main line standing on its chart of the bars
/// closed by then.
#[test]
fn each_horizon_trends_as_its_own_chart_by_then() {
    let closes = walk(600, 7);
    let times: Vec<i64> = (0..closes.len() as i64).map(|i| i * DAY).collect();
    let horizons =
        [horizon("2% x 3", &closes, &times, 2.0), horizon("1% x 3", &closes, &times, 1.0)];
    let mut seen_a_trend = false;
    for day in (20..closes.len()).step_by(37) {
        let at = times[day];
        for ((name, trend), box_size) in trends_at(&horizons, at).into_iter().zip([2.0, 1.0]) {
            let series = Series { close: &closes[..=day], high: None, low: None, open: None };
            let prefix = build(series, box_size, 3, Method::Close, ScaleKind::Pct).unwrap();
            let lines = main_lines(&prefix, &find(&prefix, &Rules::default()));
            let expected = main_at(&lines, day).map(|line| line.trend);
            assert_eq!(trend, expected, "{name} at day {day}");
            seen_a_trend |= trend.is_some();
        }
    }
    assert!(seen_a_trend);
}

/// An hourly horizon read at a daily close knows its hours up to that close only.
#[test]
fn an_intraday_horizon_knows_its_hours_up_to_the_moment() {
    let hourly = walk(8 * 120, 11);
    let hours: Vec<i64> =
        (0..hourly.len() as i64).map(|i| (i / 8) * DAY + 9 * 3600 + (i % 8) * 3600).collect();
    let fine = horizon("hourly 0.5% x 3", &hourly, &hours, 0.5);
    let close_of_day_40 = 40 * DAY + 16 * 3600;
    let known = fine.as_of_time(close_of_day_40);
    let last_hour = hours.partition_point(|&t| t <= close_of_day_40) - 1;
    assert!(known.iter().all(|k| k.bar <= last_hour));
    assert_eq!(known.len(), fine.log.as_of(last_hour).len());
    assert!(fine.as_of_time(-1).is_empty());
}

/// The same counts on two charts home in on the same targets.
#[test]
fn targets_shared_across_horizons_group_together() {
    let closes = walk(500, 3);
    let times: Vec<i64> = (0..closes.len() as i64).map(|i| i * DAY).collect();
    let horizons = [horizon("a", &closes, &times, 1.0), horizon("b", &closes, &times, 1.0)];
    let at = *times.last().unwrap();
    let groups = shared_targets(&horizons, at, 0.5);
    assert!(!horizons[0].open_counts_at(at).is_empty(), "no open count to share");
    assert!(!groups.is_empty());
    for group in &groups {
        assert!(group.iter().any(|t| t.horizon == "a") && group.iter().any(|t| t.horizon == "b"));
        assert!(group.iter().all(|t| t.side == group[0].side));
    }
}
