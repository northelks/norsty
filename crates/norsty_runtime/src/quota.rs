//! Quotas per group, like cgroups: tokens a minute, dollars a day, model calls in flight.
//! A call reserves its worst case first; the reserve is settled with what the call really
//! spent, and dropped unsettled it is refunded whole. A reserve that does not fit is
//! refused before any network call.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

const MINUTE_MS: i64 = 60_000;
const DAY_MS: i64 = 86_400_000;

/// A group's limits; `None` is no limit.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Limits {
    pub tokens_per_minute: Option<u64>,
    pub usd_per_day: Option<f64>,
    pub in_flight: Option<u32>,
}

/// What a call may spend or spent.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Cost {
    pub tokens: u64,
    pub usd: f64,
}

/// Why a reserve was refused.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("group {group}: {what}")]
pub struct Refused {
    pub group: String,
    pub what: String,
}

#[derive(Debug, Default)]
struct Group {
    limits: Limits,
    /// Tokens spent in the last minute: (time ms, tokens).
    window: VecDeque<(i64, u64)>,
    reserved_tokens: u64,
    day: i64,
    spent_usd: f64,
    reserved_usd: f64,
    in_flight: u32,
}

impl Group {
    fn roll(&mut self, now: i64) {
        while self.window.front().is_some_and(|(t, _)| now - t >= MINUTE_MS) {
            self.window.pop_front();
        }
        let day = now.div_euclid(DAY_MS);
        if day != self.day {
            self.day = day;
            self.spent_usd = 0.0;
        }
    }

    fn minute_tokens(&self) -> u64 {
        self.window.iter().map(|(_, n)| n).sum()
    }
}

/// A group's use now, for `ps` and the Agents panel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Usage {
    pub group: String,
    pub limits: Limits,
    pub minute_tokens: u64,
    pub reserved_tokens: u64,
    pub day_usd: f64,
    pub reserved_usd: f64,
    pub in_flight: u32,
}

/// The quotas of every group.
#[derive(Debug, Clone, Default)]
pub struct Quotas {
    groups: Arc<Mutex<BTreeMap<String, Group>>>,
}

impl Quotas {
    pub fn set(&self, group: &str, limits: Limits) {
        self.groups.lock().entry(group.to_owned()).or_default().limits = limits;
    }

    /// Reserves `worst` for one call of `group` at `now` (ms).
    pub fn reserve(&self, group: &str, worst: Cost, now: i64) -> Result<Reservation, Refused> {
        let mut groups = self.groups.lock();
        let g = groups.entry(group.to_owned()).or_default();
        g.roll(now);
        let refuse = |what: String| Refused { group: group.to_owned(), what };
        if let Some(max) = g.limits.in_flight
            && g.in_flight >= max
        {
            return Err(refuse(format!("{max} calls in flight")));
        }
        if let Some(max) = g.limits.tokens_per_minute {
            let after = g.minute_tokens() + g.reserved_tokens + worst.tokens;
            if after > max {
                return Err(refuse(format!("{after} tokens a minute over {max}")));
            }
        }
        if let Some(max) = g.limits.usd_per_day {
            let after = g.spent_usd + g.reserved_usd + worst.usd;
            if after > max {
                return Err(refuse(format!("${after:.4} a day over ${max:.4}")));
            }
        }
        g.in_flight += 1;
        g.reserved_tokens += worst.tokens;
        g.reserved_usd += worst.usd;
        Ok(Reservation { quotas: self.clone(), group: group.to_owned(), worst, open: true })
    }

    #[must_use]
    pub fn usage(&self, now: i64) -> Vec<Usage> {
        let mut groups = self.groups.lock();
        groups
            .iter_mut()
            .map(|(name, g)| {
                g.roll(now);
                Usage {
                    group: name.clone(),
                    limits: g.limits,
                    minute_tokens: g.minute_tokens(),
                    reserved_tokens: g.reserved_tokens,
                    day_usd: g.spent_usd,
                    reserved_usd: g.reserved_usd,
                    in_flight: g.in_flight,
                }
            })
            .collect()
    }

    fn release(&self, group: &str, worst: Cost, spent: Option<(Cost, i64)>) {
        let mut groups = self.groups.lock();
        let Some(g) = groups.get_mut(group) else { return };
        g.in_flight = g.in_flight.saturating_sub(1);
        g.reserved_tokens = g.reserved_tokens.saturating_sub(worst.tokens);
        g.reserved_usd = (g.reserved_usd - worst.usd).max(0.0);
        if let Some((cost, now)) = spent {
            g.roll(now);
            g.window.push_back((now, cost.tokens));
            g.spent_usd += cost.usd;
        }
    }
}

/// A reserve held for one call.
#[derive(Debug)]
#[must_use = "a reservation is settled with what the call spent, or refunded when dropped"]
pub struct Reservation {
    quotas: Quotas,
    group: String,
    worst: Cost,
    open: bool,
}

impl Reservation {
    /// Settles with what the call spent; the rest of the reserve goes back.
    pub fn settle(mut self, spent: Cost, now: i64) {
        self.open = false;
        self.quotas.release(&self.group, self.worst, Some((spent, now)));
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        if self.open {
            self.quotas.release(&self.group, self.worst, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cost(tokens: u64, usd: f64) -> Cost {
        Cost { tokens, usd }
    }

    #[test]
    fn the_worst_case_is_reserved_and_the_rest_refunded() {
        let q = Quotas::default();
        q.set(
            "a",
            Limits { tokens_per_minute: Some(1000), usd_per_day: Some(1.0), in_flight: None },
        );
        let r = q.reserve("a", cost(800, 0.5), 0).unwrap();
        assert!(q.reserve("a", cost(300, 0.1), 0).is_err(), "800 reserved + 300 > 1000");
        r.settle(cost(100, 0.05), 0);
        let second = q.reserve("a", cost(800, 0.5), 1).unwrap();
        drop(second);
        let u = &q.usage(2)[0];
        assert_eq!((u.minute_tokens, u.reserved_tokens, u.in_flight), (100, 0, 0));
        assert!((u.day_usd - 0.05).abs() < 1e-12);
    }

    #[test]
    fn the_window_and_the_day_roll() {
        let q = Quotas::default();
        q.set(
            "a",
            Limits { tokens_per_minute: Some(100), usd_per_day: Some(0.1), in_flight: None },
        );
        q.reserve("a", cost(100, 0.1), 0).unwrap().settle(cost(100, 0.1), 0);
        assert!(q.reserve("a", cost(1, 0.0), 30_000).is_err());
        assert!(q.reserve("a", cost(1, 0.001), MINUTE_MS).is_err(), "the day's dollars are spent");
        assert!(q.reserve("a", cost(1, 0.001), DAY_MS).is_ok());
    }

    #[test]
    fn calls_in_flight_are_capped() {
        let q = Quotas::default();
        q.set("a", Limits { in_flight: Some(1), ..Limits::default() });
        let held = q.reserve("a", Cost::default(), 0).unwrap();
        assert!(q.reserve("a", Cost::default(), 0).is_err());
        drop(held);
        assert!(q.reserve("a", Cost::default(), 0).is_ok());
    }
}
