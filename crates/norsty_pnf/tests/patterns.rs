//! Chapter 3 on synthetic closes shaped like the book's figures (1 x 3 unless named).

use norsty_pnf::patterns::{Context, Event, Pattern, Rules, Side, Triangle, find};
use norsty_pnf::{Method, ScaleKind, Series, build};
use proptest::prelude::*;

fn events(closes: &[f64], reversal: i64) -> Vec<Event> {
    let s = Series { close: closes, high: None, low: None, open: None };
    let chart = build(s, 1.0, reversal, Method::Close, ScaleKind::Fixed).unwrap();
    find(&chart, &Rules::default())
}

fn named(evs: &[Event], pattern: fn(&Pattern) -> bool) -> Vec<Event> {
    evs.iter().copied().filter(|e| pattern(&e.pattern)).collect()
}

#[test]
fn continuation_double_top() {
    // X 10-15, O 12-14, X 13-16: the X breaks the previous X at 16.
    let evs = events(&[10.0, 15.0, 12.0, 16.0], 3);
    assert_eq!(evs.len(), 1);
    let e = evs[0];
    assert_eq!(
        (e.pattern, e.side, e.column, e.level, e.bar),
        (Pattern::Double, Side::Buy, 2, 16, 3)
    );
    assert_eq!(e.context, Some(Context::First));
    assert_eq!(e.resistance_left, None);
}

#[test]
fn double_bottom_mirrors_the_top() {
    let evs = events(&[20.0, 15.0, 18.0, 14.0], 3);
    let e = evs[0];
    assert_eq!((e.pattern, e.side, e.level), (Pattern::Double, Side::Sell, 14));
}

#[test]
fn triple_and_multiple_tops() {
    let triple = events(&[10.0, 15.0, 12.0, 15.0, 12.0, 16.0], 3);
    assert_eq!(triple.last().map(|e| e.pattern), Some(Pattern::Triple));
    let multiple = events(&[10.0, 15.0, 12.0, 15.0, 12.0, 15.0, 12.0, 16.0], 3);
    assert_eq!(multiple.last().map(|e| e.pattern), Some(Pattern::Multiple { tops: 3 }));
}

#[test]
fn upside_triangle_before_the_breakout() {
    // Flat tops at 20, bottoms rising 10, 12, 14, then a break to 21.
    let evs = events(&[5.0, 20.0, 10.0, 20.0, 12.0, 20.0, 14.0, 21.0], 3);
    let last = evs.last().unwrap();
    assert_eq!(last.pattern, Pattern::Multiple { tops: 3 });
    assert_eq!(last.triangle, Some(Triangle::Upside));
}

#[test]
fn catapult_after_a_triple_top_and_a_pullback() {
    // Triple top at 15, breakout to 17 (two boxes), pullback to 14 (into the pattern, above
    // the last bottom at 12), then a break above 17.
    let evs = events(&[10.0, 15.0, 12.0, 15.0, 12.0, 17.0, 14.0, 18.0], 3);
    let cat = named(&evs, |p| matches!(p, Pattern::Catapult));
    assert_eq!(cat.len(), 1);
    assert_eq!((cat[0].side, cat[0].column, cat[0].level, cat[0].bar), (Side::Buy, 6, 18, 7));
}

#[test]
fn no_catapult_when_the_pullback_gives_a_sell() {
    // The pullback goes to 11, below the bottom at 12: an opposite signal, so a trap instead.
    let evs = events(&[10.0, 15.0, 12.0, 15.0, 12.0, 17.0, 11.0, 18.0], 3);
    assert!(named(&evs, |p| matches!(p, Pattern::Catapult)).is_empty());
    assert_eq!(named(&evs, |p| matches!(p, Pattern::Trap)).len(), 1);
}

#[test]
fn bull_trap_then_broadening() {
    // Triple-top buy at 16, reversed by a sell below 12, reversed again by a buy above 16.
    let evs = events(&[10.0, 15.0, 12.0, 15.0, 12.0, 16.0, 11.0, 17.0], 3);
    let trap = named(&evs, |p| matches!(p, Pattern::Trap));
    assert_eq!((trap[0].side, trap[0].level), (Side::Sell, 11));
    let broad = named(&evs, |p| matches!(p, Pattern::Broadening));
    assert_eq!((broad[0].side, broad[0].level), (Side::Buy, 17));
}

#[test]
fn bearish_pattern_reversed() {
    // Lower highs 20, 19, 18 and lower lows 15, 14, 13, broken by an X above 18.
    let evs = events(&[10.0, 20.0, 15.0, 19.0, 14.0, 18.0, 13.0, 19.0], 3);
    let rev = named(&evs, |p| matches!(p, Pattern::PatternReversed { .. }));
    assert_eq!(rev.len(), 1);
    assert_eq!(rev[0].side, Side::Buy);
    assert_eq!(rev[0].pattern, Pattern::PatternReversed { columns: 6 });
    // The buy is a reversal of the sells inside the run.
    let buy = evs.iter().find(|e| e.side == Side::Buy && e.pattern == Pattern::Double).unwrap();
    assert_eq!(buy.context, Some(Context::Reversal));
}

#[test]
fn high_pole_at_half_of_the_column() {
    // X 13-20 clears the top at 15 by five boxes; the O back passes half of its eight boxes
    // at 16.
    let evs = events(&[10.0, 15.0, 12.0, 20.0, 16.0], 3);
    let pole = named(&evs, |p| matches!(p, Pattern::Pole { .. }));
    assert_eq!(pole.len(), 1);
    assert_eq!(pole[0].side, Side::Sell);
    assert_eq!(pole[0].level, 16);
    assert_eq!(pole[0].pattern, Pattern::Pole { boxes: 5, opposing: false });
    // Not yet at 17: half of eight boxes is four.
    assert!(
        named(&events(&[10.0, 15.0, 12.0, 20.0, 17.0], 3), |p| matches!(p, Pattern::Pole { .. }))
            .is_empty()
    );
}

#[test]
fn ten_x_pole_is_made_at_the_fifth_o() {
    // O down to 10, then X 11-20: ten boxes, five beyond the top at 15; the fifth O is at 15.
    let evs = events(&[10.0, 15.0, 10.0, 20.0, 15.0], 3);
    let pole = named(&evs, |p| matches!(p, Pattern::Pole { .. }));
    assert_eq!(pole.first().map(|e| e.level), Some(15));
}

#[test]
fn one_box_semi_catapult_after_congestion() {
    // A 1-box chart that swings between 11 and 13 for a while, then breaks to 14.
    let evs = events(&[10.0, 13.0, 11.0, 13.0, 11.0, 13.0, 11.0, 14.0], 1);
    let semi = named(&evs, |p| matches!(p, Pattern::SemiCatapult { .. }));
    let last = semi.last().unwrap();
    assert_eq!((last.side, last.level), (Side::Buy, 14));
    assert!(matches!(last.pattern, Pattern::SemiCatapult { width } if width >= 3));
}

proptest! {
    /// Time-honest: the events of the chart of the first `n` bars are exactly the events of
    /// the whole chart known before bar `n`.
    #[test]
    fn events_never_see_later_bars(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..250),
        rev in 1i64..4,
        cut in 0.1f64..0.95,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = ((closes.len() as f64) * cut) as usize;
        let full = events(&closes, rev);
        let prefix = events(&closes[..n.max(1)], rev);
        let known: Vec<Event> = full.into_iter().filter(|e| e.bar < n.max(1)).collect();
        prop_assert_eq!(prefix, known);
    }

    /// Fulcrums, their control and congestions too: what the first `n` bars show is what the
    /// whole chart had shown by then, a later confirmation or failure cut off.
    #[test]
    fn fulcrums_never_see_later_bars(
        steps in proptest::collection::vec(-3.0f64..3.0, 5..300),
        cut in 0.1f64..0.95,
    ) {
        use norsty_pnf::patterns::fulcrums;
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let read = |closes: &[f64]| {
            let s = Series { close: closes, high: None, low: None, open: None };
            let chart = build(s, 1.0, 1, Method::Close, ScaleKind::Fixed).unwrap();
            let evs = find(&chart, &Rules::default());
            fulcrums(&chart, &evs)
        };
        let cut_at = |b: Option<usize>| b.filter(|&b| b < n);
        let key = |f: &norsty_pnf::patterns::Fulcrum| {
            (f.catapult, f.congestion.first, f.congestion.last, cut_at(f.confirmed), cut_at(f.failed))
        };
        let known: Vec<_> = read(&closes).iter().filter(|f| f.catapult.bar < n).map(key).collect();
        let seen: Vec<_> = read(&closes[..n]).iter().map(key).collect();
        prop_assert_eq!(seen, known);
    }
}

fn chart_of(closes: &[f64]) -> norsty_pnf::Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, 1.0, 3, Method::Close, ScaleKind::Fixed).unwrap()
}

/// The level of a triple top held twice; a double top's once.
#[test]
fn control_counts_the_times_a_level_held() {
    use norsty_pnf::patterns::control;
    let chart = chart_of(&[10.0, 15.0, 12.0, 15.0, 12.0, 16.0]);
    let evs = find(&chart, &Rules::default());
    let triple = evs.last().unwrap();
    let c = control(&chart, &evs, triple);
    assert_eq!((c.held, c.fell_short, c.reasserted), (2, 0, false), "{c:?}");
    let chart = chart_of(&[10.0, 15.0, 12.0, 16.0]);
    let evs = find(&chart, &Rules::default());
    assert_eq!(control(&chart, &evs, &evs[0]).held, 1);
}

/// The basic signal of `side` last on `events` (poles and traps come on the same bar).
fn last_basic(events: &[Event], side: Side) -> Event {
    *events
        .iter()
        .rfind(|e| {
            e.side == side
                && matches!(e.pattern, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
        })
        .unwrap()
}

/// Bulls forced back at 18, then the bears' sell inside the pattern, then the bulls take it
/// back with the double top over 18: the level held once, control lost and reasserted.
#[test]
fn control_sees_a_sell_won_back_inside_the_pattern() {
    use norsty_pnf::patterns::control;
    // Tops 20, 18 (short), a sell below 14 to 11, then up through 20.
    let chart = chart_of(&[10.0, 20.0, 14.0, 18.0, 11.0, 21.0]);
    let evs = find(&chart, &Rules::default());
    let buy = last_basic(&evs, Side::Buy);
    let c = control(&chart, &evs, &buy);
    assert_eq!((c.held, c.fell_short, c.reasserted), (1, 0, true), "{c:?} {evs:?}");
}

/// The mirror chart reads the mirror fight.
#[test]
fn control_of_a_sell_mirrors_the_buy() {
    use norsty_pnf::patterns::control;
    let up = chart_of(&[10.0, 20.0, 14.0, 18.0, 11.0, 21.0]);
    let down = chart_of(&[40.0, 30.0, 36.0, 32.0, 39.0, 29.0]);
    let (up_events, down_events) = (find(&up, &Rules::default()), find(&down, &Rules::default()));
    let buy = last_basic(&up_events, Side::Buy);
    let sell = last_basic(&down_events, Side::Sell);
    assert_eq!(control(&up, &up_events, &buy), control(&down, &down_events, &sell));
}

/// Tops at 20, 17 and 20, then 21: the level held twice, and once the bulls turned back
/// three boxes short of it.
#[test]
fn control_counts_columns_that_fell_short() {
    use norsty_pnf::patterns::control;
    let chart = chart_of(&[10.0, 20.0, 14.0, 17.0, 14.0, 20.0, 14.0, 21.0]);
    let evs = find(&chart, &Rules::default());
    let buy = last_basic(&evs, Side::Buy);
    assert_eq!(buy.level, 21);
    let c = control(&chart, &evs, &buy);
    assert_eq!((c.held, c.fell_short), (2, 1), "{c:?} {evs:?}");
}

/// On a 1-box chart, many short swings at the bottom of a range with one rally to its top,
/// then the semi-catapult above it: accumulation. The mirror: distribution.
#[test]
fn congestion_leans_where_its_activity_sits() {
    use norsty_pnf::patterns::{Lean, congestion_before};
    let one_box = |closes: &[f64]| {
        let s = Series { close: closes, high: None, low: None, open: None };
        build(s, 1.0, 1, Method::Close, ScaleKind::Fixed).unwrap()
    };
    let up: Vec<f64> = vec![
        10.0, 30.0, 20.0, 22.0, 20.0, 22.0, 20.0, 23.0, 21.0, 28.0, 20.0, 22.0, 20.0, 22.0, 21.0,
        31.0,
    ];
    let chart = one_box(&up);
    let evs = find(&chart, &Rules::default());
    // The break above the range's high (28), not the later ones above the wall (30).
    let buy = *evs.iter().find(|e| e.side == Side::Buy && e.level == 29).unwrap();
    let c = congestion_before(&chart, &buy).unwrap();
    assert_eq!(c.lean, Lean::Accumulation, "{c:?}");
    assert!(c.busiest <= 22, "{c:?}");
    let down: Vec<f64> = up.iter().map(|p| 40.0 - p).collect();
    let chart = one_box(&down);
    let evs = find(&chart, &Rules::default());
    let sell = *evs.iter().find(|e| e.side == Side::Sell && e.level == 11).unwrap();
    assert_eq!(congestion_before(&chart, &sell).unwrap().lean, Lean::Distribution);
}

fn one_box_chart(closes: &[f64]) -> norsty_pnf::Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, 1.0, 1, Method::Close, ScaleKind::Fixed).unwrap()
}

/// Down from 30 into a congestion of short columns at 20..24 whose low is tested again,
/// then out above 24.
const FULCRUM_BOTTOM: [f64; 14] =
    [10.0, 30.0, 20.0, 22.0, 20.0, 22.0, 21.0, 24.0, 21.0, 20.0, 22.0, 20.0, 23.0, 26.0];

#[test]
fn a_fulcrum_bottom_confirmed_by_the_next_buy() {
    use norsty_pnf::patterns::fulcrums;
    let mut closes = FULCRUM_BOTTOM.to_vec();
    closes.extend([24.0, 28.0]);
    let chart = one_box_chart(&closes);
    let evs = find(&chart, &Rules::default());
    let found = fulcrums(&chart, &evs);
    assert_eq!(found.len(), 1, "{found:?}");
    let fulcrum = &found[0];
    assert_eq!(fulcrum.catapult.side, Side::Buy);
    assert!(fulcrum.catapult.level > fulcrum.congestion.hi);
    assert_eq!((fulcrum.congestion.lo, fulcrum.congestion.hi), (20, 24));
    assert!(fulcrum.confirmed.is_some() && fulcrum.failed.is_none(), "{fulcrum:?}");
}

#[test]
fn a_fulcrum_bottom_fails_below_its_low() {
    use norsty_pnf::patterns::fulcrums;
    let mut closes = FULCRUM_BOTTOM.to_vec();
    closes.extend([18.0]);
    let chart = one_box_chart(&closes);
    let evs = find(&chart, &Rules::default());
    let found = fulcrums(&chart, &evs);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].failed.is_some() && found[0].confirmed.is_none(), "{:?}", found[0]);
}

#[test]
fn a_fulcrum_top_mirrors_the_bottom() {
    use norsty_pnf::patterns::fulcrums;
    let mut closes = FULCRUM_BOTTOM.to_vec();
    closes.extend([24.0, 28.0]);
    let mirrored: Vec<f64> = closes.iter().map(|p| 40.0 - p).collect();
    let chart = one_box_chart(&mirrored);
    let evs = find(&chart, &Rules::default());
    let found = fulcrums(&chart, &evs);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].catapult.side, Side::Sell);
    assert_eq!((found[0].congestion.lo, found[0].congestion.hi), (16, 20));
    assert!(found[0].confirmed.is_some());
}

/// A short congestion, or one not entered by a move down, is no fulcrum.
#[test]
fn no_fulcrum_without_its_parts() {
    use norsty_pnf::patterns::fulcrums;
    let short = one_box_chart(&[10.0, 30.0, 20.0, 22.0, 20.0, 26.0]);
    assert!(fulcrums(&short, &find(&short, &Rules::default())).is_empty());
    // Entered by a two-box dip: the move in is no longer than the swings.
    let flat =
        one_box_chart(&[20.0, 22.0, 20.0, 22.0, 21.0, 22.0, 20.0, 22.0, 20.0, 21.0, 20.0, 26.0]);
    assert!(fulcrums(&flat, &find(&flat, &Rules::default())).is_empty());
}

/// A double-top buy reversed by a double-bottom sell: the buy is lost over the pattern's
/// depth.
#[test]
fn a_trap_trade_loses_the_pattern_depth() {
    use norsty_pnf::patterns::trap_trades;
    // X to 15, O to 12, X to 16 (buy at 16), O to 11 (sell at 11): a bull trap.
    let chart = chart_of(&[10.0, 15.0, 12.0, 16.0, 11.0]);
    let evs = find(&chart, &Rules::default());
    let trades = trap_trades(&evs);
    assert_eq!(trades.len(), 1, "{evs:?}");
    let t = trades[0];
    assert_eq!((t.trapped.side, t.trapped.level), (Side::Buy, 16));
    assert_eq!((t.closed_by.side, t.closed_by.level), (Side::Sell, 11));
    assert_eq!(t.lost_boxes, 5);
}

/// A high pole sold at half of its column: completed when the column back gives the sell
/// itself, cancelled when it turns up first.
#[test]
fn a_pole_trade_completes_or_cancels() {
    use norsty_pnf::patterns::pole_trades;
    // Bases at 10..14, a pole from 12 to 22 (eight boxes above the earlier top at 14).
    let base = [10.0, 14.0, 11.0, 14.0, 12.0, 22.0];
    let mut completed = base.to_vec();
    completed.push(10.0);
    let chart = chart_of(&completed);
    let evs = find(&chart, &Rules::default());
    let trades = pole_trades(&chart, &evs);
    assert_eq!(trades.len(), 1, "{evs:?}");
    let t = trades[0];
    assert_eq!(t.pole.side, Side::Sell);
    assert_eq!(t.stop, t.entry + 3);
    assert!(t.confirmed.is_some() && t.cancelled.is_none(), "{t:?}");

    let mut cancelled = base.to_vec();
    cancelled.extend([16.0, 20.0]);
    let chart = chart_of(&cancelled);
    let evs = find(&chart, &Rules::default());
    let trades = pole_trades(&chart, &evs);
    assert_eq!(trades.len(), 1, "{evs:?}");
    assert!(trades[0].confirmed.is_none() && trades[0].cancelled.is_some(), "{:?}", trades[0]);
}

/// Inside a wide range, a breakout still under an older top is minor; the multiple top that
/// clears every column to its left is the one to take.
#[test]
fn minor_signals_inside_a_bigger_pattern() {
    // An old top at 20, tops at 17, 17, a break to 18 (still under 20), another to 20, then
    // out above it at 21.
    let chart = chart_of(&[10.0, 20.0, 12.0, 17.0, 13.0, 17.0, 13.0, 18.0, 14.0, 20.0, 16.0, 21.0]);
    let evs = find(&chart, &Rules::default());
    let buys: Vec<Event> = evs
        .iter()
        .copied()
        .filter(|e| e.side == Side::Buy && norsty_pnf::patterns::is_basic(e.pattern))
        .collect();
    let under = buys.iter().find(|e| e.level == 18).unwrap();
    assert!(under.is_minor(), "{under:?}");
    let out = buys.iter().find(|e| e.level == 21).unwrap();
    assert!(!out.is_minor(), "{out:?}");
}
