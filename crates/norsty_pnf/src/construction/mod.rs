//! The construction rules (book ch. 2): boxes, reversals, the four methods, log scale.

pub mod live;

use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-9;

/// Which prices of a bar build the chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    #[serde(rename = "close")]
    Close,
    /// The price in the column's direction first, then the reversal.
    #[serde(rename = "hl")]
    HighLow,
    /// The reversal is tested first (book ch. 2, B02-36).
    #[serde(rename = "lh")]
    LowHigh,
    /// Four prices a bar in an assumed order (B02-37, B02-38).
    #[serde(rename = "ohlc")]
    Ohlc,
}

impl Method {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "close" => Some(Self::Close),
            "hl" => Some(Self::HighLow),
            "lh" => Some(Self::LowHigh),
            "ohlc" => Some(Self::Ohlc),
            _ => None,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Close => "close",
            Self::HighLow => "hl",
            Self::LowHigh => "lh",
            Self::Ohlc => "ohlc",
        }
    }
}

/// Fixed points or a percentage (log) box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ScaleKind {
    Fixed,
    Pct,
}

/// Maps prices to box levels.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Scale {
    pub kind: ScaleKind,
    pub box_size: f64,
}

impl Scale {
    pub fn new(kind: ScaleKind, box_size: f64) -> Result<Self, BuildError> {
        if box_size.is_nan() || box_size <= 0.0 {
            return Err(BuildError::BadBox);
        }
        Ok(Self { kind, box_size })
    }

    pub fn level(&self, price: f64) -> f64 {
        match self.kind {
            ScaleKind::Fixed => price / self.box_size,
            ScaleKind::Pct => price.ln() / (self.box_size / 100.0).ln_1p(),
        }
    }

    pub fn price(&self, level: i64) -> f64 {
        match self.kind {
            ScaleKind::Fixed => level as f64 * self.box_size,
            ScaleKind::Pct => (level as f64 * (self.box_size / 100.0).ln_1p()).exp(),
        }
    }

    /// The highest level a rising price has filled.
    pub fn floor(&self, price: f64) -> i64 {
        (self.level(price) + EPS).floor() as i64
    }

    /// The lowest level a falling price has emptied.
    pub fn ceil(&self, price: f64) -> i64 {
        (self.level(price) - EPS).ceil() as i64
    }
}

/// X (rising) or O (falling).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    X,
    O,
}

impl Kind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::O => "O",
        }
    }
}

/// One column; `kind` is the direction of its latest move. `osb` marks a one-step-back
/// column (1-box charts): for an X column a single O at `lo`, for an O column a single X
/// at `hi`. `i0`, `i1`: the first and last bar that built it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Column {
    pub kind: Kind,
    pub lo: i64,
    pub hi: i64,
    pub i0: usize,
    pub i1: usize,
    pub osb: bool,
}

impl Column {
    pub const fn size(&self) -> i64 {
        self.hi - self.lo + 1
    }

    pub const fn is_x(&self) -> bool {
        matches!(self.kind, Kind::X)
    }

    /// Boxes from bottom to top as `(level, kind)`.
    pub fn marks(&self) -> Vec<(i64, Kind)> {
        let mut out: Vec<(i64, Kind)> = (self.lo..=self.hi).map(|l| (l, self.kind)).collect();
        if self.osb {
            match self.kind {
                Kind::X => out[0] = (self.lo, Kind::O),
                Kind::O => {
                    let n = out.len() - 1;
                    out[n] = (self.hi, Kind::X);
                }
            }
        }
        out
    }
}

/// A built chart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chart {
    pub scale: Scale,
    pub reversal: i64,
    pub method: Method,
    pub columns: Vec<Column>,
    /// For each column, the bar that first filled each box from `lo` up (the time and
    /// session of a box on the chart).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fills: Vec<Vec<usize>>,
}

impl Chart {
    /// The bar that filled box `level` of column `k`; the column's last bar if the chart
    /// keeps no fills or the level lies outside the column.
    #[must_use]
    pub fn fill_bar(&self, k: usize, level: i64) -> usize {
        let column = self.columns[k];
        usize::try_from(level - column.lo)
            .ok()
            .and_then(|i| self.fills.get(k).and_then(|f| f.get(i)).copied())
            .unwrap_or(column.i1)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BuildError {
    #[error("box size must be positive")]
    BadBox,
    #[error("reversal must be at least 1")]
    BadReversal,
    #[error("the {0} method needs {1}")]
    Missing(&'static str, &'static str),
    #[error("series lengths differ")]
    Lengths,
}

/// The four prices of a bar in the book's assumed order (B02-37); `rising` says the
/// current column is X, which decides a close exactly mid-range.
pub fn ohlc_sequence(o: f64, h: f64, low: f64, c: f64, rising: bool) -> [f64; 4] {
    let up_first = [o, h, low, c];
    let down_first = [o, low, h, c];
    if c > o {
        return down_first;
    }
    if c < o {
        return up_first;
    }
    let mid = (h + low) / 2.0;
    if c == low {
        return up_first;
    }
    if c == h {
        return down_first;
    }
    if c < mid {
        return up_first;
    }
    if c > mid {
        return down_first;
    }
    if rising { up_first } else { down_first }
}

/// The input series; `high`, `low`, `open` only where the method needs them.
#[derive(Debug, Clone, Copy, Default)]
pub struct Series<'a> {
    pub close: &'a [f64],
    pub high: Option<&'a [f64]>,
    pub low: Option<&'a [f64]>,
    pub open: Option<&'a [f64]>,
}

/// Builds a chart from whole series (see the module docs); the same steps as [`live::Live`]
/// takes bar by bar, so both give the same columns.
pub fn build(
    s: Series<'_>,
    box_size: f64,
    reversal: i64,
    method: Method,
    scale: ScaleKind,
) -> Result<Chart, BuildError> {
    let mut steps = Steps::new(Scale::new(scale, box_size)?, reversal, method)?;
    match method {
        Method::Ohlc => {
            let (Some(h), Some(l), Some(o)) = (s.high, s.low, s.open) else {
                return Err(BuildError::Missing("OHLC", "open, high, low and close"));
            };
            let n = s.close.len();
            if o.len() != n || h.len() != n || l.len() != n {
                return Err(BuildError::Lengths);
            }
            for i in 0..s.close.len() {
                steps.bar(i, Bar { open: o[i], high: h[i], low: l[i], close: s.close[i] });
            }
        }
        Method::HighLow | Method::LowHigh => {
            let (Some(h), Some(l)) = (s.high, s.low) else {
                return Err(BuildError::Missing("high/low", "high and low series"));
            };
            if h.len() != l.len() {
                return Err(BuildError::Lengths);
            }
            for i in 0..h.len() {
                steps.bar(i, Bar { open: h[i], high: h[i], low: l[i], close: l[i] });
            }
        }
        Method::Close => {
            for (i, &c) in s.close.iter().enumerate() {
                steps.bar(i, Bar { open: c, high: c, low: c, close: c });
            }
        }
    }
    Ok(steps.chart())
}

/// One bar's prices; a method reads only what it needs (close only: `close`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
}

/// Where the chart stands before its first column: the first price seen, waiting for a
/// move of one whole box away from it.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Start {
    Empty,
    Waiting { up: f64, down: f64, bar: usize },
    Started,
}

/// The construction rules as a state machine over prices: the batch [`build`] and the live
/// chart feed it the same way.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Steps {
    scale: Scale,
    reversal: i64,
    method: Method,
    start: Start,
    columns: Vec<Column>,
    /// For each column, the bar that first filled each box.
    fills: Vec<std::collections::BTreeMap<i64, usize>>,
    /// The last price fed (the OHLC order of a close exactly mid-range needs it).
    last: Option<f64>,
}

impl Steps {
    pub(crate) fn new(scale: Scale, reversal: i64, method: Method) -> Result<Self, BuildError> {
        if reversal < 1 {
            return Err(BuildError::BadReversal);
        }
        Ok(Self {
            scale,
            reversal,
            method,
            start: Start::Empty,
            columns: Vec::new(),
            fills: Vec::new(),
            last: None,
        })
    }

    /// Feeds bar `i` by the method's rules.
    pub(crate) fn bar(&mut self, i: usize, b: Bar) {
        match self.method {
            Method::Close => self.price(i, b.close, b.close, Order::DirectionFirst),
            Method::HighLow => self.price(i, b.high, b.low, Order::DirectionFirst),
            Method::LowHigh => self.price(i, b.high, b.low, Order::ReversalFirst),
            Method::Ohlc => {
                // Only a close exactly mid-range needs the column's direction; before the
                // first column the last price fed against this bar's open stands in for it.
                let rising = match self.columns.last() {
                    Some(column) => column.is_x(),
                    None => self.last.is_none_or(|p| p >= b.open),
                };
                for p in ohlc_sequence(b.open, b.high, b.low, b.close, rising) {
                    self.price(i, p, p, Order::DirectionFirst);
                }
            }
        }
    }

    fn price(&mut self, i: usize, up: f64, down: f64, order: Order) {
        self.last = Some(down);
        match self.start {
            Start::Empty => self.start = Start::Waiting { up, down, bar: i },
            Start::Waiting { up: up0, down: down0, bar: i0 } => {
                let sc = self.scale;
                let (up0, down0) = (sc.level(up0), sc.level(down0));
                let (rise, fall) = (sc.level(up) - up0, down0 - sc.level(down));
                let (rises, falls) = (rise >= 1.0 - EPS, fall >= 1.0 - EPS);
                // A bar that moves a box both ways opens the column of its larger move; an
                // exact tie waits for the next bar, so neither side is favoured (a flipped
                // chart opens the mirrored column).
                let first = match (rises, falls) {
                    (true, true) if rise > fall + EPS => Some(Kind::X),
                    (true, true) if fall > rise + EPS => Some(Kind::O),
                    (true, true) | (false, false) => None,
                    (true, false) => Some(Kind::X),
                    (false, true) => Some(Kind::O),
                };
                match first {
                    Some(Kind::X) => {
                        self.open_first(Kind::X, (up0 - EPS).ceil() as i64, sc.floor(up), i0, i);
                    }
                    Some(Kind::O) => {
                        self.open_first(
                            Kind::O,
                            sc.ceil(down),
                            (down0 + EPS).floor() as i64,
                            i0,
                            i,
                        );
                    }
                    None => {}
                }
            }
            Start::Started => self.extend_or_reverse(i, up, down, order),
        }
    }

    fn open_first(&mut self, kind: Kind, lo: i64, hi: i64, i0: usize, i: usize) {
        self.columns.push(Column { kind, lo, hi, i0, i1: i, osb: false });
        self.start = Start::Started;
        self.stamp(i);
    }

    fn extend_or_reverse(&mut self, i: usize, up: f64, down: f64, order: Order) {
        let Some(col) = self.columns.last().copied() else { return };
        let (top, bottom) = (self.scale.floor(up), self.scale.ceil(down));
        let reversal_first = order == Order::ReversalFirst;
        match col.kind {
            Kind::X => {
                let reverse = bottom <= col.hi - self.reversal;
                if reversal_first && reverse {
                    self.reverse_to(Kind::O, bottom, col.hi - 1, i);
                } else if top > col.hi {
                    if let Some(c) = self.columns.last_mut() {
                        c.hi = top;
                        c.i1 = i;
                    }
                    self.stamp(i);
                } else if reverse {
                    self.reverse_to(Kind::O, bottom, col.hi - 1, i);
                }
            }
            Kind::O => {
                let reverse = top >= col.lo + self.reversal;
                if reversal_first && reverse {
                    self.reverse_to(Kind::X, col.lo + 1, top, i);
                } else if bottom < col.lo {
                    if let Some(c) = self.columns.last_mut() {
                        c.lo = bottom;
                        c.i1 = i;
                    }
                    self.stamp(i);
                } else if reverse {
                    self.reverse_to(Kind::X, col.lo + 1, top, i);
                }
            }
        }
    }

    fn reverse_to(&mut self, kind: Kind, lo: i64, hi: i64, i: usize) {
        let Some(col) = self.columns.last_mut() else { return };
        if self.reversal == 1 && col.size() == 1 {
            // One-step-back: the box next to a lone mark is vacant, stay in the column.
            col.kind = kind;
            col.osb = true;
            col.i1 = i;
            match kind {
                Kind::X => col.hi = hi,
                Kind::O => col.lo = lo,
            }
        } else {
            self.columns.push(Column { kind, lo, hi, i0: i, i1: i, osb: false });
        }
        self.stamp(i);
    }

    /// Stamps bar `i` on the boxes of the last column that have none yet.
    fn stamp(&mut self, i: usize) {
        let Some(c) = self.columns.last() else { return };
        while self.fills.len() < self.columns.len() {
            self.fills.push(std::collections::BTreeMap::new());
        }
        if let Some(f) = self.fills.last_mut() {
            for l in c.lo..=c.hi {
                f.entry(l).or_insert(i);
            }
        }
    }

    /// The fills of column `k`, from its lowest box up.
    fn fills_of(&self, k: usize) -> Vec<usize> {
        let column = &self.columns[k];
        let fills = self.fills.get(k);
        (column.lo..=column.hi)
            .map(|level| fills.and_then(|f| f.get(&level)).copied().unwrap_or(column.i0))
            .collect()
    }

    /// Brings `chart` (this chart as it stood before the last bar) up to date: a bar changes
    /// only the last column or adds new ones, so the columns before `chart`'s last stay.
    pub(crate) fn refresh(&self, chart: &mut Chart) {
        let from = chart.columns.len().saturating_sub(1).min(self.columns.len());
        chart.columns.truncate(from);
        chart.fills.truncate(from);
        for k in from..self.columns.len() {
            chart.columns.push(self.columns[k]);
            chart.fills.push(self.fills_of(k));
        }
    }

    pub(crate) fn chart(&self) -> Chart {
        let fills = (0..self.columns.len()).map(|k| self.fills_of(k)).collect();
        Chart {
            scale: self.scale,
            reversal: self.reversal,
            method: self.method,
            columns: self.columns.clone(),
            fills,
        }
    }
}

/// Which of a bar's two prices is tested first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    /// The price in the column's direction first, then the reversal (close, high/low).
    DirectionFirst,
    /// The reversal first (low/high, book ch. 2).
    ReversalFirst,
}

/// The columns of a percent-box, high-low chart as prices: `(is X, lowest box, highest
/// box)`, the last `last` of them. What the Lab and `norsty view-data` draw; the Lab calls
/// it again on the bars up to the player's bar, so a column never shows boxes from later.
pub fn price_columns(
    close: &[f64],
    high: &[f64],
    low: &[f64],
    box_pct: f64,
    reversal: i64,
    last: usize,
) -> Vec<(bool, f64, f64)> {
    let s = Series { close, high: Some(high), low: Some(low), open: None };
    let Ok(ch) = build(s, box_pct, reversal, Method::HighLow, ScaleKind::Pct) else {
        return Vec::new();
    };
    let skip = ch.columns.len().saturating_sub(last);
    ch.columns
        .iter()
        .skip(skip)
        .map(|c| (c.is_x(), ch.scale.price(c.lo), ch.scale.price(c.hi)))
        .collect()
}
