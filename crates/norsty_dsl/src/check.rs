//! The checker: S-expressions in, a typed [`Program`] out, or every error it found, each
//! with its place, what was expected and a hint an agent can act on (compiler in the loop).
//! It enforces what the grammar cannot: the order of forms, the ranges of numbers, the
//! types of values and the risk rules.

use norsty_pnf::Kind;
use norsty_pnf::patterns::Side;
use norsty_pnf::trendlines::Trend;
use serde::Serialize;

use crate::ast::{
    BoxSize, Boxes, Chart, Cmp, ColumnPattern, ColumnRef, Cond, Inform, Method, PatternName, Price,
    Program, Risk, Rule, Stop, Trigger,
};
use crate::syntax::{Node, Sexp, Span};

/// The most equity at risk on one entry a program may ask for, percent. The hard limits in
/// Rust (`norsty_orders`) may be tighter; a program only tightens them.
pub const MAX_RISK_PCT: f64 = 1.0;
/// The most symbols a program may hold at once.
pub const MAX_POSITIONS: u32 = 10;
/// How far back a column reference may reach.
pub const MAX_BACK: i64 = 20;
/// The longest token pattern.
pub const MAX_SEQ: usize = 12;

/// One problem in a program.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Diagnostic {
    pub span: Span,
    pub message: String,
    /// What would have been right here, in the language's words.
    pub expected: Option<String>,
    pub hint: Option<String>,
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{} {}", self.span.line, self.span.column, self.message)?;
        if let Some(expected) = &self.expected {
            write!(f, "; expected {expected}")?;
        }
        if let Some(hint) = &self.hint {
            write!(f, "; hint: {hint}")?;
        }
        Ok(())
    }
}

struct Checker {
    errors: Vec<Diagnostic>,
    /// The informing charts declared so far, for the conditions that name them.
    informs: Vec<String>,
    /// The benchmark declared by `(relative "SYMBOL")`, for the conditions that read it.
    relative: Option<String>,
}

/// The parts of a list after its head, or an error at the node.
type Parts<'a> = Option<&'a [Sexp]>;

impl Checker {
    fn error(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(Diagnostic { span, message: message.into(), expected: None, hint: None });
    }

    fn expect(&mut self, span: Span, message: impl Into<String>, expected: &str, hint: &str) {
        self.errors.push(Diagnostic {
            span,
            message: message.into(),
            expected: Some(expected.to_owned()),
            hint: (!hint.is_empty()).then(|| hint.to_owned()),
        });
    }

    /// The arguments of `(head ...)`, checking the head and their count.
    fn form<'a>(
        &mut self,
        s: &'a Sexp,
        head: &str,
        count: std::ops::RangeInclusive<usize>,
    ) -> Parts<'a> {
        let Some(items) = s.items() else {
            self.expect(
                s.span,
                format!("a bare {} where a form goes", describe(s)),
                &format!("({head} ...)"),
                "",
            );
            return None;
        };
        if s.head() != Some(head) {
            self.expect(
                s.span,
                format!("{} where ({head} ...) goes", describe(s)),
                &format!("({head} ...)"),
                "the forms of a strategy come in the order version, chart, entry, exit, stop, risk",
            );
            return None;
        }
        let args = &items[1..];
        if !count.contains(&args.len()) {
            let want = if count.start() == count.end() {
                format!("{}", count.start())
            } else if *count.end() == usize::MAX {
                format!("at least {}", count.start())
            } else {
                format!("{} to {}", count.start(), count.end())
            };
            self.expect(
                s.span,
                format!("({head} ...) takes {want} parts, not {}", args.len()),
                &format!("{want} parts"),
                "",
            );
            return None;
        }
        Some(args)
    }

    fn number(&mut self, s: &Sexp, what: &str) -> Option<f64> {
        let value = s.atom().and_then(|a| a.parse::<f64>().ok()).filter(|v| v.is_finite());
        if value.is_none() {
            self.expect(
                s.span,
                format!("{what} must be a number, not {}", describe(s)),
                "a number such as 1 or 0.5",
                "",
            );
        }
        value
    }

    fn integer(&mut self, s: &Sexp, what: &str) -> Option<i64> {
        let value = s.atom().and_then(|a| a.parse::<i64>().ok());
        if value.is_none() {
            self.expect(
                s.span,
                format!("{what} must be a whole number, not {}", describe(s)),
                "a whole number",
                "",
            );
        }
        value
    }

    fn within<T: PartialOrd + std::fmt::Display + Copy>(
        &mut self,
        span: Span,
        what: &str,
        v: T,
        lo: T,
        hi: T,
    ) -> Option<T> {
        if v < lo || v > hi {
            self.expect(span, format!("{what} {v} is out of range"), &format!("{lo} to {hi}"), "");
            return None;
        }
        Some(v)
    }

    fn kind(&mut self, s: &Sexp) -> Option<Kind> {
        match s.atom() {
            Some("X") => Some(Kind::X),
            Some("O") => Some(Kind::O),
            _ => {
                self.expect(s.span, format!("{} is not a column kind", describe(s)), "X or O", "");
                None
            }
        }
    }

    fn program(&mut self, s: &Sexp) -> Option<Program> {
        let args = self.form(s, "strategy", 6..=usize::MAX)?;
        let name = match &args[0].node {
            Node::Str(name) if valid_name(name) => Some(name.clone()),
            Node::Str(_) | Node::Atom(_) | Node::List(_) => {
                self.expect(
                    args[0].span,
                    "a strategy's name is a quoted lowercase word",
                    "a name such as \"pnf-trend\"",
                    "letters, digits and dashes, lowercase",
                );
                None
            }
        };
        let version = self.version(&args[1]);
        let chart = self.chart(&args[2]);
        let informs = args[3..]
            .iter()
            .take_while(|a| matches!(a.head(), Some("inform" | "relative")))
            .count();
        let (risk_at, stop_at) = (args.len() - 1, args.len() - 2);
        let entry_at = 3 + informs;
        if entry_at + 2 > args.len() {
            self.expect(
                s.span,
                "a strategy with no entry after its informing charts",
                "(entry long ...), then the exits, the stop and the risk",
                "",
            );
            return None;
        }
        let mut inform: Vec<Option<Inform>> = Vec::new();
        let mut relative_ok = true;
        for declared in &args[3..entry_at] {
            if declared.head() == Some("relative") {
                relative_ok &= self.relative(declared);
            } else {
                inform.push(self.inform(declared));
            }
        }
        let entry = self.entry(&args[entry_at]);
        let exits: Vec<Option<Rule>> =
            args[entry_at + 1..stop_at].iter().map(|e| self.exit(e)).collect();
        let inform: Option<Vec<Inform>> = inform.into_iter().collect();
        let stop = self.stop(&args[stop_at]);
        let risk = self.risk(&args[risk_at]);
        let exits: Option<Vec<Rule>> = exits.into_iter().collect();
        if !relative_ok {
            return None;
        }
        Some(Program {
            name: name?,
            version: version?,
            chart: chart?,
            inform: inform?,
            relative: self.relative.clone(),
            entry: entry?,
            exits: exits?,
            stop: stop?,
            risk: risk?,
        })
    }

    fn version(&mut self, s: &Sexp) -> Option<u32> {
        let args = self.form(s, "version", 1..=1)?;
        let v = self.integer(&args[0], "a version")?;
        let v = self.within(args[0].span, "a version", v, 1, i64::from(u32::MAX))?;
        u32::try_from(v).ok()
    }

    /// `(relative "SPY")`: the benchmark of the program's relative-strength chart, once.
    fn relative(&mut self, s: &Sexp) -> bool {
        let Some(args) = self.form(s, "relative", 1..=1) else { return false };
        let symbol = match &args[0].node {
            Node::Str(symbol)
                if !symbol.is_empty()
                    && symbol.len() <= 10
                    && symbol.chars().all(|c| c.is_ascii_uppercase() || c == '.' || c == '-') =>
            {
                symbol.clone()
            }
            Node::Str(_) | Node::Atom(_) | Node::List(_) => {
                self.expect(
                    args[0].span,
                    format!("{} where a benchmark's ticker goes", describe(&args[0])),
                    "a quoted ticker such as \"SPY\"",
                    "uppercase letters",
                );
                return false;
            }
        };
        if self.relative.is_some() {
            self.expect(s.span, "a second benchmark", "one (relative \"SYMBOL\")", "");
            return false;
        }
        self.relative = Some(symbol);
        true
    }

    fn inform(&mut self, s: &Sexp) -> Option<Inform> {
        let args = self.form(s, "inform", 4..=4)?;
        let name = match &args[0].node {
            Node::Str(name) if valid_name(name) => name.clone(),
            Node::Str(_) | Node::Atom(_) | Node::List(_) => {
                self.expect(
                    args[0].span,
                    "an informing chart's name is a quoted lowercase word",
                    "a name such as \"fine\"",
                    "",
                );
                return None;
            }
        };
        if self.informs.contains(&name) {
            self.expect(
                args[0].span,
                format!("a second informing chart named \"{name}\""),
                "a name not used yet",
                "",
            );
            return None;
        }
        self.informs.push(name.clone());
        let chart = self.drawing(&args[1..])?;
        Some(Inform { name, chart })
    }

    fn chart(&mut self, s: &Sexp) -> Option<Chart> {
        let args = self.form(s, "chart", 3..=3)?;
        self.drawing(args)
    }

    /// A box, a reversal and a method.
    fn drawing(&mut self, args: &[Sexp]) -> Option<Chart> {
        let box_size = self.box_size(&args[0]);
        let reversal = self.form(&args[1], "reversal", 1..=1).and_then(|a| {
            let r = self.integer(&a[0], "a reversal")?;
            self.within(a[0].span, "a reversal", r, 1, 5)
        });
        let method = self.form(&args[2], "method", 1..=1).and_then(|a| match a[0].atom() {
            Some("close") => Some(Method::Close),
            Some("high-low") => Some(Method::HighLow),
            _ => {
                self.expect(
                    a[0].span,
                    format!("{} is not a method", describe(&a[0])),
                    "close or high-low",
                    "",
                );
                None
            }
        });
        Some(Chart { box_size: box_size?, reversal: reversal?, method: method? })
    }

    fn box_size(&mut self, s: &Sexp) -> Option<BoxSize> {
        match s.head() {
            Some("box-pct") => {
                let a = self.form(s, "box-pct", 1..=1)?;
                let v = self.number(&a[0], "a box")?;
                self.within(a[0].span, "a box in percent", v, 0.1, 20.0).map(BoxSize::Percent)
            }
            Some("box-points") => {
                let a = self.form(s, "box-points", 1..=1)?;
                let v = self.number(&a[0], "a box")?;
                if v > 0.0 {
                    Some(BoxSize::Points(v))
                } else {
                    self.expect(a[0].span, "a box must be above zero", "a positive number", "");
                    None
                }
            }
            _ => {
                self.expect(s.span, format!("{} where the box goes", describe(s)), "(box-pct N) or (box-points N)", "a box is fixed for the whole chart: one that moved with volatility would redraw past columns");
                None
            }
        }
    }

    fn entry(&mut self, s: &Sexp) -> Option<Rule> {
        let args = self.form(s, "entry", 2..=3)?;
        if args[0].atom() != Some("long") {
            self.expect(
                args[0].span,
                format!("{} is not a side to enter", describe(&args[0])),
                "long",
                "the language enters long only",
            );
            return None;
        }
        let trigger = self.trigger(&args[1])?;
        let fits = matches!(
            trigger,
            Trigger::Signal { side: Side::Buy, patterns: _ } | Trigger::Column(Kind::X)
        );
        if !fits {
            self.expect(
                args[1].span,
                "a long entry on a falling trigger",
                "(on-signal buy ...) or (on-column X)",
                "",
            );
            return None;
        }
        let when = args.get(2).map(|w| self.when(w));
        Some(Rule { trigger, when: when.flatten_some()?, span: s.span })
    }

    fn exit(&mut self, s: &Sexp) -> Option<Rule> {
        let args = self.form(s, "exit", 1..=2)?;
        let trigger = self.trigger(&args[0])?;
        let fits = matches!(
            trigger,
            Trigger::Signal { side: Side::Sell, patterns: _ }
                | Trigger::Column(Kind::O)
                | Trigger::Target
                | Trigger::AfterColumns(_)
                | Trigger::LineBreak
        );
        if !fits {
            self.expect(
                args[0].span,
                "a long's exit on a rising trigger",
                "(on-signal sell ...), (on-column O), (on-target), (after-columns N) or (on-line-break)",
                "",
            );
            return None;
        }
        let when = args.get(1).map(|w| self.when(w));
        Some(Rule { trigger, when: when.flatten_some()?, span: s.span })
    }

    fn trigger(&mut self, s: &Sexp) -> Option<Trigger> {
        match s.head() {
            Some("on-signal") => {
                let a = self.form(s, "on-signal", 2..=2)?;
                let side = match a[0].atom() {
                    Some("buy") => Some(Side::Buy),
                    Some("sell") => Some(Side::Sell),
                    _ => {
                        self.expect(
                            a[0].span,
                            format!("{} is not a side", describe(&a[0])),
                            "buy or sell",
                            "",
                        );
                        None
                    }
                };
                let patterns = self.patterns(&a[1]);
                Some(Trigger::Signal { side: side?, patterns: patterns? })
            }
            Some("on-column") => {
                let a = self.form(s, "on-column", 1..=1)?;
                self.kind(&a[0]).map(Trigger::Column)
            }
            Some("on-target") => self.form(s, "on-target", 0..=0).map(|_| Trigger::Target),
            Some("on-line-break") => {
                self.form(s, "on-line-break", 0..=0).map(|_| Trigger::LineBreak)
            }
            Some("after-columns") => {
                let a = self.form(s, "after-columns", 1..=1)?;
                let n = self.integer(&a[0], "a count of columns")?;
                let n = self.within(a[0].span, "a count of columns", n, 1, 500)?;
                u32::try_from(n).ok().map(Trigger::AfterColumns)
            }
            _ => {
                self.expect(
                    s.span,
                    format!("{} where a trigger goes", describe(s)),
                    "(on-signal buy|sell (pattern ...)), (on-column X|O), or for an exit (on-target), (after-columns N), (on-line-break)",
                    "",
                );
                None
            }
        }
    }

    fn patterns(&mut self, s: &Sexp) -> Option<Vec<PatternName>> {
        let a = self.form(s, "pattern", 1..=usize::MAX)?;
        let mut out = Vec::new();
        for p in a {
            match PatternName::ALL.iter().find(|(name, _)| Some(*name) == p.atom()) {
                Some((_, name)) if !out.contains(name) => out.push(*name),
                Some(_) => self.error(p.span, format!("{} is named twice", describe(p))),
                None => self.expect(
                    p.span,
                    format!("{} is not a pattern", describe(p)),
                    &pattern_names(),
                    "",
                ),
            }
        }
        (out.len() == a.len()).then_some(out)
    }

    fn when(&mut self, s: &Sexp) -> Option<Cond> {
        let a = self.form(s, "when", 1..=1)?;
        self.cond(&a[0])
    }

    fn cond(&mut self, s: &Sexp) -> Option<Cond> {
        let head = s.head().unwrap_or("");
        match head {
            "and" | "or" => {
                let a = self.form(s, head, 2..=usize::MAX)?;
                let parts: Vec<Option<Cond>> = a.iter().map(|c| self.cond(c)).collect();
                let parts: Vec<Cond> = parts.into_iter().collect::<Option<_>>()?;
                Some(if head == "and" { Cond::And(parts) } else { Cond::Or(parts) })
            }
            "not" => {
                let a = self.form(s, "not", 1..=1)?;
                self.cond(&a[0]).map(|c| Cond::Not(Box::new(c)))
            }
            ">" | "<" | ">=" | "<=" | "=" => {
                let a = self.form(s, head, 2..=2)?;
                let cmp = match head {
                    ">" => Cmp::Gt,
                    "<" => Cmp::Lt,
                    ">=" => Cmp::Ge,
                    "<=" => Cmp::Le,
                    _ => Cmp::Eq,
                };
                match (type_of(&a[0]), type_of(&a[1])) {
                    (Type::Price, Type::Price) => {
                        let (l, r) = (self.price(&a[0]), self.price(&a[1]));
                        Some(Cond::ComparePrices(cmp, l?, r?))
                    }
                    (Type::Boxes, Type::Boxes) => {
                        let (l, r) = (self.boxes(&a[0]), self.boxes(&a[1]));
                        Some(Cond::CompareBoxes(cmp, l?, r?))
                    }
                    (Type::Price, Type::Boxes) | (Type::Boxes, Type::Price) => {
                        self.expect(s.span, "a price compared with a count of boxes", "two prices or two counts of boxes", "move a price by boxes with (+ PRICE (boxes N)), or compare column lengths with (len (col X -1))");
                        None
                    }
                    (Type::Unknown, _) | (_, Type::Unknown) => {
                        self.operand(&a[0]);
                        self.operand(&a[1]);
                        None
                    }
                }
            }
            "above-trend-line" => self.form(s, head, 0..=0).map(|_| Cond::AboveTrendLine),
            "below-trend-line" => self.form(s, head, 0..=0).map(|_| Cond::BelowTrendLine),
            "match" => {
                let a = self.form(s, "match", 1..=1)?;
                self.seq(&a[0]).map(Cond::Match)
            }
            "major" => self.form(s, head, 0..=0).map(|_| Cond::Major),
            "fulcrum" => self.form(s, head, 0..=0).map(|_| Cond::Fulcrum),
            "parabolic-up" => self.form(s, head, 0..=0).map(|_| Cond::ParabolicUp),
            "squeeze" => self.form(s, head, 0..=0).map(|_| Cond::Squeeze),
            "low-risk" => self.form(s, head, 0..=0).map(|_| Cond::LowRisk),
            "averages-up" => {
                let a = self.form(s, head, 2..=2)?;
                let fast = self.integer(&a[0], "a fast average's columns");
                let slow = self.integer(&a[1], "a slow average's columns");
                let fast = self.within(a[0].span, "a fast average's columns", fast?, 1, 100)?;
                let slow = self.within(a[1].span, "a slow average's columns", slow?, 2, 200)?;
                if fast >= slow {
                    self.expect(
                        a[1].span,
                        format!("a slow average of {slow} columns against a fast one of {fast}"),
                        "more columns than the fast one",
                        "",
                    );
                    return None;
                }
                Some(Cond::AveragesUp(u32::try_from(fast).ok()?, u32::try_from(slow).ok()?))
            }
            "count-cluster" => {
                let a = self.form(s, head, 1..=1)?;
                let pct = self.number(&a[0], "a percent")?;
                self.within(a[0].span, "a cluster's width in percent", pct, 0.1, 20.0)
                    .map(Cond::CountCluster)
            }
            "rs-buy" | "rs-sell" | "rs-rising" => {
                self.form(s, head, 0..=0)?;
                if self.relative.is_none() {
                    self.expect(
                        s.span,
                        format!("({head}) with no benchmark"),
                        "a benchmark declared first",
                        "add (relative \"SPY\") after the chart",
                    );
                    return None;
                }
                Some(match head {
                    "rs-buy" => Cond::RelativeSignal(Side::Buy),
                    "rs-sell" => Cond::RelativeSignal(Side::Sell),
                    _ => Cond::RelativeRising,
                })
            }
            "trend-up" | "trend-down" => {
                let a = self.form(s, head, 1..=1)?;
                let Node::Str(name) = &a[0].node else {
                    self.expect(
                        a[0].span,
                        format!("{} where a chart's name goes", describe(&a[0])),
                        "the quoted name of an informing chart",
                        "",
                    );
                    return None;
                };
                if !self.informs.contains(name) {
                    let declared = if self.informs.is_empty() {
                        "none is declared: add (inform \"NAME\" (box-pct N) (reversal N) (method close)) after the chart".to_owned()
                    } else {
                        format!(
                            "declared: {}",
                            self.informs
                                .iter()
                                .map(|n| format!("\"{n}\""))
                                .collect::<Vec<_>>()
                                .join(", ")
                        )
                    };
                    self.expect(
                        a[0].span,
                        format!("no informing chart named \"{name}\""),
                        "the name of an informing chart",
                        &declared,
                    );
                    return None;
                }
                let trend = if head == "trend-up" { Trend::Bull } else { Trend::Bear };
                Some(Cond::InformTrend(name.clone(), trend))
            }
            "level-held" | "line-strength" => {
                let a = self.form(s, head, 1..=1)?;
                let n = self.integer(&a[0], "a count")?;
                let n = u32::try_from(self.within(a[0].span, "a count", n, 1, 100)?).ok()?;
                Some(if head == "level-held" { Cond::LevelHeld(n) } else { Cond::LineStrength(n) })
            }
            "counter-hit-rate" => {
                let a = self.form(s, head, 1..=1)?;
                let r = self.number(&a[0], "a share")?;
                if (0.0..=1.0).contains(&r) {
                    Some(Cond::CounterHitRate(r))
                } else {
                    self.expect(a[0].span, format!("a share of {r}"), "a number from 0 to 1", "");
                    None
                }
            }
            "min-reward-risk" => {
                let a = self.form(s, "min-reward-risk", 1..=1)?;
                let r = self.number(&a[0], "a reward over risk")?;
                if (0.1..=100.0).contains(&r) {
                    Some(Cond::MinRewardRisk(r))
                } else {
                    self.expect(
                        a[0].span,
                        format!("a reward over risk of {r}"),
                        "a number from 0.1 to 100",
                        "",
                    );
                    None
                }
            }
            _ => {
                self.expect(s.span, format!("{} is not a condition", describe(s)), "(and ...), (or ...), (not ...), a comparison, (above-trend-line), (below-trend-line), (match (seq ...)), (min-reward-risk N), (level-held N), (major), (fulcrum), (line-strength N), (counter-hit-rate X) or (parabolic-up)", "");
                None
            }
        }
    }

    /// Reports an operand's own errors when the comparison cannot be typed.
    fn operand(&mut self, s: &Sexp) {
        match type_of(s) {
            Type::Price => {
                self.price(s);
            }
            Type::Boxes => {
                self.boxes(s);
            }
            Type::Unknown => {
                self.expect(s.span, format!("{} is neither a price nor a count of boxes", describe(s)), "(close), (high COL), (low COL), (+ PRICE BOXES), (- PRICE BOXES), (boxes N) or (len COL)", "");
            }
        }
    }

    fn seq(&mut self, s: &Sexp) -> Option<Vec<ColumnPattern>> {
        let a = self.form(s, "seq", 1..=MAX_SEQ)?;
        let mut out = Vec::new();
        let mut previous: Option<Kind> = None;
        for p in a {
            let Some(parts) = p.items().filter(|i| i.len() == 2) else {
                self.expect(
                    p.span,
                    format!("{} is not a column pattern", describe(p)),
                    "(X 4..8) or (O 3..)",
                    "",
                );
                return None;
            };
            let kind = self.kind(&parts[0])?;
            if previous == Some(kind) {
                self.expect(
                    p.span,
                    "two columns of the same kind in a row",
                    "X and O in turn",
                    "P&F columns alternate",
                );
                return None;
            }
            previous = Some(kind);
            let (min, max) = self.range(&parts[1])?;
            out.push(ColumnPattern { kind, min, max });
        }
        Some(out)
    }

    fn range(&mut self, s: &Sexp) -> Option<(i64, Option<i64>)> {
        let parsed = s.atom().and_then(|a| {
            let (lo, hi) = a.split_once("..")?;
            let lo: i64 = lo.parse().ok()?;
            let hi: Option<i64> = if hi.is_empty() { None } else { Some(hi.parse().ok()?) };
            Some((lo, hi))
        });
        match parsed {
            Some((lo, hi)) if lo >= 1 && hi.is_none_or(|h| h >= lo) => Some((lo, hi)),
            Some(_) => {
                self.expect(
                    s.span,
                    "a range must start at 1 or more and not end below its start",
                    "a range such as 4..8 or 5..",
                    "",
                );
                None
            }
            None => {
                self.expect(
                    s.span,
                    format!("{} is not a range of boxes", describe(s)),
                    "a range such as 4..8 or 5..",
                    "",
                );
                None
            }
        }
    }

    fn column(&mut self, s: &Sexp) -> Option<ColumnRef> {
        let a = self.form(s, "col", 2..=2)?;
        let kind = self.kind(&a[0]);
        let back = self.integer(&a[1], "a column's place")?;
        if back >= 0 {
            self.expect(
                a[1].span,
                "a column is counted back from the current one",
                "-1 (the most recent) to -20",
                "",
            );
            return None;
        }
        let back = self.within(a[1].span, "a column's place", back, -MAX_BACK, -1)?;
        Some(ColumnRef { kind: kind?, back: usize::try_from(back.unsigned_abs()).ok()? })
    }

    fn price(&mut self, s: &Sexp) -> Option<Price> {
        match s.head() {
            Some("close") => self.form(s, "close", 0..=0).map(|_| Price::Close),
            Some("high") => {
                let a = self.form(s, "high", 1..=1)?;
                self.column(&a[0]).map(Price::High)
            }
            Some("low") => {
                let a = self.form(s, "low", 1..=1)?;
                self.column(&a[0]).map(Price::Low)
            }
            Some(op @ ("+" | "-")) => {
                let a = self.form(s, op, 2..=2)?;
                if type_of(&a[1]) == Type::Price {
                    self.expect(
                        a[1].span,
                        "a price added to a price",
                        "a count of boxes: (boxes N) or (len COL)",
                        "prices move by boxes of the chart: (- (low (col O -1)) (boxes 1))",
                    );
                    return None;
                }
                let (p, b) = (self.price(&a[0]), self.boxes(&a[1]));
                let (p, b) = (Box::new(p?), b?);
                Some(if op == "+" { Price::Plus(p, b) } else { Price::Minus(p, b) })
            }
            _ => {
                let hint = if type_of(s) == Type::Boxes {
                    "this is a count of boxes; a price is (close), (high COL) or (low COL)"
                } else {
                    ""
                };
                self.expect(
                    s.span,
                    format!("{} is not a price", describe(s)),
                    "(close), (high COL), (low COL), (+ PRICE BOXES) or (- PRICE BOXES)",
                    hint,
                );
                None
            }
        }
    }

    fn boxes(&mut self, s: &Sexp) -> Option<Boxes> {
        match s.head() {
            Some("boxes") => {
                let a = self.form(s, "boxes", 1..=1)?;
                let n = self.integer(&a[0], "a count of boxes")?;
                self.within(a[0].span, "a count of boxes", n, 0, 100).map(Boxes::Count)
            }
            Some("len") => {
                let a = self.form(s, "len", 1..=1)?;
                self.column(&a[0]).map(Boxes::Length)
            }
            _ => {
                let hint = if type_of(s) == Type::Price {
                    "this is a price; a count of boxes is (boxes N) or (len COL)"
                } else {
                    "a bare number is not a count: write (boxes N)"
                };
                self.expect(
                    s.span,
                    format!("{} is not a count of boxes", describe(s)),
                    "(boxes N) or (len COL)",
                    hint,
                );
                None
            }
        }
    }

    fn stop(&mut self, s: &Sexp) -> Option<Stop> {
        let Some(a) = self.form(s, "stop", 1..=2) else {
            if matches!(s.head(), Some("risk" | "exit"))
                && let Some(last) = self.errors.last_mut()
            {
                last.hint =
                    Some("every strategy needs (stop (initial PRICE)) before (risk ...)".into());
            }
            return None;
        };
        let initial = self.form(&a[0], "initial", 1..=1).and_then(|i| self.price(&i[0]));
        let trail = match a.get(1) {
            None => Some(None),
            Some(t) => self.form(t, "trail", 2..=2).and_then(|t| {
                let on = self.form(&t[0], "on-column", 1..=1).and_then(|o| self.kind(&o[0]));
                let price = self.price(&t[1]);
                if on == Some(Kind::O) {
                    self.expect(
                        t[0].span,
                        "a long's stop trailing on O columns",
                        "(on-column X)",
                        "the stop of a long moves up as new X columns start",
                    );
                    return None;
                }
                Some(Some((on?, price?)))
            }),
        };
        Some(Stop { initial: initial?, trail: trail? })
    }

    fn risk(&mut self, s: &Sexp) -> Option<Risk> {
        let a = self.form(s, "risk", 2..=2)?;
        let pct = self.form(&a[0], "max-risk-pct", 1..=1).and_then(|p| {
            let v = self.number(&p[0], "max-risk-pct")?;
            if v <= 0.0 || v > MAX_RISK_PCT {
                self.expect(
                    p[0].span,
                    format!("max-risk-pct {v} is out of range"),
                    &format!("above 0 and at most {MAX_RISK_PCT}"),
                    "a program may only tighten the hard limits",
                );
                return None;
            }
            Some(v)
        });
        let positions = self.form(&a[1], "max-positions", 1..=1).and_then(|p| {
            let v = self.integer(&p[0], "max-positions")?;
            let v = self.within(p[0].span, "max-positions", v, 1, i64::from(MAX_POSITIONS))?;
            u32::try_from(v).ok()
        });
        Some(Risk { max_risk_pct: pct?, max_positions: positions? })
    }
}

/// `Option<Option<T>>` from an optional part that may have failed: `None` when it failed.
trait FlattenSome<T> {
    fn flatten_some(self) -> Option<Option<T>>;
}

impl<T> FlattenSome<T> for Option<Option<T>> {
    fn flatten_some(self) -> Option<Option<T>> {
        match self {
            None => Some(None),
            Some(Some(v)) => Some(Some(v)),
            Some(None) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Type {
    Price,
    Boxes,
    Unknown,
}

fn type_of(s: &Sexp) -> Type {
    match s.head() {
        Some("close" | "high" | "low" | "+" | "-") => Type::Price,
        Some("boxes" | "len") => Type::Boxes,
        _ => Type::Unknown,
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !name.starts_with('-')
}

fn pattern_names() -> String {
    PatternName::ALL.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
}

fn describe(s: &Sexp) -> String {
    match &s.node {
        Node::Atom(a) => format!("`{a}`"),
        Node::Str(text) => format!("the string \"{text}\""),
        Node::List(_) => match s.head() {
            Some(h) => format!("({h} ...)"),
            None => "a list".to_owned(),
        },
    }
}

/// Checks a read program.
pub fn check(s: &Sexp) -> Result<Program, Vec<Diagnostic>> {
    let mut checker = Checker { errors: Vec::new(), informs: Vec::new(), relative: None };
    let program = checker.program(s);
    match program {
        Some(p) if checker.errors.is_empty() => Ok(p),
        Some(_) | None => {
            if checker.errors.is_empty() {
                checker.error(s.span, "the program did not check");
            }
            Err(checker.errors)
        }
    }
}
