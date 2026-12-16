//! The first LLM functions. Each file is one function: its input and output types, its
//! manifest, its prompt, its own rules and its golden cases.

pub mod classify_pattern;
pub mod critique_study;
pub mod describe_column;
pub mod draft_finding;
pub mod explain_signal;
pub mod find_weakness;
pub mod news_context;
pub mod read_chart;
pub mod review_trade;
pub mod write_lesson;
pub mod write_program;

use std::time::Duration;

use norsty_lfn::golden::{Report, run};
use norsty_lfn::{Budget, Lfn, LfnError, Runner};

/// A small call: a label or a sentence (the Fast model through the CLI costs about $0.01).
pub(crate) const SMALL: Budget =
    Budget { output_tokens: 600, usd: 0.15, wall: Duration::from_secs(120) };

/// A reading: a judgement with its reason (the Smart model through the CLI starts at
/// about $0.2 a call, its system prompt included).
pub(crate) const READING: Budget =
    Budget { output_tokens: 1500, usd: 1.0, wall: Duration::from_secs(240) };

/// The book in one paragraph, for every function's system prompt.
pub(crate) const BOOK: &str = "You read Point & Figure charts the way Jeremy du Plessis teaches in The Definitive Guide to Point and Figure: columns of X (rising) and O (falling), boxes and reversals; double, triple and multiple tops and bottoms as buy and sell signals; catapults, traps (bull and bear), poles; 45-degree trend lines that the signals are read against; vertical and horizontal counts as targets. You see no symbol, no dates and no prices, so never guess what stock it is.";

/// A non-empty line of text.
pub(crate) fn said(what: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() { Err(format!("{what} is empty")) } else { Ok(()) }
}

/// A probability.
pub(crate) fn probability(what: &str, p: f64) -> Result<(), String> {
    if (0.0..=1.0).contains(&p) { Ok(()) } else { Err(format!("{what} {p} is outside 0..1")) }
}

/// The names of the functions, for the CLI and MCP.
pub const NAMES: [&str; 11] = [
    "read_chart",
    "classify_pattern",
    "describe_column",
    "explain_signal",
    "review_trade",
    "draft_finding",
    "critique_study",
    "find_weakness",
    "news_context",
    "write_program",
    "write_lesson",
];

/// What each function does, for MCP clients.
const ABOUT: [(&str, &str); 11] = [
    (
        "read_chart",
        "Which way a blind P&F chart (tokens, events, trend; no symbol or dates) leans over the next 20 bars.",
    ),
    ("classify_pattern", "The chapter-3 pattern of the last columns of a token string."),
    ("describe_column", "One sentence on the current column of a blind chart and its strength."),
    ("explain_signal", "Why a P&F signal stands with or against the trend, by the book's rules."),
    (
        "review_trade",
        "A closed trade's card judged: sound, flawed or luck, and one lesson to test.",
    ),
    ("draft_finding", "A study's summary drafted into one finding with a kill criterion."),
    (
        "critique_study",
        "A drafted finding checked for overfitting, look-ahead, survivorship, costs.",
    ),
    (
        "find_weakness",
        "Where a strategy loses, from its grouped trade cards: up to three hypotheses.",
    ),
    (
        "news_context",
        "Whether point-in-time headlines back a P&F signal (untrusted input, no tools).",
    ),
    (
        "write_program",
        "A strategy program in the Terminal's DSL from a thesis, checked by the compiler.",
    ),
    ("write_lesson", "A due thesis audited on blind charts: its cause and one lesson."),
];

fn tool<F: Lfn>(f: &F) -> serde_json::Value {
    let manifest = f.manifest();
    let about = ABOUT.iter().find(|(n, _)| *n == manifest.name).map_or("", |(_, a)| *a);
    serde_json::json!({
        "name": format!("lfn_{}", manifest.name),
        "description": format!("{about} LLM function {} ({:?} model, cached; an answer checked against its type).", manifest.id(), manifest.class),
        "inputSchema": norsty_lfn::input_schema::<F>(),
    })
}

/// Every function as an MCP tool: `lfn_<name>`, its input's schema.
#[must_use]
pub fn tools() -> Vec<serde_json::Value> {
    vec![
        tool(&read_chart::ReadChart),
        tool(&classify_pattern::ClassifyPattern),
        tool(&describe_column::DescribeColumn),
        tool(&explain_signal::ExplainSignal),
        tool(&review_trade::ReviewTrade),
        tool(&draft_finding::DraftFinding),
        tool(&critique_study::CritiqueStudy),
        tool(&find_weakness::FindWeakness),
        tool(&news_context::NewsContextFn),
        tool(&write_program::WriteProgram),
        tool(&write_lesson::WriteLesson),
    ]
}

fn describe<F: Lfn>(f: &F) -> serde_json::Value {
    serde_json::json!({
        "manifest": f.manifest(),
        "output_schema": norsty_lfn::output_schema::<F>(),
    })
}

/// A function's manifest and output schema.
#[must_use]
pub fn manifest(name: &str) -> Option<serde_json::Value> {
    match name {
        "read_chart" => Some(describe(&read_chart::ReadChart)),
        "classify_pattern" => Some(describe(&classify_pattern::ClassifyPattern)),
        "describe_column" => Some(describe(&describe_column::DescribeColumn)),
        "explain_signal" => Some(describe(&explain_signal::ExplainSignal)),
        "review_trade" => Some(describe(&review_trade::ReviewTrade)),
        "draft_finding" => Some(describe(&draft_finding::DraftFinding)),
        "critique_study" => Some(describe(&critique_study::CritiqueStudy)),
        "find_weakness" => Some(describe(&find_weakness::FindWeakness)),
        "news_context" => Some(describe(&news_context::NewsContextFn)),
        "write_program" => Some(describe(&write_program::WriteProgram)),
        "write_lesson" => Some(describe(&write_lesson::WriteLesson)),
        _ => None,
    }
}

/// Runs a function's golden cases.
pub async fn golden(runner: &Runner, name: &str) -> Option<Report> {
    Some(match name {
        "read_chart" => run(runner, &read_chart::ReadChart, &read_chart::golden()).await,
        "classify_pattern" => {
            run(runner, &classify_pattern::ClassifyPattern, &classify_pattern::golden()).await
        }
        "describe_column" => {
            run(runner, &describe_column::DescribeColumn, &describe_column::golden()).await
        }
        "explain_signal" => {
            run(runner, &explain_signal::ExplainSignal, &explain_signal::golden()).await
        }
        "review_trade" => run(runner, &review_trade::ReviewTrade, &review_trade::golden()).await,
        "draft_finding" => {
            run(runner, &draft_finding::DraftFinding, &draft_finding::golden()).await
        }
        "critique_study" => {
            run(runner, &critique_study::CritiqueStudy, &critique_study::golden()).await
        }
        "find_weakness" => {
            run(runner, &find_weakness::FindWeakness, &find_weakness::golden()).await
        }
        "news_context" => run(runner, &news_context::NewsContextFn, &news_context::golden()).await,
        "write_program" => {
            run(runner, &write_program::WriteProgram, &write_program::golden()).await
        }
        "write_lesson" => run(runner, &write_lesson::WriteLesson, &write_lesson::golden()).await,
        _ => return None,
    })
}

/// One chart of the flip eval: the reading of the chart and of its flip.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FlipPair {
    pub tokens: String,
    pub direction: Option<read_chart::Direction>,
    pub flipped: Option<read_chart::Direction>,
    pub mirrored: bool,
    pub error: Option<String>,
}

/// The flip eval of `read_chart` (plan B1): how often the reading of a flipped chart is the
/// mirror of the reading, and which way the misses lean.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct FlipReport {
    pub function: String,
    pub pairs: usize,
    pub mirrored: usize,
    /// Pairs read up both ways: a bullish bias.
    pub both_up: usize,
    /// Pairs read down both ways: a bearish bias.
    pub both_down: usize,
    pub usd: f64,
    pub rows: Vec<FlipPair>,
}

/// Runs the flip eval of `read_chart` through `runner`.
pub async fn flip(runner: &Runner) -> FlipReport {
    use read_chart::{Direction, ReadChart, flip_charts, mirrored};
    let function = ReadChart;
    let mut report = FlipReport {
        function: function.manifest().id(),
        pairs: 0,
        mirrored: 0,
        both_up: 0,
        both_down: 0,
        usd: 0.0,
        rows: Vec::new(),
    };
    for chart in flip_charts() {
        let tokens = chart.tokens.join(" ");
        let (a, b) =
            (runner.call(&function, &chart).await, runner.call(&function, &chart.flipped()).await);
        let row = match (a, b) {
            (Ok(a), Ok(b)) => {
                report.usd += a.usd + b.usd;
                let (d, f) = (a.output.direction, b.output.direction);
                let ok = f == mirrored(d);
                report.pairs += 1;
                report.mirrored += usize::from(ok);
                match (d, f) {
                    (Direction::Up, Direction::Up) => report.both_up += 1,
                    (Direction::Down, Direction::Down) => report.both_down += 1,
                    (Direction::Up | Direction::Down | Direction::Flat, _) => {}
                }
                FlipPair { tokens, direction: Some(d), flipped: Some(f), mirrored: ok, error: None }
            }
            (Err(e), _) | (_, Err(e)) => FlipPair {
                tokens,
                direction: None,
                flipped: None,
                mirrored: false,
                error: Some(e.to_string()),
            },
        };
        report.rows.push(row);
    }
    report
}

/// A move under this, either way, counts as flat in the retrieval eval: three boxes of 1%.
const FLAT_BP: i64 = 300;
/// The researcher's rule: a reading under this confidence states no thesis.
const CONFIDENT: f64 = 0.55;

/// One chart of the retrieval eval (plan A2r.4): a blind chart with its analogues, and the
/// close twenty bars later against the close then, in hundredths of a percent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetrievalCase {
    pub chart: crate::blind::BlindChart,
    pub moved_bp: i64,
}

/// The readings of one arm of the eval: with the analogues or without.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct RetrievalArm {
    pub read: usize,
    /// Readings whose direction the move bore out (flat: under three boxes either way).
    pub right: usize,
    /// Readings the researcher would turn into a thesis (up or down, confidence 0.55 or more).
    pub confident: usize,
    pub confident_right: usize,
    pub errors: usize,
    pub usd: f64,
}

/// One chart's two readings.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RetrievalRow {
    pub tokens: String,
    pub moved_bp: i64,
    pub without: Option<read_chart::Reading>,
    pub with: Option<read_chart::Reading>,
}

/// The retrieval eval of `read_chart`: the same charts read by the same model with their
/// analogues and without, scored against what the price did next.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RetrievalReport {
    pub function: String,
    pub cases: usize,
    pub without: RetrievalArm,
    pub with: RetrievalArm,
    pub rows: Vec<RetrievalRow>,
}

fn bore_out(direction: read_chart::Direction, moved_bp: i64) -> bool {
    use read_chart::Direction;
    match direction {
        Direction::Up => moved_bp >= FLAT_BP,
        Direction::Down => moved_bp <= -FLAT_BP,
        Direction::Flat => moved_bp.abs() < FLAT_BP,
    }
}

fn score(
    arm: &mut RetrievalArm,
    called: Result<norsty_lfn::Called<read_chart::Reading>, LfnError>,
    moved_bp: i64,
) -> Option<read_chart::Reading> {
    use read_chart::Direction;
    match called {
        Ok(called) => {
            let reading = called.output;
            arm.usd += called.usd;
            arm.read += 1;
            let right = bore_out(reading.direction, moved_bp);
            arm.right += usize::from(right);
            let confident = match reading.direction {
                Direction::Up | Direction::Down => reading.confidence >= CONFIDENT,
                Direction::Flat => false,
            };
            arm.confident += usize::from(confident);
            arm.confident_right += usize::from(confident && right);
            Some(reading)
        }
        Err(_) => {
            arm.errors += 1;
            None
        }
    }
}

/// Runs the retrieval eval of `read_chart` through `runner` on `cases`.
pub async fn retrieval(runner: &Runner, cases: &[RetrievalCase]) -> RetrievalReport {
    let function = read_chart::ReadChart;
    let mut report = RetrievalReport {
        function: function.manifest().id(),
        cases: cases.len(),
        without: RetrievalArm::default(),
        with: RetrievalArm::default(),
        rows: Vec::new(),
    };
    for case in cases {
        let mut blind = case.chart.clone();
        blind.analogues = Vec::new();
        let without = runner.call(&function, &blind).await;
        let with = runner.call(&function, &case.chart).await;
        report.rows.push(RetrievalRow {
            tokens: case.chart.tokens.join(" "),
            moved_bp: case.moved_bp,
            without: score(&mut report.without, without, case.moved_bp),
            with: score(&mut report.with, with, case.moved_bp),
        });
    }
    report
}

async fn one<F: Lfn>(
    runner: &Runner,
    function: &F,
    input: serde_json::Value,
) -> Result<serde_json::Value, LfnError>
where
    F::Input: serde::de::DeserializeOwned,
{
    let input: F::Input =
        serde_json::from_value(input).map_err(|e| LfnError::Input(e.to_string()))?;
    let called = runner.call(function, &input).await?;
    serde_json::to_value(&called).map_err(|e| LfnError::Input(e.to_string()))
}

/// Calls a function on a JSON input; the answer and its cost as JSON.
pub async fn call(
    runner: &Runner,
    name: &str,
    input: serde_json::Value,
) -> Result<serde_json::Value, LfnError> {
    match name {
        "read_chart" => one(runner, &read_chart::ReadChart, input).await,
        "classify_pattern" => one(runner, &classify_pattern::ClassifyPattern, input).await,
        "describe_column" => one(runner, &describe_column::DescribeColumn, input).await,
        "explain_signal" => one(runner, &explain_signal::ExplainSignal, input).await,
        "review_trade" => one(runner, &review_trade::ReviewTrade, input).await,
        "draft_finding" => one(runner, &draft_finding::DraftFinding, input).await,
        "critique_study" => one(runner, &critique_study::CritiqueStudy, input).await,
        "find_weakness" => one(runner, &find_weakness::FindWeakness, input).await,
        "news_context" => one(runner, &news_context::NewsContextFn, input).await,
        "write_program" => one(runner, &write_program::WriteProgram, input).await,
        "write_lesson" => one(runner, &write_lesson::WriteLesson, input).await,
        other => Err(LfnError::Input(format!("no function {other}"))),
    }
}
