//! Chapter 4 on synthetic closes (1 x 3 unless named).

use norsty_pnf::patterns::{Rules, Side, find};
use norsty_pnf::trendlines::{
    Confirmation, Line, Stance, Trend, confirmation, internal_lines, main_lines, shakeouts, stance,
};
use norsty_pnf::{Chart, Method, ScaleKind, Series, build};
use proptest::prelude::*;

fn chart(closes: &[f64]) -> Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, 1.0, 3, Method::Close, ScaleKind::Fixed).unwrap()
}

/// Down to 10, up five, back three, again and again: a 45° rise, then a fall through it.
const RISE_THEN_FALL: [f64; 10] = [20.0, 10.0, 15.0, 12.0, 17.0, 14.0, 19.0, 16.0, 20.0, 12.0];

#[test]
fn bullish_support_from_the_low_and_its_break() {
    let c = chart(&RISE_THEN_FALL);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let bull = mains[0];
    // From the box below the low of the O column 20..10, one box up per column.
    assert_eq!((bull.trend, bull.column, bull.level), (Trend::Bull, 0, 9));
    assert_eq!((bull.at(1), bull.at(3), bull.at(7)), (10, 12, 16));
    // Bottoms at 12, 14, 16 sit one box above the line in columns 2, 4, 6: touches.
    assert_eq!(bull.touches, 3);
    // The last O column falls to 12, through the line box 17 at column 8.
    let b = bull.broken.unwrap();
    assert_eq!((b.column, b.level), (8, 17));
    // Then a bearish resistance from the high at 20 above it.
    let bear = mains[1];
    assert_eq!((bear.trend, bear.column, bear.level), (Trend::Bear, 7, 21));
    assert_eq!(bear.drawn, b.bar);
}

#[test]
fn signals_read_against_the_line() {
    let c = chart(&RISE_THEN_FALL);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let buys: Vec<_> = evs.iter().filter(|e| e.side == Side::Buy).collect();
    assert!(buys.iter().all(|e| stance(e, &mains) == Some(Stance::OpenLong)));
    // The double-bottom sell of the last column comes with the break.
    let sell = evs.iter().find(|e| e.side == Side::Sell).unwrap();
    assert_eq!(confirmation(&mains[0], &evs, 2), Some(Confirmation::AtBreak));
    assert!(matches!(stance(sell, &mains), Some(Stance::CloseLong | Stance::OpenShort)));
}

#[test]
fn internal_line_from_a_reaction_low() {
    let c = chart(&RISE_THEN_FALL);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let internals: Vec<Line> = internal_lines(&c, &mains);
    // Reaction lows at 12 (column 2), 14 and 16, each drawn when the next X column starts.
    let starts: Vec<(usize, i64)> =
        internals.iter().filter(|l| l.trend == Trend::Bull).map(|l| (l.column, l.level)).collect();
    assert_eq!(starts, vec![(2, 11), (4, 13), (6, 15)]);
    assert!(internals.iter().all(|l| l.drawn >= mains[0].drawn));
}

#[test]
fn a_shakeout_leaves_the_support_standing() {
    // A rise far above the line, then a double-bottom sell that stays above it, then higher.
    let c = chart(&[20.0, 10.0, 15.0, 12.0, 22.0, 18.0, 25.0, 17.0, 26.0]);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let shake = shakeouts(&evs, &mains);
    assert_eq!(shake.len(), 1);
    assert_eq!(shake[0].side, Side::Sell);
    assert!(mains[0].broken.is_none());
}

proptest! {
    /// A line drawn before bar `n` on the whole chart is drawn the same way on the chart of
    /// the first `n` bars, and broken there exactly when its break was known before `n`.
    #[test]
    fn lines_never_see_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        cut in 0.1f64..0.95,
        reversal in 1i64..4,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        // Every reversal: on 1-box charts a later step back once changed which line was drawn.
        let chart = |closes: &[f64]| {
            let s = Series { close: closes, high: None, low: None, open: None };
            build(s, 1.0, reversal, Method::Close, ScaleKind::Pct).unwrap()
        };
        let full = chart(&closes);
        let prefix = chart(&closes[..n]);
        let rules = Rules::default();
        let key = |l: &Line, n: usize| (l.trend, l.column, l.level, l.drawn, l.broken.filter(|b| b.bar < n).map(|b| (b.column, b.level, b.bar)));
        let known: Vec<_> = main_lines(&full, &find(&full, &rules)).iter().filter(|l| l.drawn < n).map(|l| key(l, n)).collect();
        let seen: Vec<_> = main_lines(&prefix, &find(&prefix, &rules)).iter().map(|l| key(l, n)).collect();
        prop_assert_eq!(seen, known);
    }
}

#[test]
fn parallel_through_the_top_after_the_longest_reaction() {
    use norsty_pnf::trendlines::parallel;
    let c = chart(&RISE_THEN_FALL);
    let mains = main_lines(&c, &find(&c, &Rules::default()));
    // Reactions are all three boxes; the latest of the longest (column 6, 19..16) wins, and
    // the parallel runs above the top of column 7 at 20.
    let p = parallel(&c, &mains[0], 7).unwrap();
    assert_eq!((p.trend, p.column, p.level), (Trend::Bull, 7, 21));
    assert_eq!(p.at(8), 22);
}

#[test]
fn strength_counts_touches_known_by_the_bar() {
    use norsty_pnf::trendlines::strength;
    let c = chart(&RISE_THEN_FALL);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let bull = mains[0];
    let before_break = bull.broken.unwrap().bar - 1;
    let s = strength(&c, &bull, &mains, before_break);
    assert_eq!((s.touches, s.near), (3, 0), "{s:?}");
    // Early on, only the reactions complete by then count.
    let early = strength(&c, &bull, &mains, 3);
    assert!(early.touches < 3, "{early:?}");
}

#[test]
fn reactions_one_box_short_are_near_touches() {
    use norsty_pnf::trendlines::strength;
    // Bottoms at 13, 15, 17: two boxes above a line from 10 (one short of touching it).
    let c = chart(&[20.0, 10.0, 16.0, 13.0, 18.0, 15.0, 20.0, 17.0, 22.0]);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let bull = mains.iter().find(|l| l.trend == Trend::Bull).unwrap();
    let s = strength(&c, bull, &mains, c.columns.last().unwrap().i0);
    assert!(s.near >= 2 && s.touches == 0, "{s:?} {bull:?}");
}

#[test]
fn a_touched_internal_line_outranks_an_untouched_main_one() {
    use norsty_pnf::trendlines::strongest_at;
    // A sharp first leg leaves the main line far below; later reactions keep touching the
    // line from the first reaction low.
    let c = chart(&[30.0, 10.0, 22.0, 18.0, 24.0, 20.0, 26.0, 22.0, 28.0, 24.0, 30.0]);
    let evs = find(&c, &Rules::default());
    let mains = main_lines(&c, &evs);
    let internals = internal_lines(&c, &mains);
    let at = c.columns.last().unwrap().i0;
    let (line, s) = strongest_at(&c, &mains, &internals, at).unwrap();
    assert!(!mains.contains(&line), "the main line won: {line:?} {s:?}");
    assert!(s.touches >= 2, "{s:?}");
}

proptest! {
    /// The strength of a main line at bar `n - 1` on the whole chart is its strength on the
    /// chart of the first `n` bars.
    #[test]
    fn strength_never_sees_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        cut in 0.1f64..0.95,
    ) {
        use norsty_pnf::trendlines::strength;
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let (full, prefix) = (chart(&closes), chart(&closes[..n]));
        let rules = Rules::default();
        let lines_of = |c: &Chart| main_lines(c, &find(c, &rules));
        let (whole, part) = (lines_of(&full), lines_of(&prefix));
        for line in part.iter().filter(|l| l.stands_at(n - 1)) {
            let twin = whole.iter().find(|w| (w.trend, w.column, w.level) == (line.trend, line.column, line.level));
            prop_assert!(twin.is_some());
            let twin = twin.unwrap();
            let (a, b) = (strength(&prefix, line, &part, n - 1), strength(&full, twin, &whole, n - 1));
            prop_assert_eq!((a.touches, a.near), (b.touches, b.near));
        }
    }
}
