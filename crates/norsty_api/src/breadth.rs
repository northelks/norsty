//! Market breadth over the store's own universe (chapter 9, plan B8/B10): every symbol's
//! daily closes on one calendar of trading days, a 3-box chart each, and the share of
//! members bullish by each of the chapter's three measures. Survivorship-biased by
//! construction: the universe is today's.

use std::collections::{BTreeSet, HashMap};

use norsty_pnf::breadth::{self, Constituent, Measure};
use norsty_proto::research::{Breadth, BreadthArgs};

use crate::Api;

/// A day number of an epoch second, New York's calendar not needed: daily bars carry the
/// session's date at a fixed hour, so whole days of UTC keep them apart.
const fn day(t: i64) -> i64 {
    t.div_euclid(86_400)
}

/// One member's closes on the shared calendar: before its first bar the first close (a
/// flat stretch that gives no signal and lies outside its membership), gaps carry the last
/// close; with the calendar index of its first and last bar.
fn aligned(calendar: &[i64], times: &[i64], closes: &[f64]) -> Option<(Vec<f64>, usize, usize)> {
    let by_day: HashMap<i64, f64> =
        times.iter().map(|t| day(*t)).zip(closes.iter().copied()).collect();
    let first = calendar.iter().position(|d| by_day.contains_key(d))?;
    let last = calendar.iter().rposition(|d| by_day.contains_key(d))?;
    let mut carried = *by_day.get(&calendar[first])?;
    let out = calendar
        .iter()
        .map(|d| {
            if let Some(close) = by_day.get(d) {
                carried = *close;
            }
            carried
        })
        .collect();
    Some((out, first, last))
}

/// NaN, where no member has a state, as no value.
fn values(line: &[f64]) -> Vec<Option<f64>> {
    line.iter().map(|v| v.is_finite().then_some(*v)).collect()
}

impl Api {
    /// The three breadth lines over the universe's daily bars.
    pub fn breadth(&self, args: &BreadthArgs) -> anyhow::Result<Breadth> {
        let box_pct = args.box_pct.unwrap_or(2.0);
        anyhow::ensure!(box_pct > 0.0 && box_pct.is_finite(), "the box must be above 0");
        let store = norsty_data::Store::open(self.data())?;
        let mut series: Vec<(Vec<i64>, Vec<f64>)> = Vec::new();
        for symbol in crate::shapes::universe(self.data())? {
            let Ok(bars) = store.bars(
                &symbol,
                "1d",
                None,
                None,
                None,
                norsty_data::SessionSel::Rth,
                norsty_data::Adjust::Split,
            ) else {
                continue;
            };
            if bars.c.len() >= 2 {
                series.push((bars.t, bars.c));
            }
        }
        let days: BTreeSet<i64> =
            series.iter().flat_map(|(t, _)| t.iter().map(|t| day(*t))).collect();
        let calendar: Vec<i64> = days.into_iter().collect();
        let members: Vec<Constituent> = series
            .iter()
            .filter_map(|(times, closes)| {
                let (closes, from, to) = aligned(&calendar, times, closes)?;
                Constituent::drawn(&closes, box_pct, from, to).ok()
            })
            .collect();
        let n = calendar.len();
        let keep = n.saturating_sub(args.days.unwrap_or(750));
        let line = |measure| values(&breadth::line(&members, measure, n)[keep..]);
        Ok(Breadth {
            box_pct,
            members: members.len() as u64,
            survivorship: "biased".to_owned(),
            time: calendar[keep..].iter().map(|d| d * 86_400).collect(),
            bullish_percent: line(Measure::BullishPercent),
            bullish_trend_percent: line(Measure::BullishTrendPercent),
            x_column_percent: line(Measure::XColumnPercent),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::aligned;

    #[test]
    fn a_member_is_carried_over_the_calendar() {
        let calendar = [10, 11, 12, 13, 14];
        let times = [11 * 86_400 + 3600, 13 * 86_400 + 3600];
        let (closes, from, to) = aligned(&calendar, &times, &[5.0, 7.0]).unwrap();
        assert_eq!(closes, vec![5.0, 5.0, 5.0, 7.0, 7.0]);
        assert_eq!((from, to), (1, 3));
    }
}
