//! The checked program: what the checker builds from the S-expressions and the interpreter
//! runs. Every value has its type in its Rust type, so a program that checked cannot mix a
//! price with a count of boxes.

use norsty_pnf::Kind;
use norsty_pnf::patterns::Side;
use serde::Serialize;

use crate::syntax::Span;

/// A checked program.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Program {
    pub name: String,
    pub version: u32,
    pub chart: Chart,
    /// Informing charts of the same bars (plan N4, book ch. 6): read by conditions that
    /// name them, never traded. Left out of the serialized form when empty, so a program
    /// without them keeps the identity it had before they existed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub inform: Vec<Inform>,
    /// The benchmark of the program's relative-strength chart (book ch. 7), when it reads
    /// one: the conditions `rs-buy`, `rs-sell` and `rs-rising` read the chart of the close
    /// over the benchmark's. Left out of the serialized form when absent, as `inform` is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub relative: Option<String>,
    pub entry: Rule,
    pub exits: Vec<Rule>,
    pub stop: Stop,
    pub risk: Risk,
}

impl Program {
    /// The blocks a knockout may switch off, by name: the entry's condition, each exit, the
    /// trailing stop. The entry's trigger, the initial stop and the risk always stay.
    #[must_use]
    pub fn blocks(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.entry.when.is_some() {
            out.push("entry-when".to_owned());
        }
        out.extend((1..=self.exits.len()).map(|i| format!("exit-{i}")));
        if self.stop.trail.is_some() {
            out.push("trail".to_owned());
        }
        out
    }

    /// The program without one of its [`blocks`](Self::blocks) (unchanged for an unknown name).
    #[must_use]
    pub fn without(&self, block: &str) -> Self {
        let mut p = self.clone();
        match block {
            "entry-when" => p.entry.when = None,
            "trail" => p.stop.trail = None,
            other => {
                if let Some(i) = other.strip_prefix("exit-").and_then(|n| n.parse::<usize>().ok())
                    && (1..=p.exits.len()).contains(&i)
                {
                    p.exits.remove(i - 1);
                }
            }
        }
        p
    }
}

/// The chart a program reads. Its box never changes over time: a box that moved with
/// volatility would redraw past columns.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Chart {
    pub box_size: BoxSize,
    pub reversal: i64,
    pub method: Method,
}

/// An informing chart: a name the conditions use and how it is drawn.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Inform {
    pub name: String,
    pub chart: Chart,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub enum BoxSize {
    Percent(f64),
    Points(f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Method {
    Close,
    HighLow,
}

/// When to act, with an optional condition.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rule {
    pub trigger: Trigger,
    pub when: Option<Cond>,
    pub span: Span,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Trigger {
    /// A chapter-3 event of this side whose pattern is one of these.
    Signal { side: Side, patterns: Vec<PatternName> },
    /// A new column of this kind.
    Column(Kind),
    /// Exit: the close reaches the target of the best upside count open at entry.
    Target,
    /// Exit: this many columns started since the entry.
    AfterColumns(u32),
    /// Exit: the bullish 45° line standing at entry no longer stands.
    LineBreak,
}

/// The pattern names of the language, each one of `norsty_pnf::patterns::Pattern`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum PatternName {
    Double,
    Triple,
    Multiple,
    Catapult,
    Trap,
    Broadening,
    Reversed,
    Pole,
    SemiCatapult,
}

impl PatternName {
    pub const ALL: [(&'static str, Self); 9] = [
        ("double", Self::Double),
        ("triple", Self::Triple),
        ("multiple", Self::Multiple),
        ("catapult", Self::Catapult),
        ("trap", Self::Trap),
        ("broadening", Self::Broadening),
        ("reversed", Self::Reversed),
        ("pole", Self::Pole),
        ("semi-catapult", Self::SemiCatapult),
    ];

    /// Whether `pattern` is this name.
    #[must_use]
    pub const fn names(self, pattern: norsty_pnf::patterns::Pattern) -> bool {
        use norsty_pnf::patterns::Pattern;
        matches!(
            (self, pattern),
            (Self::Double, Pattern::Double)
                | (Self::Triple, Pattern::Triple)
                | (Self::Multiple, Pattern::Multiple { tops: _ })
                | (Self::Catapult, Pattern::Catapult)
                | (Self::Trap, Pattern::Trap)
                | (Self::Broadening, Pattern::Broadening)
                | (Self::Reversed, Pattern::PatternReversed { columns: _ })
                | (Self::Pole, Pattern::Pole { boxes: _, opposing: _ })
                | (Self::SemiCatapult, Pattern::SemiCatapult { width: _ })
        )
    }
}

/// A condition.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Cond {
    And(Vec<Cond>),
    Or(Vec<Cond>),
    Not(Box<Cond>),
    ComparePrices(Cmp, Price, Price),
    CompareBoxes(Cmp, Boxes, Boxes),
    /// The main 45° line standing at this bar is a bullish support line.
    AboveTrendLine,
    /// The main 45° line standing at this bar is a bearish resistance line.
    BelowTrendLine,
    /// The chart's last columns, ending with the current one, are these.
    Match(Vec<ColumnPattern>),
    /// The best reward over risk of the upside counts open at this bar is at least this
    /// (the count's first stop, ch. 5).
    MinRewardRisk(f64),
    /// The triggering signal's level held at least this many times before it broke (ch. 3,
    /// control). False off a signal.
    LevelHeld(u32),
    /// The triggering signal clears every column to its left (ch. 3, when to ignore a
    /// signal). False off a signal.
    Major,
    /// The triggering signal completes a fulcrum (ch. 3). False off a signal.
    Fulcrum,
    /// The strongest 45° line standing scores at least this (ch. 4: two a touch, one a near
    /// touch or a line close by).
    LineStrength(u32),
    /// The counts decided so far were met at least this share of the time (ch. 5, a good or
    /// a bad counter).
    CounterHitRate(f64),
    /// The parabolic on the columns last switched up (ch. 10).
    ParabolicUp,
    /// The last crossover known of a simple average of this many column centres over one
    /// of that many went up (ch. 10).
    AveragesUp(u32, u32),
    /// The current column's Bollinger band (13 columns, two deviations) is as narrow as any
    /// before it (ch. 10, the squeeze).
    Squeeze,
    /// At least two open upside counts have targets within this percent of each other
    /// (ch. 5, clusters).
    CountCluster(f64),
    /// A low-risk long entry became known at this bar: an X column off a base that held, with
    /// a bullish main line (ch. 6).
    LowRisk,
    /// The main 45° line standing on the named informing chart marks this trend (ch. 6).
    InformTrend(String, norsty_pnf::trendlines::Trend),
    /// The relative-strength chart's last basic signal was of this side (ch. 7).
    RelativeSignal(Side),
    /// The relative-strength chart's current column is of Xs: the stock gaining on the
    /// benchmark now (ch. 7).
    RelativeRising,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Cmp {
    Gt,
    Lt,
    Ge,
    Le,
    Eq,
}

impl Cmp {
    #[must_use]
    pub fn holds<T: PartialOrd>(self, a: T, b: T) -> bool {
        match self {
            Self::Gt => a > b,
            Self::Lt => a < b,
            Self::Ge => a >= b,
            Self::Le => a <= b,
            Self::Eq => a == b,
        }
    }
}

/// One column of a token pattern: its kind and a length range in boxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ColumnPattern {
    pub kind: Kind,
    pub min: i64,
    /// `None`: no upper bound (`5..`).
    pub max: Option<i64>,
}

/// A price.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Price {
    /// The close of the bar just closed.
    Close,
    /// The top box of a column.
    High(ColumnRef),
    /// The bottom box of a column.
    Low(ColumnRef),
    /// A price moved up or down by boxes of the program's chart.
    Plus(Box<Price>, Boxes),
    Minus(Box<Price>, Boxes),
}

/// A count of boxes.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Boxes {
    Count(i64),
    /// The length of a column.
    Length(ColumnRef),
}

/// A column counted back from the current one among columns of `kind`: `back` 1 is the
/// most recent column of that kind (the current one, when it is of that kind).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ColumnRef {
    pub kind: Kind,
    pub back: usize,
}

/// The stop of a long position: where it starts and how it trails.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stop {
    pub initial: Price,
    /// Recomputed when a column of this kind starts; the stop only ever rises.
    pub trail: Option<(Kind, Price)>,
}

/// The program's risk: it may only tighten the hard limits that live in Rust.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Risk {
    /// Equity at risk on one entry, percent: the position is sized so that a fall to the
    /// stop loses no more.
    pub max_risk_pct: f64,
    /// Symbols the program may hold at once.
    pub max_positions: u32,
}
