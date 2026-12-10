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
}
