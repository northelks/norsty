//! The blind chart: what a function may see of a chart as of a bar.

use norsty_pnf::patterns::{self, Pattern, Rules, Side};
use norsty_pnf::sequence::Sequence;
use norsty_pnf::trendlines::{Trend, main_at, main_lines};
use norsty_pnf::{Chart, Method, ScaleKind};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A chart without its symbol, dates or prices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct BlindChart {
    /// The box in hundredths of a percent (100 = 1%).
    pub box_bp: u32,
    pub reversal: i64,
    /// The last columns as tokens, oldest first; the last one may still grow.
    pub tokens: Vec<String>,
    /// The book's events of the last columns: (columns back from the current one, the
    /// pattern, the side).
    pub events: Vec<(usize, String, String)>,
    /// `bull`, `bear` or `none`: the main 45° line standing at the bar.
    pub trend: String,
    /// Stretches of other charts most like this one's last finished stretch, as known at
    /// the bar (plan A2r.3): context for the reader, not a forecast.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analogues: Vec<Analogue>,
}

/// A stretch of another chart, without its symbol or dates, and what followed it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Analogue {
    /// Its columns as tokens, oldest first.
    pub tokens: Vec<String>,
    /// The close twenty bars after it against the close then, in hundredths of a percent;
    /// `None` when that was not yet known at the bar.
    pub followed_bp: Option<i64>,
}

/// The chart of `closes` (all known at the bar: the caller cuts them), 1% x 3 by default.
#[must_use]
pub fn chart(closes: &[f64], box_pct: f64, reversal: i64) -> Option<Chart> {
    let s = norsty_pnf::Series { close: closes, high: None, low: None, open: None };
    norsty_pnf::build(s, box_pct, reversal, Method::Close, ScaleKind::Pct).ok()
}

/// The basic signals: double, triple and multiple tops and bottoms.
#[must_use]
pub const fn basic(p: Pattern) -> bool {
    matches!(p, Pattern::Double | Pattern::Triple | Pattern::Multiple { .. })
}

impl BlindChart {
    /// The blind view of `chart`'s last `columns` columns at its last bar; `None` when the
    /// chart has fewer than `min_columns`.
    #[must_use]
    pub fn of(chart: &Chart, box_pct: f64, columns: usize, min_columns: usize) -> Option<Self> {
        let sequence = Sequence::of(chart);
        let n = sequence.tokens.len();
        if n < min_columns {
            return None;
        }
        let tokens =
            sequence.tokens[n.saturating_sub(columns)..].iter().map(|t| t.text()).collect();
        let events = patterns::find(chart, &Rules::default());
        let mains = main_lines(chart, &events);
        let last_bar = chart.columns.last().map_or(0, |c| c.i1);
        let trend = match main_at(&mains, last_bar).map(|l| l.trend) {
            Some(Trend::Bull) => "bull",
            Some(Trend::Bear) => "bear",
            None => "none",
        };
        let events = events
            .iter()
            .filter(|e| e.column + 8 >= n)
            .map(|e| (n - 1 - e.column, format!("{:?}", e.pattern), side(e.side).to_owned()))
            .collect();
        Some(Self {
            box_bp: (box_pct * 100.0).round() as u32,
            reversal: chart.reversal,
            tokens,
            events,
            trend: trend.to_owned(),
            analogues: Vec::new(),
        })
    }

    /// The same chart upside down (book ch. 6): X and O, higher and lower, buy and sell,
    /// bull and bear trade places. A reader without a bias reads it as the mirror.
    #[must_use]
    pub fn flipped(&self) -> Self {
        let token = |t: &String| -> String {
            t.chars()
                .map(|c| match c {
                    'X' => 'O',
                    'O' => 'X',
                    '>' => '<',
                    '<' => '>',
                    other => other,
                })
                .collect()
        };
        let side = |s: &str| match s {
            "buy" => "sell".to_owned(),
            "sell" => "buy".to_owned(),
            other => other.to_owned(),
        };
        let trend = match self.trend.as_str() {
            "bull" => "bear".to_owned(),
            "bear" => "bull".to_owned(),
            other => other.to_owned(),
        };
        Self {
            box_bp: self.box_bp,
            reversal: self.reversal,
            tokens: self.tokens.iter().map(token).collect(),
            events: self.events.iter().map(|(b, p, s)| (*b, p.clone(), side(s))).collect(),
            trend,
            analogues: self
                .analogues
                .iter()
                .map(|a| Analogue {
                    tokens: a.tokens.iter().map(token).collect(),
                    followed_bp: a.followed_bp.map(|bp| -bp),
                })
                .collect(),
        }
    }

    /// The chart in words, for a prompt.
    #[must_use]
    pub fn text(&self) -> String {
        let events = if self.events.is_empty() {
            "none".to_owned()
        } else {
            self.events
                .iter()
                .map(|(back, pattern, side)| format!("{back} columns back: {pattern} {side}"))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let trend = match self.trend.as_str() {
            "bull" => "a bullish 45° support line stands",
            "bear" => "a bearish 45° resistance line stands",
            _ => "no 45° line stands",
        };
        let analogues = if self.analogues.is_empty() {
            String::new()
        } else {
            let each: Vec<String> = self
                .analogues
                .iter()
                .map(|a| {
                    let followed = a.followed_bp.map_or_else(
                        || "not yet known".to_owned(),
                        |bp| format!("{:+.1}%", bp as f64 / 100.0),
                    );
                    format!("{} (twenty bars later: {followed})", a.tokens.join(" "))
                })
                .collect();
            format!(
                " Stretches of other charts most like this one's last finished stretch, and the move twenty bars after each (context: such likeness has not predicted returns on its own): {}.",
                each.join("; ")
            )
        };
        format!(
            "A point-and-figure chart, {:.2}% box, {}-box reversal, the last {} columns, oldest first (the last one may still grow): {}. Marks: an X top or O bottom against the last of its kind, > higher, = level, < lower, . the first of its kind; ~N a step other than one box. Events (0 columns back is the current column): {events}. Trend: {trend}.{analogues}",
            f64::from(self.box_bp) / 100.0,
            self.reversal,
            self.tokens.len(),
            self.tokens.join(" "),
        )
    }
}

/// `buy` or `sell`.
#[must_use]
pub const fn side(s: Side) -> &'static str {
    match s {
        Side::Buy => "buy",
        Side::Sell => "sell",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blind_chart_holds_no_prices() {
        let closes: Vec<f64> = (0..400)
            .map(|i| {
                100.0 * (1.0 + 0.08 * (f64::from(i) * 0.15).sin()) * (1.0 + 0.0008 * f64::from(i))
            })
            .collect();
        let c = chart(&closes, 1.0, 3).unwrap();
        let b = BlindChart::of(&c, 1.0, 24, 6).unwrap();
        assert!(!b.tokens.is_empty() && b.tokens.len() <= 24);
        let text = b.text();
        assert!(!text.contains("100."), "{text}");
        assert!(text.contains("1.00% box"));
    }

    /// The blind view of a flipped price series is the flipped blind view.
    #[test]
    fn the_blind_view_of_a_flipped_series_is_flipped() {
        use norsty_pnf::construction::{Scale, ScaleKind};
        let closes: Vec<f64> = (0..600)
            .map(|i| {
                let x = f64::from(i);
                100.0
                    * (1.0 + 0.09 * (x * 0.13).sin() + 0.04 * (x * 0.41).cos())
                    * (1.0 + 0.0006 * x)
            })
            .collect();
        let scale = Scale::new(ScaleKind::Pct, 1.0).unwrap();
        let mirrored = norsty_pnf::flip::prices(&scale, 0, &closes);
        let view = BlindChart::of(&chart(&closes, 1.0, 3).unwrap(), 1.0, 24, 6).unwrap();
        let flipped = BlindChart::of(&chart(&mirrored, 1.0, 3).unwrap(), 1.0, 24, 6).unwrap();
        assert_eq!(flipped, view.flipped());
        assert_eq!(view.flipped().flipped(), view);
    }

    /// Analogues show in the prompt only when there are some, and flip with the chart.
    #[test]
    fn analogues_are_told_and_flipped() {
        let mut view = BlindChart {
            box_bp: 100,
            reversal: 3,
            tokens: vec!["X4.".to_owned(), "O3.".to_owned()],
            events: Vec::new(),
            trend: "bull".to_owned(),
            analogues: Vec::new(),
        };
        assert!(!view.text().contains("other charts"));
        view.analogues = vec![
            Analogue { tokens: vec!["X5>".to_owned(), "O2<".to_owned()], followed_bp: Some(340) },
            Analogue { tokens: vec!["O6<".to_owned()], followed_bp: None },
        ];
        let text = view.text();
        assert!(text.contains("X5> O2< (twenty bars later: +3.4%)"), "{text}");
        assert!(text.contains("O6< (twenty bars later: not yet known)"), "{text}");
        let flipped = view.flipped();
        assert_eq!(flipped.analogues[0].tokens, vec!["O5<".to_owned(), "X2>".to_owned()]);
        assert_eq!(flipped.analogues[0].followed_bp, Some(-340));
        assert_eq!(flipped.flipped(), view);
    }
}
