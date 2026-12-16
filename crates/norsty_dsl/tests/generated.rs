//! Programs built from the grammar's productions (plan N6): the checker accepts every one,
//! its canonical text reads back the same, and it runs on random markets within its limits.

use norsty_dsl::{canonical, compile, parse, render};
use norsty_strategy::run;
use proptest::prelude::*;

fn col() -> impl Strategy<Value = String> {
    (prop_oneof![Just("X"), Just("O")], 1u32..4).prop_map(|(k, b)| format!("(col {k} -{b})"))
}

fn boxes() -> impl Strategy<Value = String> {
    prop_oneof![
        (1i64..6).prop_map(|n| format!("(boxes {n})")),
        col().prop_map(|c| format!("(len {c})"))
    ]
}

fn price() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        Just("(close)".to_owned()),
        col().prop_map(|c| format!("(high {c})")),
        col().prop_map(|c| format!("(low {c})")),
    ];
    leaf.prop_recursive(2, 4, 1, |inner| {
        (prop_oneof![Just("+"), Just("-")], inner, boxes())
            .prop_map(|(op, p, b)| format!("({op} {p} {b})"))
    })
}

fn cmp() -> impl Strategy<Value = &'static str> {
    prop_oneof![Just(">"), Just("<"), Just(">="), Just("<="), Just("=")]
}

fn cond() -> impl Strategy<Value = String> {
    let leaf = prop_oneof![
        Just("(above-trend-line)".to_owned()),
        Just("(below-trend-line)".to_owned()),
        Just("(major)".to_owned()),
        Just("(fulcrum)".to_owned()),
        Just("(parabolic-up)".to_owned()),
        Just("(squeeze)".to_owned()),
        Just("(low-risk)".to_owned()),
        (1u32..10).prop_map(|t| format!("(count-cluster {t}.0)")),
        (1u32..10, 10u32..40).prop_map(|(f, s)| format!("(averages-up {f} {s})")),
        Just("(trend-up \"a\")".to_owned()),
        Just("(trend-down \"a\")".to_owned()),
        (1u32..4).prop_map(|n| format!("(level-held {n})")),
        (1u32..6).prop_map(|n| format!("(line-strength {n})")),
        (1u32..10).prop_map(|t| format!("(min-reward-risk {t}.5)")),
        (0u32..10).prop_map(|t| format!("(counter-hit-rate 0.{t})")),
        (cmp(), price(), price()).prop_map(|(c, a, b)| format!("({c} {a} {b})")),
        (cmp(), boxes(), boxes()).prop_map(|(c, a, b)| format!("({c} {a} {b})")),
        (prop_oneof![Just("X"), Just("O")], 1i64..5)
            .prop_map(|(k, n)| format!("(match (seq ({k} {n}..)))")),
    ];
    leaf.prop_recursive(2, 6, 3, |inner| {
        prop_oneof![
            proptest::collection::vec(inner.clone(), 2..4)
                .prop_map(|v| format!("(and {})", v.join(" "))),
            proptest::collection::vec(inner.clone(), 2..4)
                .prop_map(|v| format!("(or {})", v.join(" "))),
            inner.prop_map(|c| format!("(not {c})")),
        ]
    })
}

fn patterns() -> impl Strategy<Value = String> {
    proptest::sample::subsequence(
        vec![
            "double",
            "triple",
            "multiple",
            "catapult",
            "trap",
            "broadening",
            "reversed",
            "pole",
            "semi-catapult",
        ],
        1..4,
    )
    .prop_map(|p| format!("(pattern {})", p.join(" ")))
}

fn when() -> impl Strategy<Value = String> {
    proptest::option::of(cond())
        .prop_map(|c| c.map_or_else(String::new, |c| format!(" (when {c})")))
}

fn program() -> impl Strategy<Value = String> {
    let entry = prop_oneof![
        patterns().prop_map(|p| format!("(on-signal buy {p})")),
        Just("(on-column X)".to_owned()),
    ];
    let exit_trigger = prop_oneof![
        patterns().prop_map(|p| format!("(on-signal sell {p})")),
        Just("(on-column O)".to_owned()),
        Just("(on-target)".to_owned()),
        Just("(on-line-break)".to_owned()),
        (1u32..20).prop_map(|n| format!("(after-columns {n})")),
    ];
    let exits = proptest::collection::vec((exit_trigger, when()), 0..3);
    let chart = (
        prop_oneof![
            (5u32..30).prop_map(|t| format!("(box-pct {}.{})", t / 10, t % 10)),
            Just("(box-points 1.0)".to_owned())
        ],
        1i64..4,
        prop_oneof![Just("close"), Just("high-low")],
    );
    let trail = proptest::option::of((Just("X"), price()));
    let inform = proptest::option::of((1u32..30, 1i64..4));
    (chart, inform, entry, when(), exits, price(), trail, (1u32..11, 1u32..6)).prop_map(
        |((bx, rev, method), inform, entry, when, exits, initial, trail, (risk, positions))| {
            let exits: String = exits.iter().map(|(t, w)| format!("\n  (exit {t}{w})")).collect();
            let trail = trail.map_or_else(String::new, |(k, p)| format!(" (trail (on-column {k}) {p})"));
            let declared = inform.map_or_else(String::new, |(b, r)| {
                format!("\n  (inform \"a\" (box-pct {}.{}) (reversal {r}) (method close))", b / 10, b % 10)
            });
            let text = format!(
                "(strategy \"generated\"\n  (version 1)\n  (chart {bx} (reversal {rev}) (method {method})){declared}\n  (entry long {entry}{when}){exits}\n  (stop (initial {initial}){trail})\n  (risk (max-risk-pct {}.{}) (max-positions {positions})))",
                risk / 10,
                risk % 10
            );
            // Without the declaration, a condition on it reads the trading chart instead.
            if inform.is_some() {
                text
            } else {
                text.replace("(trend-up \"a\")", "(above-trend-line)")
                    .replace("(trend-down \"a\")", "(below-trend-line)")
            }
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(200))]

    #[test]
    fn every_generated_program_checks_formats_and_runs(text in program(), seed in 1u64..1000) {
        let checked = parse(&text);
        prop_assert!(checked.is_ok(), "{}\n{}", text, checked.err().map(|e| render(&text, &e)).unwrap_or_default());
        let canon = canonical(&text).unwrap();
        prop_assert!(parse(&canon).is_ok());
        prop_assert_eq!(canonical(&canon).unwrap(), canon);
        let bars = norsty_sim::market::random_walk(seed, 300, 0.0002, 0.02);
        let decisions = run(compile(&text).unwrap(), &bars).unwrap();
        for d in decisions {
            prop_assert!((0.0..=1.0).contains(&d.target), "{d:?}");
        }
    }
}
