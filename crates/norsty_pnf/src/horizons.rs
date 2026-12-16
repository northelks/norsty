//! Several charts of one instrument (book ch. 6, taking a shorter-term view and changing
//! time frames): a trading chart and informing ones with a smaller box, another method or
//! intraday bars. Each keeps its own fact log on its own bars; they are read together at one
//! moment of time, each fact known from its own bar's time.
//!
//! Read together they say two things the chapter uses: which way each horizon trends (the
//! main 45° line standing on each), and where counts from different charts home in on one
//! target, which gives that target weight.

use serde::{Deserialize, Serialize};

use crate::construction::{BuildError, Chart, Method, ScaleKind, Series, build};
use crate::facts::{CountKey, Fact, FactLog, Known, LineKey};
use crate::patterns::{Rules, Side};
use crate::trendlines::Trend;

/// One chart of the instrument with the times of its bars (epoch seconds, each bar's close).
#[derive(Debug, Clone)]
pub struct Horizon {
    pub name: String,
    pub chart: Chart,
    pub log: FactLog,
    pub times: Vec<i64>,
}

/// How to draw one horizon.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Drawing {
    pub box_size: f64,
    pub reversal: i64,
    pub method: Method,
    pub scale: ScaleKind,
}

impl Horizon {
    /// The chart of `series` drawn as `drawing`, with `times` for its bars.
    pub fn new(
        name: &str,
        series: Series<'_>,
        times: &[i64],
        drawing: Drawing,
        rules: &Rules,
    ) -> Result<Self, BuildError> {
        let chart =
            build(series, drawing.box_size, drawing.reversal, drawing.method, drawing.scale)?;
        let log = FactLog::of_chart(&chart, rules);
        Ok(Self { name: name.to_owned(), chart, log, times: times.to_vec() })
    }

    /// The facts known by time `t`: those of the bars that closed by then.
    #[must_use]
    pub fn as_of_time(&self, t: i64) -> &[Known] {
        match self.times.partition_point(|&time| time <= t).checked_sub(1) {
            Some(bar) => self.log.as_of(bar),
            None => &[],
        }
    }

    /// The trend of the main line standing at time `t`, read off the log.
    #[must_use]
    pub fn trend_at(&self, t: i64) -> Option<Trend> {
        let mut standing: Option<LineKey> = None;
        for known in self.as_of_time(t) {
            match known.fact {
                Fact::LineDrawn(line) => standing = Some(line),
                Fact::LineBroken { line, .. } => {
                    if standing == Some(line) {
                        standing = None;
                    }
                }
                Fact::Box { .. }
                | Fact::Event(_)
                | Fact::CountEstablished(_)
                | Fact::CountActivated(_)
                | Fact::CountAchieved(_)
                | Fact::CountNegated(_) => {}
            }
        }
        standing.map(|line| line.trend)
    }

    /// The counts open at time `t`: established, not achieved or negated by then.
    #[must_use]
    pub fn open_counts_at(&self, t: i64) -> Vec<CountKey> {
        let mut open: Vec<CountKey> = Vec::new();
        for known in self.as_of_time(t) {
            match known.fact {
                Fact::CountEstablished(count) => open.push(count),
                Fact::CountAchieved(count) | Fact::CountNegated(count) => {
                    open.retain(|c| *c != count);
                }
                Fact::Box { .. }
                | Fact::Event(_)
                | Fact::LineDrawn(_)
                | Fact::LineBroken { .. }
                | Fact::CountActivated(_) => {}
            }
        }
        open
    }
}

/// An open count's target on one horizon, in price.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub horizon: String,
    pub side: Side,
    pub price: f64,
}

/// The trend of each horizon at time `t`, in their order.
#[must_use]
pub fn trends_at(horizons: &[Horizon], t: i64) -> Vec<(String, Option<Trend>)> {
    horizons.iter().map(|h| (h.name.clone(), h.trend_at(t))).collect()
}

/// Open targets at time `t` from two or more horizons within `within_pct` percent of each
/// other, one group per side and place, nearest first by price: counts homing in from
/// different charts.
#[must_use]
pub fn shared_targets(horizons: &[Horizon], t: i64, within_pct: f64) -> Vec<Vec<Target>> {
    let mut targets: Vec<Target> = horizons
        .iter()
        .flat_map(|h| {
            h.open_counts_at(t).into_iter().map(|count| Target {
                horizon: h.name.clone(),
                side: count.side,
                price: h.chart.scale.price(count.target),
            })
        })
        .collect();
    targets.sort_by(|a, b| a.price.total_cmp(&b.price));
    let mut groups: Vec<Vec<Target>> = Vec::new();
    for target in targets {
        let joins = groups.last().is_some_and(|group| {
            group[0].side == target.side
                && (target.price / group[0].price - 1.0).abs() * 100.0 <= within_pct
        });
        match groups.last_mut() {
            Some(group) if joins => group.push(target),
            Some(_) | None => groups.push(vec![target]),
        }
    }
    groups.retain(|group| group.iter().any(|t| t.horizon != group[0].horizon));
    groups
}
