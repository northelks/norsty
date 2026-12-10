//! The chart as a sequence: each column a token, the chart a string such as
//! `X7> O3< X5=`, decodable back into the same columns given the start level.
//!
//! A token is the column's kind and length in boxes, and how its end compares with the end
//! of the last column of the same kind: an X column's top against the last X top, an O
//! column's bottom against the last O bottom (`>` higher, `=` level, `<` lower, `.` the
//! first of its kind). Successive columns usually start one box from the end of the column
//! before (a 3-box reversal chart always does); when they do not, the token carries the step
//! (`X5~2`). Every token keeps the first and last bar of its column, so a sequence cut at a bar
//! holds only what was known then.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::construction::{Chart, Kind};

/// How a column's end compares with the last end of its kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Rel {
    First,
    Higher,
    Level,
    Lower,
}

impl Rel {
    const fn mark(self) -> char {
        match self {
            Self::First => '.',
            Self::Higher => '>',
            Self::Level => '=',
            Self::Lower => '<',
        }
    }
}

/// One column as a token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    pub kind: Kind,
    /// Boxes in the column.
    pub len: i64,
    /// Boxes from the end of the column before to this column's first box (1 as a rule).
    pub step: i64,
    pub rel: Rel,
    /// The first and last bar of the column.
    pub i0: usize,
    pub i1: usize,
}

impl Token {
    /// The token as text: `X7>`, `O3<`, or `X5~2=` when the step is not one box.
    #[must_use]
    pub fn text(&self) -> String {
        let k = match self.kind {
            Kind::X => 'X',
            Kind::O => 'O',
        };
        let step = if self.step == 1 { String::new() } else { format!("~{}", self.step) };
        format!("{k}{}{step}{}", self.len, self.rel.mark())
    }

    /// The token in the small alphabet of searches and odds: kind, length bucket and mark,
    /// such as `Xm>` (lengths: `s` up to 3 boxes, `m` 4 to 6, `l` 7 to 10, `h` above).
    #[must_use]
    pub fn letter(&self) -> String {
        let k = match self.kind {
            Kind::X => 'X',
            Kind::O => 'O',
        };
        let b = match self.len {
            ..=3 => 's',
            4..=6 => 'm',
            7..=10 => 'l',
            _ => 'h',
        };
        format!("{k}{b}{}", self.rel.mark())
    }
}

/// A chart as tokens, with what decoding needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    /// The low level of the first column.
    pub anchor: i64,
    pub tokens: Vec<Token>,
}

impl Sequence {
    /// The sequence of a chart.
    #[must_use]
    pub fn of(chart: &Chart) -> Self {
        let mut tokens = Vec::with_capacity(chart.columns.len());
        let (mut last_top, mut last_bottom): (Option<i64>, Option<i64>) = (None, None);
        for (k, c) in chart.columns.iter().enumerate() {
            let step = match k.checked_sub(1).map(|p| &chart.columns[p]) {
                None => 1,
                Some(prev) => match c.kind {
                    Kind::X => c.lo - prev.lo,
                    Kind::O => prev.hi - c.hi,
                },
            };
            let compare = |now: i64, before: Option<i64>| match before {
                None => Rel::First,
                Some(b) if now > b => Rel::Higher,
                Some(b) if now == b => Rel::Level,
                Some(_) => Rel::Lower,
            };
            let rel = match c.kind {
                Kind::X => compare(c.hi, last_top.replace(c.hi)),
                Kind::O => compare(c.lo, last_bottom.replace(c.lo)),
            };
            tokens.push(Token { kind: c.kind, len: c.size(), step, rel, i0: c.i0, i1: c.i1 });
        }
        Self { anchor: chart.columns.first().map_or(0, |c| c.lo), tokens }
    }

    /// The columns back as `(kind, lo, hi)`.
    #[must_use]
    pub fn columns(&self) -> Vec<(Kind, i64, i64)> {
        let mut out: Vec<(Kind, i64, i64)> = Vec::with_capacity(self.tokens.len());
        for t in &self.tokens {
            let col = match out.last() {
                None => (t.kind, self.anchor, self.anchor + t.len - 1),
                Some(&(_, plo, phi)) => match t.kind {
                    Kind::X => (t.kind, plo + t.step, plo + t.step + t.len - 1),
                    Kind::O => (t.kind, phi - t.step - t.len + 1, phi - t.step),
                },
            };
            out.push(col);
        }
        out
    }

    /// The tokens as text, separated by spaces.
    #[must_use]
    pub fn text(&self) -> String {
        self.tokens.iter().map(Token::text).collect::<Vec<_>>().join(" ")
    }

    /// The tokens in the small alphabet, separated by spaces (what `norsty grep` searches).
    #[must_use]
    pub fn letters(&self) -> String {
        self.tokens.iter().map(Token::letter).collect::<Vec<_>>().join(" ")
    }

    /// The tokens of the columns that had started by bar `bar`. The last of them may have
    /// grown after `bar`: for exact lengths as of a bar, take the sequence of the chart built
    /// on the bars up to it.
    #[must_use]
    pub fn started_by(&self, bar: usize) -> Vec<Token> {
        self.tokens.iter().copied().filter(|t| t.i0 <= bar).collect()
    }
}

/// A text record: a header line and the token string.
#[must_use]
pub fn record(header: &str, sequence: &Sequence) -> String {
    format!(">{header} anchor={}\n{}\n", sequence.anchor, sequence.text())
}

/// Counts of the next letter after each run of `k` letters, over many sequences: the
/// next-column odds of P&F.
#[must_use]
pub fn next_odds(
    sequences: &[Sequence],
    k: usize,
) -> BTreeMap<Vec<String>, BTreeMap<String, usize>> {
    let mut out: BTreeMap<Vec<String>, BTreeMap<String, usize>> = BTreeMap::new();
    for g in sequences {
        let letters: Vec<String> = g.tokens.iter().map(Token::letter).collect();
        for w in letters.windows(k + 1) {
            *out.entry(w[..k].to_vec()).or_default().entry(w[k].clone()).or_default() += 1;
        }
    }
    out
}

/// The box sizes of a box ladder: 0.5% to 8% in steps of √2.
pub const LADDER_BOXES: [f64; 9] = [0.5, 0.71, 1.0, 1.41, 2.0, 2.83, 4.0, 5.66, 8.0];

/// One symbol at several box sizes: a sequence per box, all on the same bars, so their
/// columns line up in time (the box ladder).
pub fn box_ladder(
    close: &[f64],
    boxes: &[f64],
    reversal: i64,
) -> Result<Vec<(f64, Sequence)>, crate::construction::BuildError> {
    boxes
        .iter()
        .map(|&b| {
            let s = crate::construction::Series { close, high: None, low: None, open: None };
            let chart = crate::construction::build(
                s,
                b,
                reversal,
                crate::construction::Method::Close,
                crate::construction::ScaleKind::Pct,
            )?;
            Ok((b, Sequence::of(&chart)))
        })
        .collect()
}

/// Columns in a shape window.
pub const WINDOW: usize = 16;

/// The dense shape vector of a window of columns: for each of the last
/// [`WINDOW`] columns, its direction times its share of the window's range, and where its
/// bottom and top sit in that range (0 to 1); missing columns at the front are zeros. The
/// vector is scale-free, so stretches of different symbols and boxes compare.
#[must_use]
pub fn shape(tokens: &[Token]) -> Vec<f32> {
    let cols: Vec<(i64, i64, bool)> = {
        // Levels relative to the window's first column, rebuilt from the tokens alone.
        let g = Sequence { anchor: 0, tokens: tokens.to_vec() };
        g.columns().into_iter().map(|(k, lo, hi)| (lo, hi, matches!(k, Kind::X))).collect()
    };
    let take = &cols[cols.len().saturating_sub(WINDOW)..];
    let lo = take.iter().map(|c| c.0).min().unwrap_or(0);
    let hi = take.iter().map(|c| c.1).max().unwrap_or(1);
    let range = (hi - lo + 1).max(1) as f32;
    let mut v = vec![0.0f32; WINDOW * 3];
    let pad = WINDOW - take.len();
    for (i, &(clo, chi, x)) in take.iter().enumerate() {
        let at = (pad + i) * 3;
        let sign = if x { 1.0 } else { -1.0 };
        v[at] = sign * (chi - clo + 1) as f32 / range;
        v[at + 1] = (clo - lo) as f32 / range;
        v[at + 2] = (chi - lo + 1) as f32 / range;
    }
    v
}

/// A token as a word the BM25 side keeps whole: kind, length bucket, mark (`x2u` is an X of
/// 4 to 6 boxes above the last X top). Marks: `u` higher, `e` level, `d` lower, `f` first.
#[must_use]
pub fn word(t: &Token) -> String {
    let k = match t.kind {
        Kind::X => 'x',
        Kind::O => 'o',
    };
    let b = match t.len {
        ..=3 => '1',
        4..=6 => '2',
        7..=10 => '3',
        _ => '4',
    };
    let m = match t.rel {
        Rel::First => 'f',
        Rel::Higher => 'u',
        Rel::Level => 'e',
        Rel::Lower => 'd',
    };
    format!("{k}{b}{m}")
}

/// The words of a window for the sparse side: every token and every pair of neighbours
/// (`x2uo1d`), so BM25 matches runs of events, not single columns.
#[must_use]
pub fn words(tokens: &[Token]) -> String {
    let ws: Vec<String> = tokens.iter().map(word).collect();
    let pairs = ws.windows(2).map(|p| format!("{}{}", p[0], p[1]));
    ws.iter().cloned().chain(pairs).collect::<Vec<_>>().join(" ")
}

/// The substitution score of two tokens: columns of different kinds do not
/// match; the same kind scores 3, one less per step between length buckets, one more when
/// the marks agree.
#[must_use]
pub fn substitution(a: &Token, b: &Token) -> i32 {
    if a.kind != b.kind {
        return -3;
    }
    let bucket = |t: &Token| match t.len {
        ..=3 => 0i32,
        4..=6 => 1,
        7..=10 => 2,
        _ => 3,
    };
    3 - (bucket(a) - bucket(b)).abs() + i32::from(a.rel == b.rel)
}

/// The gap penalty of an alignment step.
pub const GAP: i32 = 3;

/// The Smith-Waterman local alignment score of two token runs: the best
/// stretch where they agree, allowing a column more or less on either side.
#[must_use]
pub fn align(a: &[Token], b: &[Token]) -> i32 {
    let mut prev = vec![0i32; b.len() + 1];
    let mut row = vec![0i32; b.len() + 1];
    let mut best = 0;
    for ta in a {
        for (j, tb) in b.iter().enumerate() {
            let score =
                (prev[j] + substitution(ta, tb)).max(prev[j + 1] - GAP).max(row[j] - GAP).max(0);
            row[j + 1] = score;
            best = best.max(score);
        }
        std::mem::swap(&mut prev, &mut row);
    }
    best
}
