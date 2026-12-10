//! What a fill costs at Alpaca (`docs/research/broker-costs.md`): no commission; on sales
//! the SEC fee and FINRA's TAF (capped); CAT on every fill. Regulatory rates change by date and a fill takes the rate of its
//! own trade date (a backtest too). Every fee is rounded up to the cent, as the brokers do.
//! `data/emu/costs.json` (`{"alpaca": {...}}`) may change any default; a
//! rate set there wins over the dated one.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;

use crate::events::{Costs, Side};

/// Dated rates: `(from day, value)`, oldest first.
pub const SEC_PER_MILLION: &[(&str, f64)] =
    &[("2024-05-22", 27.80), ("2025-05-14", 0.0), ("2026-04-04", 20.60)];
pub const TAF_PER_SHARE: &[(&str, f64)] =
    &[("2025-01-01", 0.000166), ("2026-01-01", 0.000195), ("2027-01-01", 0.000232)];
pub const TAF_MAX: &[(&str, f64)] =
    &[("2025-01-01", 8.30), ("2026-01-01", 9.79), ("2027-01-01", 11.61)];
pub const CAT_PER_SHARE: f64 = 0.000046;
pub const SLIPPAGE_BPS: f64 = 2.0;

const DATED: &[(&str, &[(&str, f64)])] =
    &[("sec_per_million", SEC_PER_MILLION), ("taf_per_share", TAF_PER_SHARE), ("taf_max", TAF_MAX)];

/// The rate of a table on a UTC day `YYYY-MM-DD`.
pub fn rate(table: &[(&str, f64)], day: &str) -> Option<f64> {
    table.iter().filter(|(since, _)| *since <= day).map(|(_, v)| *v).next_back()
}

fn cent(x: f64) -> f64 {
    if x > 0.0 { ((x * 100.0 * 1e6).round() / 1e6).ceil() / 100.0 } else { 0.0 }
}

/// Rounds to the cent, half to even on the float's own digits.
pub fn round2(x: f64) -> f64 {
    // `+ 0.0` turns a negative zero (an empty sum) into zero.
    format!("{x:.2}").parse::<f64>().unwrap_or(x) + 0.0
}

/// The UTC day of an epoch second.
pub fn utc_day(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .map(|ts| ts.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// One broker's cost parameters.
pub type Table = BTreeMap<String, f64>;

fn defaults() -> BTreeMap<String, Table> {
    let t = |pairs: &[(&str, f64)]| pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect();
    BTreeMap::from([(
        "alpaca".to_string(),
        t(&[
            ("commission_pct", 0.0),
            ("commission_min", 0.0),
            ("sec_per_million", 0.0),
            ("taf_per_share", 0.000166),
            ("taf_max", 8.30),
            ("cat_per_share", CAT_PER_SHARE),
            ("fx_pct", 0.0),
            ("slippage_bps", SLIPPAGE_BPS),
        ]),
    )])
}

/// The overrides in `data/emu/costs.json`.
fn overrides(data: &Path) -> BTreeMap<String, Table> {
    std::fs::read(data.join("emu/costs.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<BTreeMap<String, BTreeMap<String, Value>>>(&b).ok())
        .map(|m| {
            m.into_iter()
                .map(|(broker, vals)| {
                    let t = vals.into_iter().filter_map(|(k, v)| Some((k, v.as_f64()?))).collect();
                    (broker, t)
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The cost tables with the overrides applied.
pub fn table(data: &Path) -> BTreeMap<String, Table> {
    let mut out = defaults();
    for (broker, vals) in overrides(data) {
        out.entry(broker).or_default().extend(vals);
    }
    out
}

/// The cost tables with the regulatory rates of the UTC day of `t` (the Costs page shows
/// today's).
pub fn table_on(data: &Path, t: i64) -> BTreeMap<String, Table> {
    let mut out = table(data);
    let own = overrides(data);
    let day = utc_day(t);
    for (broker, tbl) in &mut out {
        for (k, rows) in DATED {
            if let Some(r) = rate(rows, &day)
                && !own.get(broker).is_some_and(|o| o.contains_key(*k))
            {
                tbl.insert((*k).to_string(), r);
            }
        }
    }
    out
}

/// Why a cost could not be worked out.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("broker: alpaca")]
pub struct UnknownBroker;

/// The fees of one fill on the UTC day of `t` (epoch seconds) at `broker`: commission,
/// SEC and TAF (sales), CAT. `account` is kept for brokers with per-account tariffs.
pub fn order_costs(
    data: &Path,
    broker: &str,
    side: Side,
    qty: f64,
    price: f64,
    t: i64,
    account: Option<&serde_json::Map<String, Value>>,
) -> Result<Costs, UnknownBroker> {
    let b = broker.to_ascii_lowercase();
    let mut tbl = table(data).remove(&b).ok_or(UnknownBroker)?;
    let own = overrides(data).remove(&b).unwrap_or_default();
    let day = utc_day(t);
    for (k, rows) in DATED {
        if let Some(r) = rate(rows, &day)
            && !own.contains_key(*k)
        {
            tbl.insert((*k).to_string(), r);
        }
    }
    let _ = account;
    let g = |k: &str| tbl.get(k).copied().unwrap_or(0.0);
    let value = qty.abs() * price;
    let mut commission = 0.0;
    if g("commission_pct") != 0.0 || g("commission_min") != 0.0 {
        commission = (value * g("commission_pct")).max(g("commission_min"));
    }
    let sell = side == Side::Sell;
    let sec = if sell { cent(value * g("sec_per_million") / 1e6) } else { 0.0 };
    let taf = if sell { cent((qty.abs() * g("taf_per_share")).min(g("taf_max"))) } else { 0.0 };
    let cat = cent(qty.abs() * g("cat_per_share"));
    let fx = cent(value * g("fx_pct"));
    let commission = round2(commission);
    Ok(Costs { commission, sec, taf, cat, fx, total: round2(commission + sec + taf + cat + fx) })
}

/// The fees of one Alpaca stock fill at time `t` (epoch seconds), default rates.
pub fn alpaca(side: Side, qty: f64, price: f64, t: i64) -> Costs {
    let day = utc_day(t);
    let sec_m = rate(SEC_PER_MILLION, &day).unwrap_or(0.0);
    let taf_s = rate(TAF_PER_SHARE, &day).unwrap_or(0.000166);
    let taf_max = rate(TAF_MAX, &day).unwrap_or(8.30);
    let value = qty.abs() * price;
    let sell = side == Side::Sell;
    let sec = if sell { cent(value * sec_m / 1e6) } else { 0.0 };
    let taf = if sell { cent((qty.abs() * taf_s).min(taf_max)) } else { 0.0 };
    let cat = cent(qty.abs() * CAT_PER_SHARE);
    Costs { commission: 0.0, sec, taf, cat, fx: 0.0, total: round2(sec + taf + cat) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dated_fees() {
        // 2026-05-01: SEC 20.60 a million, TAF 0.000195 a share.
        let t = 1_777_600_000; // 2026-05-01
        let c = alpaca(Side::Sell, 1000.0, 100.0, t);
        assert_eq!(c.sec, 2.06);
        assert_eq!(c.taf, 0.2);
        assert_eq!(c.cat, 0.05);
        assert_eq!(c.total, 2.31);
        let b = alpaca(Side::Buy, 1000.0, 100.0, t);
        assert_eq!((b.sec, b.taf, b.total), (0.0, 0.0, 0.05));
        // TAF is capped.
        assert_eq!(alpaca(Side::Sell, 1e6, 1.0, t).taf, 9.79);
    }

    #[test]
    fn broker_tables_and_overrides() {
        let d = tempfile::tempdir().unwrap();
        let t = 1_777_600_000;
        let a = order_costs(d.path(), "alpaca", Side::Sell, 1000.0, 100.0, t, None).unwrap();
        assert_eq!(a, alpaca(Side::Sell, 1000.0, 100.0, t));
        assert_eq!(
            order_costs(d.path(), "nobroker", Side::Buy, 1.0, 1.0, t, None),
            Err(UnknownBroker)
        );
        assert_eq!(order_costs(d.path(), "ibkr", Side::Buy, 1.0, 1.0, t, None), Err(UnknownBroker));
        std::fs::create_dir_all(d.path().join("emu")).unwrap();
        std::fs::write(d.path().join("emu/costs.json"), r#"{"alpaca": {"sec_per_million": 0}}"#)
            .unwrap();
        let a = order_costs(d.path(), "alpaca", Side::Sell, 1000.0, 100.0, t, None).unwrap();
        assert_eq!(a.sec, 0.0);
        assert_eq!(table_on(d.path(), t)["alpaca"]["taf_per_share"], 0.000195);
        assert_eq!(table_on(d.path(), t)["alpaca"]["sec_per_million"], 0.0);
    }
}
