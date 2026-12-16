//! The golden machinery over the real functions, with a scripted model: right answers pin,
//! one wrong answer does not.

use std::sync::Arc;

use norsty_agents::functions::classify_pattern::{self, ClassifyPattern};
use norsty_agents::functions::read_chart::{self, ReadChart};
use norsty_lfn::cache::{Cache, Mode};
use norsty_lfn::golden::{self, Pinned};
use norsty_lfn::model::Scripted;
use norsty_lfn::{ModelClass, Runner};

fn runner(class: ModelClass, answers: &[&str]) -> Runner {
    Runner::new(Cache::memory(), Mode::Auto)
        .with_model(class, Arc::new(Scripted::new(answers.iter().copied())))
}

#[tokio::test]
async fn right_answers_pin_a_wrong_one_does_not() {
    let r = runner(
        ModelClass::Fast,
        &[
            r#"{"label": "double_top"}"#,
            r#"{"label": "double_bottom"}"#,
            r#"{"label": "triple_top"}"#,
            r#"{"label": "none"}"#,
        ],
    );
    let report = golden::run(&r, &ClassifyPattern, &classify_pattern::golden()).await;
    assert!(report.ok(), "{report:?}");
    let pinned = Pinned::pin(ClassifyPattern, &report).unwrap();
    assert_eq!(pinned.id(), "classify_pattern@1");

    let wrong = runner(
        ModelClass::Fast,
        &[
            r#"{"label": "double_top"}"#,
            r#"{"label": "bull_trap"}"#,
            r#"{"label": "triple_top"}"#,
            r#"{"label": "none"}"#,
        ],
    );
    let report = golden::run(&wrong, &ClassifyPattern, &classify_pattern::golden()).await;
    assert_eq!(report.failed.len(), 1);
    assert!(Pinned::pin(ClassifyPattern, &report).is_err());
}

#[tokio::test]
async fn a_report_of_another_function_does_not_pin() {
    let r = runner(
        ModelClass::Smart,
        &[
            r#"{"direction": "up", "confidence": 0.7, "reason": "rising tops"}"#,
            r#"{"direction": "down", "confidence": 0.7, "reason": "falling bottoms"}"#,
        ],
    );
    let report = golden::run(&r, &ReadChart, &read_chart::golden()).await;
    assert!(report.ok(), "{report:?}");
    assert!(Pinned::pin(ClassifyPattern, &report).is_err());
}

#[tokio::test]
async fn the_flip_eval_finds_a_reader_that_always_says_up() {
    let n = read_chart::flip_charts().len();
    assert!(n >= 8, "{n} charts");
    let up = r#"{"direction": "up", "confidence": 0.7, "reason": "rising tops"}"#;
    let down = r#"{"direction": "down", "confidence": 0.7, "reason": "falling bottoms"}"#;
    let biased = runner(ModelClass::Smart, &vec![up; 2 * n]);
    let report = norsty_agents::functions::flip(&biased).await;
    assert_eq!((report.pairs, report.mirrored, report.both_up), (n, 0, n), "{report:?}");

    let fair: Vec<&str> = (0..n).flat_map(|_| [up, down]).collect();
    let report = norsty_agents::functions::flip(&runner(ModelClass::Smart, &fair)).await;
    assert_eq!((report.pairs, report.mirrored, report.both_up), (n, n, 0), "{report:?}");
}

#[tokio::test]
async fn the_retrieval_eval_scores_both_arms_against_the_move() {
    use norsty_agents::blind::Analogue;
    use norsty_agents::functions::{RetrievalCase, retrieval};
    // Two different charts: the runner's cache answers a repeated input from the first call.
    let cases: Vec<RetrievalCase> = read_chart::golden()
        .into_iter()
        .zip([500, -500])
        .map(|(case, moved_bp)| {
            let mut chart = case.input;
            chart.analogues = vec![Analogue {
                tokens: vec!["X5>".to_owned(), "O2<".to_owned()],
                followed_bp: Some(400),
            }];
            RetrievalCase { chart, moved_bp }
        })
        .collect();
    let up = r#"{"direction": "up", "confidence": 0.7, "reason": "rising tops"}"#;
    let flat = r#"{"direction": "flat", "confidence": 0.9, "reason": "no lean"}"#;
    let down = r#"{"direction": "down", "confidence": 0.5, "reason": "a lower top"}"#;
    // Without, with; without, with.
    let report = retrieval(&runner(ModelClass::Smart, &[flat, up, up, down]), &cases).await;
    assert_eq!(report.cases, 2);
    assert_eq!(
        (report.without.read, report.without.right, report.without.confident),
        (2, 0, 1),
        "{report:?}"
    );
    assert_eq!(
        (report.with.right, report.with.confident, report.with.confident_right),
        (2, 1, 1),
        "{report:?}"
    );
}
