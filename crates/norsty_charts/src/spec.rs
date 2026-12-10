//! The chart spec: what to draw, with no pixels in it.

use serde::{Deserialize, Serialize};

/// A chart: panels stacked top to bottom over one x axis.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Chart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// What one step of x is: a bar (`index`, labelled by `times`) or a P&F column.
    #[serde(default)]
    pub x: XKind,
    /// Epoch seconds of each x step (bars); empty hides the time axis.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub times: Vec<i64>,
    pub panels: Vec<Panel>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum XKind {
    #[default]
    Index,
    Columns,
}

/// One panel: its share of the height, its y scale and its marks.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Panel {
    #[serde(default = "one")]
    pub weight: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default)]
    pub y: YScale,
    /// Keep zero inside the y range.
    #[serde(default)]
    pub zero: bool,
    pub marks: Vec<Mark>,
}

fn one() -> f32 {
    1.0
}

impl Panel {
    pub fn new(marks: Vec<Mark>) -> Self {
        Self { weight: 1.0, label: None, y: YScale::default(), zero: false, marks }
    }
    #[must_use]
    pub fn weight(mut self, w: f32) -> Self {
        self.weight = w;
        self
    }
    #[must_use]
    pub fn label(mut self, l: impl Into<String>) -> Self {
        self.label = Some(l.into());
        self
    }
    #[must_use]
    pub fn fmt(mut self, f: YFmt) -> Self {
        self.y.fmt = f;
        self
    }
    #[must_use]
    pub fn zero(mut self) -> Self {
        self.zero = true;
        self
    }
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct YScale {
    /// A log scale (only when every value is positive; else linear).
    #[serde(default)]
    pub log: bool,
    #[serde(default)]
    pub fmt: YFmt,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YFmt {
    #[default]
    Price,
    Percent,
    Plain,
}

/// One thing drawn in a panel; x is the step index.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mark {
    Line {
        ys: Vec<f64>,
        role: Role,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Filled between the values and `base` (the panel's bottom when `None`).
    Area {
        ys: Vec<f64>,
        role: Role,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<f64>,
        #[serde(default = "area_alpha")]
        alpha: f32,
    },
    Candles {
        bars: Vec<Ohlc>,
    },
    /// Point & Figure columns (with `XKind::Columns`): X columns up, O columns down.
    Columns {
        cols: Vec<PnfColumn>,
        box_size: f64,
        #[serde(default)]
        log: bool,
    },
    Markers {
        points: Vec<Marker>,
    },
    HLine {
        y: f64,
        role: Role,
        #[serde(default)]
        dashed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Bars from zero, coloured by sign.
    Bars {
        ys: Vec<f64>,
    },
}

fn area_alpha() -> f32 {
    0.12
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Ohlc {
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
}

/// A P&F column: its direction and the prices of its lowest and highest box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PnfColumn {
    pub up: bool,
    pub lo: f64,
    pub hi: f64,
}

/// A trade or a signal at step `i`: a triangle up (buy) or down (sell).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Marker {
    pub i: usize,
    pub y: f64,
    pub up: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// A colour by meaning; each renderer maps roles to its theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Text,
    Dim,
    Grid,
    Up,
    Down,
    Accent,
    Bench,
    Alert,
    Agent,
    Series(u8),
}

impl Chart {
    /// Equity on top (with buy and hold when given) and the drawdown below.
    pub fn equity(eq: &[f64], bench: Option<&[f64]>, times: Vec<i64>) -> Self {
        let mut top = Vec::new();
        if let Some(b) = bench {
            top.push(Mark::Line {
                ys: b.to_vec(),
                role: Role::Bench,
                width: Some(1.0),
                label: Some("buy and hold".into()),
            });
        }
        top.push(Mark::Area { ys: eq.to_vec(), role: Role::Accent, base: None, alpha: 0.07 });
        top.push(Mark::Line {
            ys: eq.to_vec(),
            role: Role::Accent,
            width: Some(1.4),
            label: Some("equity".into()),
        });
        let mut peak = f64::MIN;
        let dd: Vec<f64> = eq
            .iter()
            .map(|v| {
                peak = peak.max(*v);
                if peak > 0.0 { v / peak - 1.0 } else { 0.0 }
            })
            .collect();
        Chart {
            title: None,
            x: XKind::Index,
            times,
            panels: vec![
                Panel::new(top).weight(0.72).fmt(YFmt::Plain),
                Panel::new(vec![Mark::Area {
                    ys: dd,
                    role: Role::Alert,
                    base: Some(0.0),
                    alpha: 0.35,
                }])
                .weight(0.28)
                .fmt(YFmt::Percent)
                .zero()
                .label("drawdown"),
            ],
        }
    }

    /// One panel of lines.
    pub fn lines(series: Vec<(Vec<f64>, Role)>, zero: bool) -> Self {
        let marks = series
            .into_iter()
            .map(|(ys, role)| Mark::Line { ys, role, width: None, label: None })
            .collect();
        let mut p = Panel::new(marks).fmt(YFmt::Plain);
        p.zero = zero;
        Chart { panels: vec![p], ..Default::default() }
    }

    /// The number of x steps.
    pub fn steps(&self) -> usize {
        let mut n = self.times.len();
        for p in &self.panels {
            for m in &p.marks {
                n = n.max(match m {
                    Mark::Line { ys, .. } | Mark::Area { ys, .. } | Mark::Bars { ys } => ys.len(),
                    Mark::Candles { bars } => bars.len(),
                    Mark::Columns { cols, .. } => cols.len(),
                    Mark::Markers { points } => points.iter().map(|p| p.i + 1).max().unwrap_or(0),
                    Mark::HLine { .. } => 0,
                });
            }
        }
        n
    }
}
