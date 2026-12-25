//! The function agents. Each file is one function: its input and output types, its manifest,
//! its prompt, its own rules and its golden cases. A new one is a file here and a line in
//! `functions!`.

pub mod critique_study;
pub mod draft_finding;
pub mod explain_test;
pub mod find_weakness;
pub mod news_context;
pub mod pick_dips;
pub mod read_market;

use std::time::Duration;

use crate::lfn::golden::{Case, Report, run};
use crate::lfn::{Budget, Lfn, LfnError, Manifest, Runner};

/// A small call: a label or a sentence (the Fast model through the CLI costs about $0.01).
pub(crate) const SMALL: Budget =
    Budget { output_tokens: 600, usd: 0.15, wall: Duration::from_secs(120) };

/// A reading: a judgement with its reason (the Smart model through the CLI starts at
/// about $0.2 a call, its system prompt included).
pub(crate) const READING: Budget =
    Budget { output_tokens: 1500, usd: 1.0, wall: Duration::from_secs(240) };

/// A non-empty line of text.
pub(crate) fn said(what: &str, text: &str) -> Result<(), String> {
    if text.trim().is_empty() { Err(format!("{what} is empty")) } else { Ok(()) }
}

fn tool<F: Lfn>(f: &F, about: &str) -> serde_json::Value {
    let manifest = f.manifest();
    serde_json::json!({
        "name": format!("lfn_{}", manifest.name),
        "description": format!("{about} LLM function {} ({:?} model, cached; an answer checked against its type).", manifest.id(), manifest.class),
        "inputSchema": crate::lfn::input_schema::<F>(),
    })
}

fn describe<F: Lfn>(f: &F) -> serde_json::Value {
    serde_json::json!({
        "manifest": f.manifest(),
        "output_schema": crate::lfn::output_schema::<F>(),
    })
}

/// What a person reads about a function: everything but its answers.
#[derive(Debug, Clone)]
pub struct Card {
    pub manifest: Manifest,
    pub about: &'static str,
    /// Its file, as it was when this was built.
    pub code: &'static str,
    /// The standing part of its prompt.
    pub prompt: String,
    pub input: serde_json::Value,
    pub output: serde_json::Value,
    /// The names of its types, as in its Rust signature.
    pub types: (&'static str, &'static str),
    /// The names of its golden cases.
    pub golden: Vec<&'static str>,
}

/// The last word of a type's path.
fn word<T>() -> &'static str {
    std::any::type_name::<T>().rsplit("::").next().unwrap_or_default()
}

fn card_of<F: Lfn>(f: &F, about: &'static str, code: &'static str, cases: &[Case<F>]) -> Card {
    Card {
        manifest: f.manifest(),
        about,
        code,
        prompt: cases.first().map(|case| f.prompt(&case.input).system).unwrap_or_default(),
        input: crate::lfn::input_schema::<F>(),
        output: crate::lfn::output_schema::<F>(),
        types: (word::<F::Input>(), word::<F::Output>()),
        golden: cases.iter().map(|case| case.name).collect(),
    }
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

/// The one list of the functions: each with its type and what it does.
macro_rules! functions {
    ($($name:ident: $function:ident = $about:literal;)*) => {
        /// The names of the functions, for the CLI and MCP.
        pub const NAMES: &[&str] = &[$(stringify!($name)),*];

        /// Every function as an MCP tool: `lfn_<name>`, its input's schema.
        #[must_use]
        pub fn tools() -> Vec<serde_json::Value> {
            vec![$(tool(&$name::$function, $about)),*]
        }

        /// A function's manifest and output schema.
        #[must_use]
        pub fn manifest(name: &str) -> Option<serde_json::Value> {
            match name {
                $(stringify!($name) => Some(describe(&$name::$function)),)*
                _ => None,
            }
        }

        /// What there is to read about a function.
        #[must_use]
        pub fn card(name: &str) -> Option<Card> {
            match name {
                $(stringify!($name) => Some(card_of(
                    &$name::$function,
                    $about,
                    include_str!(concat!(stringify!($name), ".rs")),
                    &$name::golden(),
                )),)*
                _ => None,
            }
        }

        /// Runs a function's golden cases.
        pub async fn golden(runner: &Runner, name: &str) -> Option<Report> {
            match name {
                $(stringify!($name) => {
                    Some(run(runner, &$name::$function, &$name::golden()).await)
                })*
                _ => None,
            }
        }

        /// Calls a function on a JSON input; the answer and its cost as JSON.
        pub async fn call(
            runner: &Runner,
            name: &str,
            input: serde_json::Value,
        ) -> Result<serde_json::Value, LfnError> {
            match name {
                $(stringify!($name) => one(runner, &$name::$function, input).await,)*
                other => Err(LfnError::Input(format!("no function {other}"))),
            }
        }
    };
}

functions! {
    read_market: ReadMarket = "How much of the capital belongs in stocks, from five figures of a group: full, half or cash.";
    pick_dips: PickDips = "Which of the stocks that fell inside a rising year are worth buying, from a table of figures.";
    draft_finding: DraftFinding = "A strategy's test drafted into one finding with a kill criterion.";
    critique_study: CritiqueStudy = "A drafted finding checked for overfitting, look-ahead, survivorship, costs.";
    find_weakness: FindWeakness = "Where a strategy loses, from its grouped trades: up to three hypotheses.";
    explain_test: ExplainTest = "A strategy's test explained in plain words: the result, the terms, the next step.";
    news_context: NewsContextFn = "Whether point-in-time headlines explain a big move (untrusted input, no tools).";
}
