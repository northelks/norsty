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
