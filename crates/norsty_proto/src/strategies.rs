//! The strategies in Rust and their run on the history: `strategies.list`,
//! `strategies.test`.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Where a strategy comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// It came with Norsty.
    #[default]
    BuiltIn,
    /// The user's own, from their folder.
    Own,
    /// A file in the user's folder that this program was not built with yet.
    NotBuilt,
}

/// `strategies.new`: a file in the user's folder, from a pattern or a strategy there is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NewArgs {
    /// Small letters, digits and `_`; it becomes the file's name.
    pub name: String,
    /// The built-in strategy to copy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
}

/// The file `strategies.new` made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Made {
    pub name: String,
    pub path: String,
}

/// A strategy there is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyRow {
    pub name: String,
    pub what: String,
    /// The timeframes it runs on, its usual one first: `5m`, `15m`, `30m`, `1h`, `1d`.
    pub timeframes: Vec<String>,
    #[serde(default)]
    pub params: Vec<ParamRow>,
    /// The function agents it asks.
    #[serde(default)]
    pub functions: Vec<String>,
    #[serde(default)]
    pub origin: Origin,
}

/// `strategies.test`'s question. The held-out period cannot be asked for here: only the
/// user opens it, from the command line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TestArgs {
    pub name: String,
    /// The group: this many stocks by dollar volume, chosen anew each month; default 100.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<usize>,
    /// The bars it decides on, one of its `timeframes`; default its usual one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeframe: Option<String>,
    /// The first traded day, `YYYY-MM-DD`; default 2018-01-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// Its settings that differ from the usual ones, by name (`params` of `strategies.list`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settings: BTreeMap<String, usize>,
    /// Ask the model what its function agents have not answered yet; it costs. Without it
    /// such a test is an error that says how many answers are missing.
    #[serde(default)]
    pub ask: bool,
}

/// What the strategy made of one stock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Choice {
    pub symbol: String,
    /// The number the stock was judged by, when it had one.
    pub score: Option<f64>,
    /// The share of the capital it should hold; 0 for a stock looked at and left.
    pub weight: f64,
    pub why: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Decided {
    /// The market's bar whose close it was made at; `Run::start` is the first one run.
    pub bar: usize,
    pub choices: Vec<Choice>,
}

/// Why shares changed hands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum Cause {
    Decision,
    /// The stock stopped trading.
    Gone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Fill {
    pub bar: usize,
    pub symbol: String,
    /// Positive buys, negative sells.
    pub qty: f64,
    pub price: f64,
    pub fees: f64,
    pub cause: Cause,
}

/// A holding from its first share to its last.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Trade {
    pub symbol: String,
    pub entry_bar: usize,
    pub exit_bar: usize,
    /// Profit in dollars after fees, dividends included.
    pub profit: f64,
    /// Profit over all the money put in.
    pub ret: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Metrics {
    pub total_return: f64,
    pub cagr: f64,
    /// Of the daily returns, a year.
    pub volatility: f64,
    pub sharpe: f64,
    /// The deepest fall from a peak, negative.
    pub max_drawdown: f64,
    pub trades: usize,
    pub win_rate: f64,
    /// The mean share of the capital in stocks, bar by bar.
    pub exposure: f64,
    /// Dollars traded a year over the mean equity.
    pub turnover: f64,
    pub fees: f64,
    pub dividends: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Run {
    pub strategy: String,
    pub settings: String,
    /// The bars it went by, such as `1d`.
    pub timeframe: String,
    /// The market's bar the run began on; every `bar` here is counted from the market's first.
    pub start: usize,
    /// The times of the bars run, epoch seconds.
    pub times: Vec<i64>,
    /// The days run, by their midnight in New York.
    pub days: Vec<i64>,
    /// The account at the close of each day.
    pub equity: Vec<f64>,
    pub decisions: Vec<Decided>,
    pub fills: Vec<Fill>,
    pub trades: Vec<Trade>,
    pub metrics: Metrics,
}

/// A strategy's run beside its group held in equal parts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Tested {
    pub run: Run,
    pub group: Run,
    /// Different variants of the strategy tried so far, this one included.
    pub tries: usize,
    /// The chance that the family's best try is not luck; `None` when it cannot be said.
    pub best_beats_luck: Option<f64>,
}

/// `strategies.test` as MCP gives it: a whole run is hundreds of kilobytes, which the
/// Terminal draws and a model cannot read. `strategies.decision` gives the rest by its day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Summary {
    pub strategy: String,
    pub settings: String,
    pub timeframe: String,
    /// The first and the last day run, `YYYY-MM-DD`.
    pub from: String,
    pub to: String,
    pub metrics: Metrics,
    /// The figures of the group held in equal parts over the same days.
    pub group: Metrics,
    pub tries: usize,
    pub best_beats_luck: Option<f64>,
    /// What each year and each month brought, oldest first.
    pub years: Vec<Period>,
    pub months: Vec<Period>,
    pub decisions: usize,
    pub fills: usize,
    pub newest: Option<Newest>,
}

/// The returns over a year or a month, as shares of one, rounded to a hundredth of a percent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Period {
    /// `2022` or `2022-09`.
    pub period: String,
    pub strategy: f64,
    pub group: f64,
}

/// The newest decision, without the stocks it left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Newest {
    pub date: String,
    pub held: Vec<Choice>,
    /// How many stocks were looked at and left.
    pub left: usize,
}

/// `strategies.decision`'s question: a test and a day of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DecisionArgs {
    #[serde(flatten)]
    pub test: TestArgs,
    /// `YYYY-MM-DD`: the newest decision of this day or before it.
    pub date: String,
}

/// One decision of a run and the fills up to the next one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Decision {
    pub date: String,
    /// Every stock looked at, the ones left with weight 0.
    pub choices: Vec<Choice>,
    pub fills: Vec<DatedFill>,
}

/// A fill by its day.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DatedFill {
    pub date: String,
    pub symbol: String,
    /// Positive buys, negative sells.
    pub qty: f64,
    pub price: f64,
    pub fees: f64,
    pub cause: Cause,
}

/// A number of a strategy that may be turned.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ParamRow {
    pub name: String,
    pub what: String,
    /// Its value when nobody asks for another.
    pub usual: usize,
    pub least: usize,
    pub most: usize,
    pub step: usize,
}

/// `strategies.code`: a strategy as a person reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct StrategyCode {
    pub name: String,
    /// Its own file first, then the function agents it asks.
    pub files: Vec<CodeFile>,
    /// The numbers fixed in its own file, beside the ones that may be turned.
    pub constants: Vec<Constant>,
    /// What to try next: a title and the request for it.
    pub ideas: Vec<(String, String)>,
    /// The folder of the user's own strategies, when this is one of them: without it the code
    /// is read only.
    pub source: Option<String>,
    /// The source differs from what this program was built from: build it to run it.
    pub ahead: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeFile {
    /// From the folder of the strategies, or from the root of Norsty's source.
    pub path: String,
    pub text: String,
    /// The whole file in the order it is read: every line is in exactly one block.
    pub blocks: Vec<CodeBlock>,
}

/// The word a block begins with, as in Gherkin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StepWord {
    /// What the file is for, in its author's words.
    Intent,
    /// The settings: numbers to turn.
    Numbers,
    Given,
    When,
    Then,
    And,
    /// A helper the steps use.
    Where,
    /// What Rust needs and a reader can skip: imports, fields, constructors.
    Rest,
}

/// A step of a file: what it does in words, and its lines.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CodeBlock {
    pub word: StepWord,
    pub title: String,
    pub text: String,
    /// The first and the last line of each piece, from 1.
    pub lines: Vec<(usize, usize)>,
}

/// `const NAME: usize = 10;` in a strategy's file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Constant {
    pub name: String,
    pub value: usize,
    /// Its doc comment.
    pub what: String,
}

/// `strategies.write`: a new usual value of a setting or a new constant, written into the source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WriteArgs {
    pub strategy: String,
    /// The setting or the constant.
    pub param: String,
    pub value: usize,
}

/// How the error of `strategies.test` starts when function agents have not answered yet.
pub const NOT_ASKED: &str = "not asked yet: ";
