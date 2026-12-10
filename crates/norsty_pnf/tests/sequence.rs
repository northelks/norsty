//! The sequence: lossless, time-honest, readable.

use norsty_pnf::sequence::{Rel, Sequence, next_odds, record};
use norsty_pnf::{Kind, Method, ScaleKind, Series, build};

fn chart(closes: &[f64], box_size: f64, reversal: i64) -> norsty_pnf::Chart {
    let s = Series { close: closes, high: None, low: None, open: None };
    build(s, box_size, reversal, Method::Close, ScaleKind::Fixed).unwrap()
}

#[test]
fn a_double_top_breakout_reads_as_text() {
    // Up 5, down 3, up 6: the second X tops the first.
    let closes = [100.0, 105.0, 102.0, 108.0];
    let g = Sequence::of(&chart(&closes, 1.0, 3));
    let kinds: Vec<Kind> = g.tokens.iter().map(|t| t.kind).collect();
    assert_eq!(kinds, vec![Kind::X, Kind::O, Kind::X]);
    assert_eq!(g.tokens[2].rel, Rel::Higher);
    assert!(g.text().ends_with('>'), "{}", g.text());
    assert!(record("TEST 1x3", &g).starts_with(">TEST 1x3 anchor="));
}

proptest::proptest! {
    /// Decoding gives back exactly the chart's columns, for 1- and 3-box reversals.
    #[test]
    fn decoding_gives_the_columns_back(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..300),
        one_box in proptest::bool::ANY,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let c = chart(&closes, 1.0, if one_box { 1 } else { 3 });
        let want: Vec<(Kind, i64, i64)> = c.columns.iter().map(|k| (k.kind, k.lo, k.hi)).collect();
        proptest::prop_assert_eq!(Sequence::of(&c).columns(), want);
    }

    /// The sequence of the first `n` bars agrees with the whole one on every column that was
    /// finished by then: nothing in a token depends on a later bar.
    #[test]
    fn a_prefix_sequence_agrees_on_finished_columns(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..300),
        cut in 0.1f64..0.95,
    ) {
        let mut p = 100.0f64;
        let closes: Vec<f64> = steps.iter().map(|d| { p = (p + d).max(1.0); p }).collect();
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let full = Sequence::of(&chart(&closes, 1.0, 3));
        let prefix = Sequence::of(&chart(&closes[..n], 1.0, 3));
        let done = prefix.tokens.len().saturating_sub(1);
        proptest::prop_assert_eq!(&full.tokens[..done], &prefix.tokens[..done]);
    }
}

#[test]
fn odds_count_what_came_next() {
    let closes: Vec<f64> = (0..400).map(|i| 100.0 + 10.0 * (f64::from(i) / 7.0).sin()).collect();
    let g = Sequence::of(&chart(&closes, 1.0, 3));
    let odds = next_odds(std::slice::from_ref(&g), 2);
    let total: usize = odds.values().flat_map(|m| m.values()).sum();
    assert_eq!(total, g.tokens.len().saturating_sub(2));
}

#[test]
fn shape_is_scale_free_and_words_keep_the_marks() {
    let closes = [100.0, 105.0, 102.0, 108.0, 104.0, 110.0];
    let small = Sequence::of(&chart(&closes, 1.0, 3));
    let doubled: Vec<f64> = closes.iter().map(|c| c * 2.0).collect();
    let big = Sequence::of(&chart(&doubled, 2.0, 3));
    let a = norsty_pnf::sequence::shape(&small.tokens);
    assert_eq!(a.len(), norsty_pnf::sequence::WINDOW * 3);
    assert_eq!(a, norsty_pnf::sequence::shape(&big.tokens));
    let w = norsty_pnf::sequence::words(&small.tokens);
    assert!(w.split(' ').all(|x| x.chars().all(char::is_alphanumeric)), "{w}");
}

#[test]
fn alignment_scores_a_stretch_against_itself_highest() {
    let closes: Vec<f64> = (0..300).map(|i| 100.0 + 12.0 * (f64::from(i) / 9.0).sin()).collect();
    let g = Sequence::of(&chart(&closes, 1.0, 3));
    let a = &g.tokens[..g.tokens.len().min(12)];
    let self_score = norsty_pnf::sequence::align(a, a);
    assert!(self_score > 0);
    let other = &g.tokens[1..g.tokens.len().min(13)];
    assert!(norsty_pnf::sequence::align(a, other) <= self_score);
    assert_eq!(norsty_pnf::sequence::align(a, &[]), 0);
}
