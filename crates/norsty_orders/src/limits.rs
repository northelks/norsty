//! Hard limits outside the language: a strategy or an agent cannot raise them; they change
//! only in Account with the typed confirmation.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// The most one order may be worth (qty × price), dollars.
    pub max_order_value: f64,
    /// The most a position in one symbol may be worth after the order, dollars.
    pub max_position_value: f64,
    /// The day's loss (positive dollars) past which no order opens or adds to a position.
    pub max_daily_loss: f64,
    pub max_orders_per_minute: u32,
    /// Symbols that may trade; empty means none (a fresh account trades nothing); `*`
    /// is any symbol (only the default emulated account has it).
    pub allowed_symbols: Vec<String>,
}

impl Default for Limits {
    /// Small and closed: nothing trades until symbols are allowed.
    fn default() -> Self {
        Self {
            max_order_value: 1_000.0,
            max_position_value: 2_000.0,
            max_daily_loss: 200.0,
            max_orders_per_minute: 5,
            allowed_symbols: Vec::new(),
        }
    }
}

/// Why a limit refused an order.
#[derive(Debug, Clone, PartialEq, Serialize, thiserror::Error)]
pub enum LimitHit {
    #[error("{0} is not an allowed symbol")]
    Symbol(String),
    #[error("the order is worth ${value:.2}, over the ${max:.2} limit")]
    OrderValue { value: f64, max: f64 },
    #[error("the position would be worth ${value:.2}, over the ${max:.2} limit")]
    PositionValue { value: f64, max: f64 },
    #[error("today's loss ${loss:.2} is past the ${max:.2} limit")]
    DailyLoss { loss: f64, max: f64 },
    #[error("{n} orders in the last minute, the limit is {max}")]
    Rate { n: u32, max: u32 },
    #[error("a quantity, price, position or P/L that is not a number (or not positive)")]
    Nonsense,
}

impl Limits {
    /// The default of an emulated account (no money at stake): any symbol, room for the
    /// strategy runs' $10,000 budgets; paper and live keep [`Limits::default`].
    pub fn emu() -> Self {
        Self {
            max_order_value: 25_000.0,
            max_position_value: 50_000.0,
            max_daily_loss: 2_500.0,
            max_orders_per_minute: 30,
            allowed_symbols: vec!["*".into()],
        }
    }

    /// Checks one order. `reduces` is true when it only makes a position smaller (a sale of
    /// a long), which the daily loss limit never blocks.
    pub fn check(
        &self,
        symbol: &str,
        qty: f64,
        price: f64,
        position_after_value: f64,
        day_pnl: f64,
        orders_last_minute: u32,
        reduces: bool,
    ) -> Result<(), LimitHit> {
        // A NaN position or P/L would pass every `>` below: refuse it (found by K10's sweep).
        if !(qty.is_finite()
            && qty > 0.0
            && price.is_finite()
            && price > 0.0
            && position_after_value.is_finite()
            && day_pnl.is_finite())
        {
            return Err(LimitHit::Nonsense);
        }
        if !self.allowed_symbols.iter().any(|s| s == "*" || s.eq_ignore_ascii_case(symbol)) {
            return Err(LimitHit::Symbol(symbol.into()));
        }
        if orders_last_minute >= self.max_orders_per_minute {
            return Err(LimitHit::Rate { n: orders_last_minute, max: self.max_orders_per_minute });
        }
        if reduces {
            return Ok(());
        }
        let value = qty * price;
        if value > self.max_order_value {
            return Err(LimitHit::OrderValue { value, max: self.max_order_value });
        }
        if position_after_value.abs() > self.max_position_value {
            return Err(LimitHit::PositionValue {
                value: position_after_value.abs(),
                max: self.max_position_value,
            });
        }
        if -day_pnl >= self.max_daily_loss {
            return Err(LimitHit::DailyLoss { loss: -day_pnl, max: self.max_daily_loss });
        }
        Ok(())
    }
}

/// The day's P/L to check orders against, from the broker's answer. When the broker could
/// not say, the day counts as at its worst: openings meet the daily loss limit, closings
/// (never blocked by it) still go. Taking an unknown P/L as zero would let openings past
/// the limit on the days it matters.
#[must_use]
pub fn day_pnl_or_worst<E: std::fmt::Display>(read: Result<f64, E>) -> f64 {
    match read {
        Ok(pnl) if pnl.is_finite() => pnl,
        Ok(pnl) => {
            tracing::warn!(target: "norsty::orders", pnl, "the day's P/L is not a number: openings refused");
            f64::MIN
        }
        Err(e) => {
            tracing::warn!(target: "norsty::orders", error = %e, "the day's P/L is unknown: openings refused");
            f64::MIN
        }
    }
}

/// K10: proofs that the hard limits are never exceeded, for every input, under Kani
/// (`cargo kani -p norsty_orders`). The same property runs as a seeded sweep in the
/// ordinary tests below, so it is checked even where Kani is not installed.
#[cfg(kani)]
mod proofs {
    use super::*;

    #[kani::proof]
    fn an_accepted_order_never_exceeds_a_limit() {
        let l = Limits::emu();
        let (qty, price, pos, pnl): (f64, f64, f64, f64) =
            (kani::any(), kani::any(), kani::any(), kani::any());
        let n: u32 = kani::any();
        let reduces: bool = kani::any();
        if l.check("AAPL", qty, price, pos, pnl, n, reduces).is_ok() {
            assert!(qty > 0.0 && price > 0.0 && qty.is_finite() && price.is_finite());
            assert!(n < l.max_orders_per_minute);
            if !reduces {
                assert!(qty * price <= l.max_order_value);
                assert!(pos.abs() <= l.max_position_value);
                assert!(-pnl < l.max_daily_loss);
            }
        }
    }

    #[kani::proof]
    fn a_fresh_account_trades_nothing() {
        let l = Limits::default();
        let (qty, price): (f64, f64) = (kani::any(), kani::any());
        assert!(l.check("AAPL", qty, price, 0.0, 0.0, 0, kani::any()).is_err());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_day_refuses_openings_and_lets_closings_go() {
        let l = Limits::emu();
        let pnl = day_pnl_or_worst::<&str>(Err("the account did not answer"));
        assert!(matches!(
            l.check("AAPL", 1.0, 100.0, 100.0, pnl, 0, false),
            Err(LimitHit::DailyLoss { .. })
        ));
        assert!(l.check("AAPL", 1.0, 100.0, 0.0, pnl, 0, true).is_ok());
        assert!(day_pnl_or_worst::<&str>(Ok(f64::NAN)) <= -l.max_daily_loss);
        assert!((day_pnl_or_worst::<&str>(Ok(-12.5)) + 12.5).abs() < 1e-12);
    }

    /// The Kani property as a sweep over awkward values (NaN, infinities, edges).
    #[test]
    fn an_accepted_order_never_exceeds_a_limit() {
        let l = Limits::emu();
        let xs = [
            f64::NAN,
            f64::INFINITY,
            -1.0,
            0.0,
            1e-9,
            0.5,
            1.0,
            100.0,
            24_999.0,
            25_000.0,
            25_001.0,
            1e12,
        ];
        for qty in xs {
            for price in xs {
                for pos in [0.0, 49_999.0, 50_000.0, -50_001.0, f64::NAN] {
                    for pnl in [0.0, -2_499.0, -2_500.0, -1e9] {
                        for n in [0, 29, 30] {
                            for reduces in [false, true] {
                                if l.check("AAPL", qty, price, pos, pnl, n, reduces).is_ok() {
                                    assert!(qty > 0.0 && price > 0.0 && n < 30);
                                    if !reduces {
                                        assert!(qty * price <= l.max_order_value);
                                        assert!(pos.abs() <= l.max_position_value, "{pos}");
                                        assert!(-pnl < l.max_daily_loss);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        assert!(Limits::default().check("AAPL", 1.0, 1.0, 0.0, 0.0, 0, false).is_err());
    }
}
