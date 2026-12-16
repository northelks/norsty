//! The P&F fact log (plan C8): one append-only stream of what a chart has said, each fact
//! with the bar from which it is known. Boxes, the chapter-3 events, the main 45° lines
//! (drawn, broken) and the counts (established, activated, achieved, negated) are its facts.
//!
//! The only read is [`FactLog::as_of`]: the facts known by a bar, a prefix of the log.
//! Readers that used to recompute patterns, lines and counts over the whole chart on every
//! bar read the log instead.
//!
//! Two ways build the same log. [`FactLog::of_chart`] takes a whole chart at once (a
//! backtest, an index); [`LiveFacts`] takes one closed bar at a time and appends what that
//! bar made known (the Terminal, the runtime's live agents). That they agree is the prefix
//! property of the chapters' functions: what a chart of the first `n` bars says equals what
//! the whole chart says was known before bar `n`; the tests hold both.

use serde::{Deserialize, Serialize};

use crate::construction::live::Live;
use crate::construction::{Bar, BuildError, Chart, Kind, Method, ScaleKind};
use crate::counts::{self, Count, Measure};
use crate::patterns::{self, Event, Rules, Side};
use crate::trendlines::{self, Trend};

/// A main 45° line, by where it runs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineKey {
    pub trend: Trend,
    pub column: usize,
    pub level: i64,
}

/// A count, by what it measured and where it projects; what it later does are its stages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CountKey {
    pub measure: Measure,
    pub side: Side,
    pub column: usize,
    pub boxes: i64,
    pub anchor: i64,
    pub target: i64,
    pub entry: i64,
    pub stops: [i64; 2],
}

impl From<&Count> for CountKey {
    fn from(count: &Count) -> Self {
        Self {
            measure: count.measure,
            side: count.side,
            column: count.column,
            boxes: count.boxes,
            anchor: count.anchor,
            target: count.target,
            entry: count.entry,
            stops: count.stops,
        }
    }
}

/// One thing a chart said.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Fact {
    /// A box filled in a column.
    Box {
        column: usize,
        kind: Kind,
        level: i64,
    },
    /// A chapter-3 event.
    Event(Event),
    /// A main 45° line can be drawn.
    LineDrawn(LineKey),
    /// A main line was broken: the column and the first box past it.
    LineBroken {
        line: LineKey,
        column: usize,
        level: i64,
    },
    CountEstablished(CountKey),
    CountActivated(CountKey),
    CountAchieved(CountKey),
    CountNegated(CountKey),
}

impl Fact {
    /// The order of facts known at one bar: the boxes, then what they trigger.
    const fn rank(&self) -> u8 {
        match self {
            Self::Box { .. } => 0,
            Self::Event(_) => 1,
            Self::LineDrawn(_) => 2,
            Self::LineBroken { .. } => 3,
            Self::CountEstablished(_) => 4,
            Self::CountActivated(_) => 5,
            Self::CountAchieved(_) => 6,
            Self::CountNegated(_) => 7,
        }
    }
}

/// A fact and the bar from which it is known.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Known {
    pub bar: usize,
    pub fact: Fact,
}

/// The facts of a chart in the order they became known.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FactLog {
    facts: Vec<Known>,
}

/// Every fact of `chart`, with the bar it became known, in the log's order.
fn facts_of(chart: &Chart, rules: &Rules) -> Vec<Known> {
    let mut out = Vec::new();
    for (k, column) in chart.columns.iter().enumerate() {
        // Each box as it was drawn: in a one-step-back column the lone first mark keeps its
        // kind when the column turns.
        for (level, kind) in column.marks() {
            let fact = Fact::Box { column: k, kind, level };
            out.push(Known { bar: chart.fill_bar(k, level), fact });
        }
    }
    let events = patterns::find(chart, rules);
    out.extend(events.iter().map(|e| Known { bar: e.bar, fact: Fact::Event(*e) }));
    for line in trendlines::main_lines(chart, &events) {
        let key = LineKey { trend: line.trend, column: line.column, level: line.level };
        out.push(Known { bar: line.drawn, fact: Fact::LineDrawn(key) });
        if let Some(broken) = line.broken {
            let fact = Fact::LineBroken { line: key, column: broken.column, level: broken.level };
            out.push(Known { bar: broken.bar, fact });
        }
    }
    for count in counts::find(chart, &events) {
        let key = CountKey::from(&count);
        out.push(Known { bar: count.established, fact: Fact::CountEstablished(key) });
        let stages = [
            (count.activated, Fact::CountActivated(key)),
            (count.achieved, Fact::CountAchieved(key)),
            (count.negated, Fact::CountNegated(key)),
        ];
        out.extend(stages.into_iter().filter_map(|(bar, fact)| Some(Known { bar: bar?, fact })));
    }
    // Stable: facts of one bar and rank keep the order their chapter gives them.
    out.sort_by_key(|known| (known.bar, known.fact.rank()));
    out
}

impl FactLog {
    /// The log of a whole chart.
    #[must_use]
    pub fn of_chart(chart: &Chart, rules: &Rules) -> Self {
        Self { facts: facts_of(chart, rules) }
    }

    /// The facts known by bar `bar`, its own included: a prefix of the log.
    #[must_use]
    pub fn as_of(&self, bar: usize) -> &[Known] {
        &self.facts[..self.facts.partition_point(|known| known.bar <= bar)]
    }

    /// The facts that became known at bar `bar` itself.
    #[must_use]
    pub fn at(&self, bar: usize) -> &[Known] {
        let from = self.facts.partition_point(|known| known.bar < bar);
        let to = self.facts.partition_point(|known| known.bar <= bar);
        &self.facts[from..to]
    }

    /// Every fact.
    #[must_use]
    pub fn all(&self) -> &[Known] {
        &self.facts
    }
}

/// A fact log kept bar by bar while data arrives.
#[derive(Debug, Clone)]
pub struct LiveFacts {
    live: Live,
    rules: Rules,
    log: FactLog,
    prepared: Option<Prepared>,
}

/// The log of bars told in advance, found once (see [`LiveFacts::prepare`]).
#[derive(Debug, Clone)]
struct Prepared {
    log: FactLog,
    /// The bar number of `upcoming[0]`.
    from: usize,
    upcoming: Vec<Bar>,
}

impl LiveFacts {
    pub fn new(
        box_size: f64,
        reversal: i64,
        method: Method,
        scale: ScaleKind,
        rules: Rules,
    ) -> Result<Self, BuildError> {
        Ok(Self {
            live: Live::new(box_size, reversal, method, scale)?,
            rules,
            log: FactLog::default(),
            prepared: None,
        })
    }

    /// Tells the log the bars it will be fed next, in order (a backtest knows them): their
    /// facts are found once instead of on every bar. A bar fed that differs from the one
    /// told drops the preparation, and the facts are found bar by bar again.
    pub fn prepare(&mut self, upcoming: &[Bar]) {
        let mut whole = self.live.clone();
        for bar in upcoming {
            whole.push(*bar);
        }
        self.prepared = Some(Prepared {
            log: FactLog::of_chart(whole.chart_ref(), &self.rules),
            from: self.live.bars(),
            upcoming: upcoming.to_vec(),
        });
    }

    /// Writes a closed bar; the facts it made known, appended to the log.
    pub fn push(&mut self, bar: Bar) -> &[Known] {
        let at = self.live.bars();
        self.live.push(bar);
        let start = self.log.facts.len();
        if let Some(prepared) = &self.prepared {
            if at >= prepared.from && prepared.upcoming.get(at - prepared.from) == Some(&bar) {
                self.log.facts.extend_from_slice(prepared.log.at(at));
                return &self.log.facts[start..];
            }
            self.prepared = None;
        }
        let chart = self.live.chart_ref();
        // Only a filled box makes anything new known: an event, a line, a count's stage.
        let filled = chart.fills.iter().flatten().any(|&b| b == at);
        if filled {
            let fresh = facts_of(chart, &self.rules);
            self.log.facts.extend(fresh.into_iter().filter(|known| known.bar == at));
        }
        &self.log.facts[start..]
    }

    /// The log so far.
    #[must_use]
    pub const fn log(&self) -> &FactLog {
        &self.log
    }

    /// The chart of the closed bars.
    #[must_use]
    pub fn chart(&self) -> Chart {
        self.live.chart()
    }
}
