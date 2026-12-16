//! The fact log (plan C8): the log kept bar by bar equals the log of the whole chart, and
//! the log of the first `n` bars is the whole log as of bar `n - 1`.

use norsty_pnf::facts::{Fact, FactLog, LiveFacts};
use norsty_pnf::patterns::Rules;
use norsty_pnf::{Bar, Method, ScaleKind, Series, build};
use proptest::prelude::*;

fn walk(steps: &[f64]) -> Vec<f64> {
    let mut price = 100.0f64;
    steps
        .iter()
        .map(|d| {
            price = (price + d).max(1.0);
            price
        })
        .collect()
}

fn whole(closes: &[f64], box_size: f64, reversal: i64, scale: ScaleKind) -> FactLog {
    let series = Series { close: closes, high: None, low: None, open: None };
    let chart = build(series, box_size, reversal, Method::Close, scale).unwrap();
    FactLog::of_chart(&chart, &Rules::default())
}

fn scale_of(percent: bool) -> (f64, ScaleKind) {
    if percent { (1.0, ScaleKind::Pct) } else { (1.0, ScaleKind::Fixed) }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(std::env::var("PROPTEST_CASES").ok().and_then(|n| n.parse().ok()).unwrap_or(64)))]

    #[test]
    fn the_live_log_equals_the_whole_chart_log(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..220),
        reversal in 1i64..4,
        percent in any::<bool>(),
    ) {
        let closes = walk(&steps);
        let (box_size, scale) = scale_of(percent);
        let mut live = LiveFacts::new(box_size, reversal, Method::Close, scale, Rules::default()).unwrap();
        for (at, &close) in closes.iter().enumerate() {
            let fresh = live.push(Bar { open: close, high: close, low: close, close });
            prop_assert!(fresh.iter().all(|known| known.bar == at));
        }
        let batch = whole(&closes, box_size, reversal, scale);
        let (kept, built) = (live.log().all(), batch.all());
        let first = kept.iter().zip(built).position(|(a, b)| a != b);
        prop_assert!(
            first.is_none() && kept.len() == built.len(),
            "first difference at {first:?}: live {:?}, whole {:?} (lengths {} and {})",
            first.map(|i| kept[i]), first.map(|i| built[i]), kept.len(), built.len()
        );
    }

    #[test]
    fn a_prefix_says_what_the_whole_had_said_by_then(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..220),
        reversal in 1i64..4,
        percent in any::<bool>(),
        cut in 0.1f64..0.95,
    ) {
        let closes = walk(&steps);
        let (box_size, scale) = scale_of(percent);
        let n = (((closes.len() as f64) * cut) as usize).max(1);
        let full = whole(&closes, box_size, reversal, scale);
        let prefix = whole(&closes[..n], box_size, reversal, scale);
        prop_assert_eq!(prefix.all(), full.as_of(n - 1));
    }
}

#[test]
fn the_log_holds_every_kind_of_fact_on_a_long_walk() {
    let steps: Vec<f64> = (0..600)
        .map(|i| 3.0 * (f64::from(i) * 0.21).sin() + 0.4 * (f64::from(i) * 1.7).cos())
        .collect();
    let log = whole(&walk(&steps), 1.0, 3, ScaleKind::Fixed);
    let has = |test: fn(&Fact) -> bool| log.all().iter().any(|known| test(&known.fact));
    assert!(has(|f| matches!(f, Fact::Box { .. })));
    assert!(has(|f| matches!(f, Fact::Event(_))));
    assert!(has(|f| matches!(f, Fact::LineDrawn(_))));
    assert!(has(|f| matches!(f, Fact::CountEstablished(_))));
    assert!(log.all().windows(2).all(|pair| pair[0].bar <= pair[1].bar));
}

/// The order the driver relies on within one bar: boxes, then events, then a new main line
/// before the break of the line it replaces, then the counts.
const fn rank(fact: &Fact) -> u8 {
    match fact {
        Fact::Box { .. } => 0,
        Fact::Event(_) => 1,
        Fact::LineDrawn(_) => 2,
        Fact::LineBroken { .. } => 3,
        Fact::CountEstablished(_) => 4,
        Fact::CountActivated(_) => 5,
        Fact::CountAchieved(_) => 6,
        Fact::CountNegated(_) => 7,
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// `at` is exactly the facts of its bar, and the bars' facts in turn are the whole log,
    /// each bar's in the order of their kinds.
    #[test]
    fn each_bar_holds_its_own_facts_in_order(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..220),
        reversal in 1i64..4,
        percent in any::<bool>(),
    ) {
        let closes = walk(&steps);
        let (box_size, scale) = scale_of(percent);
        let log = whole(&closes, box_size, reversal, scale);
        let mut joined = Vec::new();
        for bar in 0..closes.len() {
            let own = log.at(bar);
            prop_assert!(own.iter().all(|known| known.bar == bar));
            prop_assert_eq!(own.len(), log.all().iter().filter(|known| known.bar == bar).count());
            prop_assert!(own.windows(2).all(|w| rank(&w[0].fact) <= rank(&w[1].fact)), "bar {}: {:?}", bar, own);
            joined.extend_from_slice(own);
        }
        prop_assert_eq!(joined.as_slice(), log.all());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    /// A log told its bars in advance says what one fed bar by bar says, also when a bar
    /// fed differs from the one told (it falls back from there).
    #[test]
    fn a_prepared_log_says_what_a_plain_one_says(
        steps in proptest::collection::vec(-4.0f64..4.0, 5..220),
        reversal in 1i64..4,
        percent in any::<bool>(),
        told_from in 0.0f64..0.5,
        differs_at in proptest::option::of(0.5f64..1.0),
    ) {
        let closes = walk(&steps);
        let (box_size, scale) = scale_of(percent);
        let bars: Vec<Bar> = closes.iter().map(|&c| Bar { open: c, high: c, low: c, close: c }).collect();
        let fed: Vec<Bar> = match differs_at {
            Some(at) => {
                let at = ((bars.len() as f64) * at) as usize;
                bars.iter().enumerate().map(|(i, b)| if i == at { Bar { close: b.close * 1.3, high: b.close * 1.3, ..*b } } else { *b }).collect()
            }
            None => bars.clone(),
        };
        let new = || LiveFacts::new(box_size, reversal, Method::Close, scale, Rules::default()).unwrap();
        let (mut plain, mut prepared) = (new(), new());
        let from = ((bars.len() as f64) * told_from) as usize;
        for (at, bar) in fed.iter().enumerate() {
            if at == from {
                prepared.prepare(&bars[from..]);
            }
            let (a, b) = (plain.push(*bar).to_vec(), prepared.push(*bar).to_vec());
            prop_assert_eq!(a, b, "bar {}", at);
        }
    }
}
