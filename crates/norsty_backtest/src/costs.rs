//! What a fill costs at Alpaca (`docs/research/broker-costs.md`): no commission; on sales the
//! SEC fee and FINRA's TAF (capped); CAT on every fill. The regulators' rates change by date
//! and a fill takes those of its own day. Every fee is rounded up to the cent.

/// Which way shares go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

/// A fill's fees in dollars.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Costs {
    pub sec: f64,
    pub taf: f64,
    pub cat: f64,
    pub total: f64,
}

/// Dated rates: `(from day, value)`, oldest first. The SEC's are from its fee rate
/// advisories, the TAF's from FINRA's Regulatory Notice 12-31 and its fee filings of 2020
/// and 2024 (SR-FINRA-2020-032, Federal Register 2024-27764).
pub const SEC_PER_MILLION: &[(&str, f64)] = &[
    ("2015-02-14", 18.40),
    ("2016-02-16", 21.80),
    ("2017-07-04", 23.10),
    ("2018-05-22", 13.00),
    ("2019-04-16", 20.70),
    ("2020-02-18", 22.10),
    ("2021-02-25", 5.10),
    ("2022-05-14", 22.90),
    ("2023-02-27", 8.00),
    ("2024-05-22", 27.80),
    ("2025-05-14", 0.0),
    ("2026-04-04", 20.60),
];
pub const TAF_PER_SHARE: &[(&str, f64)] = &[
    ("2012-07-01", 0.000119),
    ("2022-01-01", 0.000130),
    ("2023-01-01", 0.000145),
    ("2024-01-01", 0.000166),
    ("2026-01-01", 0.000195),
    ("2027-01-01", 0.000232),
];
pub const TAF_MAX: &[(&str, f64)] = &[
    ("2012-07-01", 5.95),
    ("2022-01-01", 6.49),
    ("2023-01-01", 7.27),
    ("2024-01-01", 8.30),
    ("2026-01-01", 9.79),
    ("2027-01-01", 11.61),
];
pub const CAT_PER_SHARE: f64 = 0.000046;

/// The rate of a table on a UTC day `YYYY-MM-DD`; before its first day, the first one.
fn rate(table: &[(&str, f64)], day: &str) -> f64 {
    let known = table.iter().rev().find(|(since, _)| *since <= day).or(table.first());
    known.map_or(0.0, |(_, value)| *value)
}

fn cent(x: f64) -> f64 {
    // The inner rounding drops the float's tail, which would push a whole cent up by one.
    if x > 0.0 { ((x * 100.0 * 1e6).round() / 1e6).ceil() / 100.0 } else { 0.0 }
}

fn utc_day(t: i64) -> String {
    jiff::Timestamp::from_second(t)
        .map(|ts| ts.strftime("%Y-%m-%d").to_string())
        .unwrap_or_default()
}

/// The fees of one stock fill at time `t` (epoch seconds).
#[must_use]
pub fn alpaca(side: Side, qty: f64, price: f64, t: i64) -> Costs {
    let day = utc_day(t);
    let (sec, taf) = match side {
        Side::Buy => (0.0, 0.0),
        Side::Sell => {
            let per_million = rate(SEC_PER_MILLION, &day);
            let per_share = rate(TAF_PER_SHARE, &day);
            let most = rate(TAF_MAX, &day);
            (cent(qty.abs() * price * per_million / 1e6), cent((qty.abs() * per_share).min(most)))
        }
    };
    let cat = cent(qty.abs() * CAT_PER_SHARE);
    Costs { sec, taf, cat, total: ((sec + taf + cat) * 100.0).round() / 100.0 }
}
