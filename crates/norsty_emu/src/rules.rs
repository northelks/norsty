//! How strictly the emulator fills: latency, participation, slippage, quote age, the
//! limit rule (`through` or `touch`). Defaults; `data/emu/rules.json` may change any.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rules {
    pub limit_fill: String,
    pub latency_ms: i64,
    pub max_participation: f64,
    pub slip_base_bps: f64,
    pub slip_spread_share: f64,
    pub slip_vol_share: f64,
    pub slip_open_mult: f64,
    pub slip_ext_mult: f64,
    /// The oldest quote a stock fill may use (`data/emu/rules.json` may give a number or
    /// stocks 15, fx 5).
    #[serde(deserialize_with = "age_of_stock")]
    pub max_age_s: f64,
}

fn age_of_stock<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok(v.as_f64().or_else(|| v.get("stock").and_then(serde_json::Value::as_f64)).unwrap_or(15.0))
}

/// The parts of a market fill's slippage: base, spread and range shares in basis points,
/// the multiplier, and the total as a fraction of the price.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Slip {
    pub base: f64,
    pub spread: f64,
    pub vol: f64,
    pub mult: f64,
    #[serde(skip)]
    pub total: f64,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            limit_fill: "through".into(),
            latency_ms: 300,
            max_participation: 0.10,
            slip_base_bps: 1.0,
            slip_spread_share: 0.10,
            slip_vol_share: 0.10,
            slip_open_mult: 2.0,
            slip_ext_mult: 2.0,
            max_age_s: 15.0,
        }
    }
}

impl Rules {
    pub fn load(data: &std::path::Path) -> Self {
        std::fs::read(data.join("emu/rules.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// The slippage of a market fill as a fraction of the price: a base, a share of the
    /// spread and of the minute's range, more at the open and in extended hours.
    pub fn slippage(
        &self,
        bid: f64,
        ask: f64,
        last: f64,
        range: f64,
        t: i64,
        extended: bool,
    ) -> f64 {
        self.slip(bid, ask, last, range, t, extended).total
    }

    /// [`Self::slippage`] with its parts.
    pub fn slip(&self, bid: f64, ask: f64, last: f64, range: f64, t: i64, extended: bool) -> Slip {
        let mid = if bid + ask != 0.0 {
            (bid + ask) / 2.0
        } else if last != 0.0 {
            last
        } else {
            1.0
        };
        let spread = (ask - bid).max(0.0) / mid;
        let rng = range / mid;
        let base = self.slip_base_bps / 1e4;
        let d = norsty_core::time::zoned(t);
        let minutes = i32::from(d.hour()) * 60 + i32::from(d.minute()) - (9 * 60 + 30);
        let mult = if extended && !(0..390).contains(&minutes) {
            self.slip_ext_mult
        } else if (0..5).contains(&minutes) {
            self.slip_open_mult
        } else {
            1.0
        };
        let (sp, vo) = (self.slip_spread_share * spread, self.slip_vol_share * rng);
        let bp = |x: f64| (x * 1e4 * 1000.0).round() / 1000.0;
        Slip { base: bp(base), spread: bp(sp), vol: bp(vo), mult, total: (base + sp + vo) * mult }
    }
}

/// Whether the US stock session is open at `t` (extended: 4:00–20:00, else 9:30–16:00).
pub fn session_open(t: i64, extended: bool) -> bool {
    let d = norsty_core::time::zoned(t);
    if d.weekday().to_monday_one_offset() >= 6 {
        return false;
    }
    let m = i32::from(d.hour()) * 60 + i32::from(d.minute());
    if extended { (240..1200).contains(&m) } else { (570..960).contains(&m) }
}
