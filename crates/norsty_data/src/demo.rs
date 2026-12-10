//! The demo market (M2): a made-up market in the store's own layout, so the first backtest
//! runs before any download and without an account. Nothing here is a real price: every
//! series is drawn from a seeded model and the store says so (`meta/demo.json`).
//!
//! The model: a market factor that switches between calm bull, choppy and bear regimes
//! (Markov, with their own drift and volatility), a factor per sector, each symbol's own
//! noise with volatility clustering (GARCH(1,1)), gaps at four report days a year, and
//! volume that rises with the size of the move. Exchange days follow the NYSE rules
//! (weekends, the fixed and floating holidays with their observed days, Good Friday,
//! early closes), so calendars, P&F charts and the time rules see a market that behaves
//! like one. One split and quarterly dividends are there for the adjustments.
//!
//! Same seed, same market: `build(dir, &Spec::default())` twice gives the same files. Every
//! day draws from its own seeded stream, so a demo built later (it runs to the last closed
//! exchange day) keeps every earlier day as it was and only adds the new ones. The last
//! forty days also have 1-minute bars (with half an hour of pre-market and after-hours) that
//! open, close and reach the high and low of their daily bar.

use std::path::Path;

use crate::pq::{Col, Frame, WriteOpts, parse_date};
use jiff::civil::{Date, Weekday, date};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use crate::calendar::{days, early, nth};
use serde::Serialize;

/// What to make.
#[derive(Debug, Clone)]
pub struct Spec {
    pub seed: u64,
    pub start: Date,
    pub end: Date,
}

impl Default for Spec {
    /// From 2016 to the last closed exchange day.
    fn default() -> Self {
        Self {
            seed: 13,
            start: date(2016, 1, 4),
            end: last_closed(norsty_core::clock::Clock::now(&norsty_core::clock::SystemClock)),
        }
    }
}

/// The last exchange day whose session had closed at `now` (16:15 New York).
pub fn last_closed(now: i64) -> Date {
    let z = norsty_core::time::zoned(now);
    let today = z.date();
    let closed_today = (z.hour(), z.minute()) >= (16, 15);
    let from = today.saturating_sub(jiff::Span::new().days(10));
    days(from, today).into_iter().rev().find(|d| *d < today || closed_today).unwrap_or(today)
}

/// The generator's version: a demo built by another one is built again.
pub const GENERATOR: u32 = 3;

/// The file of the session the demo plays as today (`norsty feed` on a demo store): 1-minute
/// bars of the exchange day after the demo's last, kept out of the bars so that day's
/// daily bar forms from its minutes as they are played.
pub const TODAY: &str = "meta/demo-today.parquet";

/// The demo's stocks (its ETFs left out): the names whose SEC data ships with it.
pub fn stocks() -> Vec<&'static str> {
    SYMS.iter().filter(|s| !s.etf).map(|s| s.t).collect()
}

/// The exchange day after `day`.
pub fn next_day(day: Date) -> Date {
    let from = day.saturating_add(jiff::Span::new().days(1));
    let to = day.saturating_add(jiff::Span::new().days(10));
    days(from, to).first().copied().unwrap_or(from)
}

/// How many of the last days get 1-minute bars.
pub const MINUTE_DAYS: usize = 40;

fn write(f: &Frame, p: &Path) -> Result<(), String> {
    crate::pq::write(p, f, WriteOpts::default()).map(|_| ()).map_err(|e| e.to_string())
}

fn texts<'a>(v: impl Iterator<Item = &'a str>) -> Col {
    Col::Str(v.map(|s| Some(s.to_string())).collect())
}

/// A stream of its own for one key (a day of the market, a symbol's day).
fn stream(seed: u64, key: &str) -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(seed ^ blake(key))
}

/// What was made.
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub symbols: usize,
    pub days: usize,
    pub bars: usize,
    pub dividends: usize,
    pub splits: usize,
    pub seed: u64,
    pub start: String,
    pub end: String,
}

/// One symbol of the demo: ticker, name, exchange, ETF, first price, beta to the market,
/// sector, own volatility a day, dividend a quarter (fraction of the price).
struct Sym {
    t: &'static str,
    name: &'static str,
    ex: &'static str,
    etf: bool,
    p0: f64,
    beta: f64,
    sector: usize,
    vol: f64,
    div: f64,
}

const SECTORS: [&str; 7] =
    ["tech", "communication", "finance", "health", "energy", "consumer", "industry"];

macro_rules! s {
    ($t:literal, $n:literal, $ex:literal, $etf:literal, $p:literal, $b:literal, $s:literal, $v:literal, $d:literal) => {
        Sym { t: $t, name: $n, ex: $ex, etf: $etf, p0: $p, beta: $b, sector: $s, vol: $v, div: $d }
    };
}

/// Fifty stocks under their real names and eight ETFs (benchmarks and breadth), with
/// made-up prices: the names make the demo read like a market, the prices are synthetic.
const SYMS: [Sym; 58] = [
    s!("SPY", "SPDR S&P 500 ETF Trust", "ARCA", true, 200.0, 1.0, 9, 0.0015, 0.0045),
    s!("QQQ", "Invesco QQQ Trust", "NASDAQ", true, 110.0, 1.15, 0, 0.002, 0.0015),
    s!("IWM", "iShares Russell 2000 ETF", "ARCA", true, 110.0, 1.2, 9, 0.004, 0.003),
    s!(
        "DIA",
        "SPDR Dow Jones Industrial Average ETF Trust",
        "ARCA",
        true,
        170.0,
        0.9,
        9,
        0.002,
        0.004
    ),
    s!("XLK", "Technology Select Sector SPDR Fund", "ARCA", true, 42.0, 1.15, 0, 0.003, 0.002),
    s!("XLF", "Financial Select Sector SPDR Fund", "ARCA", true, 23.0, 1.1, 2, 0.003, 0.005),
    s!("XLE", "Energy Select Sector SPDR Fund", "ARCA", true, 60.0, 0.9, 4, 0.006, 0.008),
    s!("XLV", "Health Care Select Sector SPDR Fund", "ARCA", true, 70.0, 0.75, 3, 0.003, 0.004),
    s!("AAPL", "Apple Inc.", "NASDAQ", false, 26.0, 1.15, 0, 0.012, 0.0015),
    s!("MSFT", "Microsoft Corporation", "NASDAQ", false, 54.0, 1.05, 0, 0.011, 0.002),
    s!("NVDA", "NVIDIA Corporation", "NASDAQ", false, 8.0, 1.6, 0, 0.022, 0.0003),
    s!("AMZN", "Amazon.com, Inc.", "NASDAQ", false, 32.0, 1.2, 5, 0.015, 0.0),
    s!("META", "Meta Platforms, Inc.", "NASDAQ", false, 100.0, 1.25, 1, 0.017, 0.001),
    s!("GOOGL", "Alphabet Inc.", "NASDAQ", false, 37.0, 1.1, 1, 0.013, 0.0005),
    s!("AVGO", "Broadcom Inc.", "NASDAQ", false, 14.0, 1.3, 0, 0.016, 0.005),
    s!("TSLA", "Tesla, Inc.", "NASDAQ", false, 15.0, 1.8, 5, 0.028, 0.0),
    s!("AMD", "Advanced Micro Devices, Inc.", "NASDAQ", false, 2.5, 1.7, 0, 0.026, 0.0),
    s!("ORCL", "Oracle Corporation", "NYSE", false, 36.0, 0.95, 0, 0.012, 0.004),
    s!("CRM", "Salesforce, Inc.", "NYSE", false, 75.0, 1.2, 0, 0.016, 0.0),
    s!("ADBE", "Adobe Inc.", "NASDAQ", false, 95.0, 1.15, 0, 0.015, 0.0),
    s!("NFLX", "Netflix, Inc.", "NASDAQ", false, 110.0, 1.3, 1, 0.022, 0.0),
    s!("CRWD", "CrowdStrike Holdings, Inc.", "NASDAQ", false, 40.0, 1.4, 0, 0.024, 0.0),
    s!("INTC", "Intel Corporation", "NASDAQ", false, 34.0, 1.0, 0, 0.015, 0.008),
    s!("CSCO", "Cisco Systems, Inc.", "NASDAQ", false, 27.0, 0.9, 0, 0.011, 0.008),
    s!("JPM", "JPMorgan Chase & Co.", "NYSE", false, 63.0, 1.1, 2, 0.012, 0.007),
    s!("BAC", "Bank of America Corporation", "NYSE", false, 15.0, 1.25, 2, 0.015, 0.005),
    s!("GS", "The Goldman Sachs Group, Inc.", "NYSE", false, 170.0, 1.2, 2, 0.015, 0.005),
    s!("V", "Visa Inc.", "NYSE", false, 75.0, 0.95, 2, 0.011, 0.0018),
    s!("MA", "Mastercard Incorporated", "NYSE", false, 95.0, 1.0, 2, 0.012, 0.0015),
    s!("UNH", "UnitedHealth Group Incorporated", "NYSE", false, 115.0, 0.7, 3, 0.012, 0.004),
    s!("LLY", "Eli Lilly and Company", "NYSE", false, 75.0, 0.6, 3, 0.014, 0.006),
    s!("JNJ", "Johnson & Johnson", "NYSE", false, 100.0, 0.55, 3, 0.009, 0.007),
    s!("PFE", "Pfizer Inc.", "NYSE", false, 32.0, 0.6, 3, 0.012, 0.009),
    s!("MRK", "Merck & Co., Inc.", "NYSE", false, 53.0, 0.55, 3, 0.011, 0.008),
    s!("ABBV", "AbbVie Inc.", "NYSE", false, 57.0, 0.7, 3, 0.013, 0.01),
    s!("XOM", "Exxon Mobil Corporation", "NYSE", false, 78.0, 0.85, 4, 0.013, 0.009),
    s!("CVX", "Chevron Corporation", "NYSE", false, 95.0, 0.9, 4, 0.013, 0.01),
    s!("COP", "ConocoPhillips", "NYSE", false, 40.0, 1.1, 4, 0.018, 0.006),
    s!("WMT", "Walmart Inc.", "NYSE", false, 22.0, 0.55, 5, 0.009, 0.004),
    s!("COST", "Costco Wholesale Corporation", "NASDAQ", false, 150.0, 0.7, 5, 0.01, 0.0015),
    s!("PG", "The Procter & Gamble Company", "NYSE", false, 80.0, 0.45, 5, 0.008, 0.006),
    s!("KO", "The Coca-Cola Company", "NYSE", false, 42.0, 0.5, 5, 0.008, 0.008),
    s!("PEP", "PepsiCo, Inc.", "NASDAQ", false, 100.0, 0.5, 5, 0.008, 0.007),
    s!("HD", "The Home Depot, Inc.", "NYSE", false, 125.0, 0.95, 5, 0.011, 0.006),
    s!("MCD", "McDonald's Corporation", "NYSE", false, 118.0, 0.6, 5, 0.009, 0.007),
    s!("DIS", "The Walt Disney Company", "NYSE", false, 95.0, 1.0, 1, 0.013, 0.004),
    s!("CAT", "Caterpillar Inc.", "NYSE", false, 65.0, 1.15, 6, 0.014, 0.008),
    s!("GE", "GE Aerospace", "NYSE", false, 30.0, 1.1, 6, 0.016, 0.003),
    s!("BA", "The Boeing Company", "NYSE", false, 125.0, 1.25, 6, 0.017, 0.006),
    s!("HON", "Honeywell International Inc.", "NASDAQ", false, 100.0, 0.95, 6, 0.01, 0.006),
    s!(
        "IBM",
        "International Business Machines Corporation",
        "NYSE",
        false,
        120.0,
        0.9,
        0,
        0.011,
        0.012
    ),
    s!("QCOM", "QUALCOMM Incorporated", "NASDAQ", false, 50.0, 1.25, 0, 0.017, 0.009),
    s!("TXN", "Texas Instruments Incorporated", "NASDAQ", false, 55.0, 1.05, 0, 0.013, 0.007),
    s!("AMAT", "Applied Materials, Inc.", "NASDAQ", false, 18.0, 1.45, 0, 0.02, 0.003),
    s!("WFC", "Wells Fargo & Company", "NYSE", false, 48.0, 1.15, 2, 0.014, 0.007),
    s!("MS", "Morgan Stanley", "NYSE", false, 26.0, 1.3, 2, 0.016, 0.007),
    s!("TMO", "Thermo Fisher Scientific Inc.", "NYSE", false, 140.0, 0.85, 3, 0.012, 0.0015),
    s!("ABT", "Abbott Laboratories", "NYSE", false, 40.0, 0.7, 3, 0.01, 0.006),
];

/// The level each series ends at: a whole series is scaled by one factor so that its last
/// close lands here (returns, gaps and P&F shapes stay as drawn). Round, plausible levels
/// for the names; the prices are no quotes.
const END_PRICE: [(&str, f64); 58] = [
    ("SPY", 600.0),
    ("QQQ", 520.0),
    ("IWM", 230.0),
    ("DIA", 440.0),
    ("XLK", 250.0),
    ("XLF", 52.0),
    ("XLE", 90.0),
    ("XLV", 145.0),
    ("AAPL", 240.0),
    ("MSFT", 460.0),
    ("NVDA", 160.0),
    ("AMZN", 215.0),
    ("META", 650.0),
    ("GOOGL", 210.0),
    ("AVGO", 300.0),
    ("TSLA", 380.0),
    ("AMD", 170.0),
    ("ORCL", 210.0),
    ("CRM", 260.0),
    ("ADBE", 420.0),
    ("NFLX", 95.0),
    ("CRWD", 420.0),
    ("INTC", 30.0),
    ("CSCO", 68.0),
    ("JPM", 280.0),
    ("BAC", 48.0),
    ("GS", 640.0),
    ("V", 340.0),
    ("MA", 560.0),
    ("UNH", 330.0),
    ("LLY", 820.0),
    ("JNJ", 170.0),
    ("PFE", 26.0),
    ("MRK", 92.0),
    ("ABBV", 210.0),
    ("XOM", 115.0),
    ("CVX", 155.0),
    ("COP", 98.0),
    ("WMT", 98.0),
    ("COST", 930.0),
    ("PG", 160.0),
    ("KO", 70.0),
    ("PEP", 150.0),
    ("HD", 390.0),
    ("MCD", 300.0),
    ("DIS", 115.0),
    ("CAT", 420.0),
    ("GE", 260.0),
    ("BA", 210.0),
    ("HON", 220.0),
    ("IBM", 260.0),
    ("QCOM", 165.0),
    ("TXN", 190.0),
    ("AMAT", 190.0),
    ("WFC", 78.0),
    ("MS", 140.0),
    ("TMO", 520.0),
    ("ABT", 128.0),
];

fn normal(r: &mut ChaCha8Rng) -> f64 {
    // Box-Muller.
    let (u, v): (f64, f64) = (r.random::<f64>().max(1e-12), r.random());
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Makes the demo market in `dir` (a store: `bars/`, `meta/`), replacing what was there.
pub fn build(dir: &Path, spec: &Spec) -> Result<Summary, String> {
    let mut days = days(spec.start, spec.end);
    // The session played as today, drawn by the same model as one more day.
    let play = next_day(spec.end);
    days.push(play);
    let n = days.len();
    let closed = n - 1;

    // The market: three regimes (drift, volatility a day) and their switching.
    let regimes = [(0.0007, 0.007), (0.0, 0.011), (-0.0012, 0.022)];
    let stay = [0.985, 0.95, 0.93];
    let mut state = 0usize;
    let mut market = Vec::with_capacity(n);
    for d in &days {
        let mut rng = stream(spec.seed, &format!("market {d}"));
        if rng.random::<f64>() > stay[state] {
            state = match state {
                0 => 1,
                1 => {
                    if rng.random::<f64>() < 0.6 {
                        0
                    } else {
                        2
                    }
                }
                _ => 1,
            };
        }
        let (mu, sd) = regimes[state];
        market.push((mu + sd * normal(&mut rng), state));
    }
    let sectors: Vec<Vec<f64>> = (0..SECTORS.len())
        .map(|k| {
            let mut x = 0.0;
            days.iter()
                .map(|d| {
                    let mut rng = stream(spec.seed, &format!("sector {k} {d}"));
                    // A slow sector trend with its own noise.
                    x = 0.995 * x + 0.00002 * normal(&mut rng);
                    x + 0.004 * normal(&mut rng)
                })
                .collect()
        })
        .collect();

    let ts: Vec<i64> = days.iter().map(|d| norsty_core::time::ny_at(*d, 0, 0)).collect();
    // (symbol, ts, o, h, l, c, v, n, vw) and (symbol, ex_date, rate, payable_date).
    let mut bar_rows: Vec<(&str, i64, [f64; 5], i64, f64)> = Vec::new();
    let mut div_rows: Vec<(&str, Date, f64, Date)> = Vec::new();
    let split_at = days.iter().position(|d| *d >= date(2024, 6, 10)).unwrap_or(n);
    let (mut bars, mut divs) = (0usize, 0usize);
    let mut universe = Vec::new();
    let mut minute_rows: Vec<(&str, Date, f64, f64, f64, f64, f64)> = Vec::new();
    let mut today_rows: Vec<(&str, Date, f64, f64, f64, f64, f64)> = Vec::new();
    {
        for s in &SYMS {
            let marks = (bar_rows.len(), minute_rows.len(), today_rows.len(), div_rows.len());
            let mut r = ChaCha8Rng::seed_from_u64(spec.seed ^ blake(s.t));
            let mut c = s.p0;
            let mut var = s.vol * s.vol;
            // Four report days a year at the symbol's own phase.
            let phase = r.random_range(0..63usize);
            let base_v =
                2.0e9 / s.p0.max(1.0) * if s.etf { 3.0 } else { 1.0 } * r.random_range(0.3..1.7);
            // The drift that pays for the symbol's variance (so a price does not decay by
            // σ²/2 a day) and its own alpha, a few percent a year either way.
            let var_day = s.beta * s.beta * 1.2e-4
                + s.vol * s.vol
                + if s.etf { 0.0 } else { 16.0 * s.vol * s.vol / 63.0 };
            let drift = 0.5 * var_day + r.random_range(-0.03..0.04) / 252.0;
            let mut dvs = Vec::with_capacity(n);
            let mut closes = Vec::with_capacity(n);
            let mut ranges = Vec::with_capacity(n);
            for i in 0..n {
                let mut r = stream(spec.seed, &format!("{} {}", s.t, days[i]));
                let (m, regime) = market[i];
                // GARCH(1,1) on the symbol's own noise, louder in a bear market.
                let g = var.sqrt() * normal(&mut r);
                var = s.vol * s.vol * 0.05 + 0.1 * g * g + 0.85 * var;
                let eps = g * if regime == 2 { 1.4 } else { 1.0 };
                let report = !s.etf && (i + phase) % 63 == 0;
                let jump = if report { 4.0 * s.vol * normal(&mut r) } else { 0.0 };
                let sec = if s.sector < SECTORS.len() { sectors[s.sector][i] } else { 0.0 };
                let ret = (drift + s.beta * m + 0.6 * sec + eps + jump).clamp(-0.45, 0.6);
                let gap = if report { jump * 0.7 } else { 0.25 * ret + 0.002 * normal(&mut r) };
                let mut o = c * (1.0 + gap);
                let mut close = c * (1.0 + ret);
                // The 10:1 split of NVDA on 2024-06-10: prices from then on are a tenth.
                if s.t == "NVDA" && i == split_at {
                    o /= 10.0;
                    close /= 10.0;
                }
                let span = (var.sqrt() * (0.6 + r.random::<f64>())).max(0.002);
                let h = o.max(close) * (1.0 + span * r.random::<f64>());
                let l = o.min(close) * (1.0 - span * r.random::<f64>());
                let vol = base_v
                    * (1.0 + 25.0 * ret.abs() + if report { 2.0 } else { 0.0 })
                    * r.random_range(0.6..1.4)
                    * if s.t == "NVDA" && i >= split_at { 10.0 } else { 1.0 };
                let (o, h, l, close) = (round2(o), round2(h), round2(l), round2(close.max(0.05)));
                let vw = round2((h + l + close) / 3.0);
                let trades = (vol / r.random_range(80.0..200.0)) as i64;
                if i == closed {
                    today_rows.push((s.t, days[i], o, h, l, close, vol.round()));
                    continue;
                }
                bar_rows.push((s.t, ts[i], [o, h, l, close, vol.round()], trades, vw));
                bars += 1;
                if i + MINUTE_DAYS >= closed {
                    minute_rows.push((s.t, days[i], o, h, l, close, vol.round()));
                }
                dvs.push(close * vol);
                closes.push(close);
                ranges.push((h - l) / close.max(0.01));
                // Dividends: the third Friday of the last month of each quarter.
                let d = days[i];
                if s.div > 0.0
                    && matches!(d.month(), 3 | 6 | 9 | 12)
                    && d == nth(d.year(), d.month(), Weekday::Friday, 3)
                {
                    let pay = d.saturating_add(jiff::Span::new().days(14));
                    div_rows.push((s.t, d, round2(close * s.div).max(0.01), pay));
                    divs += 1;
                }
                c = close;
            }
            // One factor for the whole series, so its last close lands on its level.
            let k = END_PRICE
                .iter()
                .find(|(t, _)| *t == s.t)
                .map_or(1.0, |(_, end)| end / closes.last().copied().unwrap_or(*end).max(0.01));
            let scale = |x: f64| round2(x * k).max(0.01);
            // Volume in shares goes the other way, so the money traded stays as drawn.
            let shares = |v: f64| (v / k).round();
            for row in &mut bar_rows[marks.0..] {
                row.2[..4].iter_mut().for_each(|x| *x = scale(*x));
                row.2[4] = shares(row.2[4]);
                row.4 = scale(row.4);
            }
            for row in minute_rows[marks.1..].iter_mut().chain(&mut today_rows[marks.2..]) {
                (row.2, row.3, row.4, row.5) =
                    (scale(row.2), scale(row.3), scale(row.4), scale(row.5));
                row.6 = shares(row.6);
            }
            for row in &mut div_rows[marks.3..] {
                row.2 = scale(row.2);
            }
            closes.iter_mut().for_each(|x| *x *= k);
            let med = |v: &mut Vec<f64>| {
                v.sort_by(f64::total_cmp);
                v.get(v.len() / 2).copied().unwrap_or(0.0)
            };
            let last = *closes.last().unwrap_or(&0.0);
            universe.push((s, med(&mut dvs), med(&mut closes.clone()), last, med(&mut ranges)));
        }
    }

    let _ = std::fs::remove_dir_all(dir.join("bars"));
    let _ = std::fs::remove_dir_all(dir.join("meta"));
    std::fs::create_dir_all(dir.join("bars/tf=1440")).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_dir_all(dir.join("bars/tf=1"));
    std::fs::create_dir_all(dir.join("meta")).map_err(|e| e.to_string())?;
    bar_rows.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    let px = |k: usize| Col::F64(bar_rows.iter().map(|r| Some(r.2[k])).collect());
    write(
        &Frame::new()
            .with("symbol", texts(bar_rows.iter().map(|r| r.0)))
            .with("ts", Col::Ts(bar_rows.iter().map(|r| Some(r.1)).collect()))
            .with("o", px(0))
            .with("h", px(1))
            .with("l", px(2))
            .with("c", px(3))
            .with("v", px(4))
            .with("n", Col::I64(bar_rows.iter().map(|r| Some(r.3)).collect()))
            .with("vw", Col::F64(bar_rows.iter().map(|r| Some(r.4)).collect()))
            .with("tf", Col::I64(vec![Some(1440); bar_rows.len()])),
        &dir.join("bars/tf=1440/daily.parquet"),
    )?;
    let mut minute_out = Vec::new();
    let minutes = minute_bars(&mut minute_out, &minute_rows, spec.seed);
    let ny_year = |t: i64| norsty_core::time::ny_date(t).year();
    let utc_year = |t: i64| {
        jiff::Timestamp::from_second(t)
            .map_or(0, |x| x.to_zoned_datetime(jiff::tz::TimeZone::UTC).year())
    };
    let _ = ny_year;
    for y in minute_rows.iter().map(|r| r.1.year()).collect::<std::collections::BTreeSet<_>>() {
        let d = dir.join(format!("bars/tf=1/year={y}"));
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        for sym in SYMS.iter().map(|x| x.t) {
            // The year of the time in UTC, as the SQL's `year(ts::TIMESTAMPTZ)` was.
            let mut rows: Vec<&Minute> =
                minute_out.iter().filter(|m| m.symbol == sym && utc_year(m.ts) == y).collect();
            rows.sort_by_key(|m| m.ts);
            let q =
                |g: &dyn Fn(&Minute) -> i64| Col::I64(rows.iter().map(|m| Some(g(m))).collect());
            write(
                &Frame::new()
                    .with("ts", Col::Ts(rows.iter().map(|m| Some(m.ts)).collect()))
                    .with("o", q(&|m| m.px[0]))
                    .with("h", q(&|m| m.px[1]))
                    .with("l", q(&|m| m.px[2]))
                    .with("c", q(&|m| m.px[3]))
                    .with("v", q(&|m| m.v))
                    .with("session", texts(rows.iter().map(|m| m.session))),
                &d.join(format!("{sym}.parquet")),
            )?;
        }
    }
    let mut today_out = Vec::new();
    minute_bars(&mut today_out, &today_rows, spec.seed);
    today_out.sort_by_key(|m| (m.symbol, m.ts));
    let q = |g: &dyn Fn(&Minute) -> i64| Col::I64(today_out.iter().map(|m| Some(g(m))).collect());
    write(
        &Frame::new()
            .with("symbol", texts(today_out.iter().map(|m| m.symbol)))
            .with("ts", Col::Ts(today_out.iter().map(|m| Some(m.ts)).collect()))
            .with("o", q(&|m| m.px[0]))
            .with("h", q(&|m| m.px[1]))
            .with("l", q(&|m| m.px[2]))
            .with("c", q(&|m| m.px[3]))
            .with("v", q(&|m| m.v))
            .with("session", texts(today_out.iter().map(|m| m.session))),
        &dir.join(TODAY),
    )?;
    div_rows.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
    write(
        &Frame::new()
            .with("symbol", texts(div_rows.iter().map(|r| r.0)))
            .with(
                "ex_date",
                Col::Date(div_rows.iter().map(|r| Some(crate::pq::days(r.1))).collect()),
            )
            .with("rate", Col::F64(div_rows.iter().map(|r| Some(r.2)).collect()))
            .with("special", Col::Bool(vec![Some(false); div_rows.len()]))
            .with(
                "payable_date",
                Col::Date(div_rows.iter().map(|r| Some(crate::pq::days(r.3))).collect()),
            ),
        &dir.join("meta/dividends.parquet"),
    )?;
    write(
        &Frame::new()
            .with("symbol", texts(["NVDA"].into_iter()))
            .with("ex_date", Col::Date(vec![parse_date("2024-06-10")]))
            .with("ratio", Col::F64(vec![Some(10.0)])),
        &dir.join("meta/splits.parquet"),
    )?;
    let early_s = |d: &Date, a: &'static str, b: &'static str| if early(*d) { a } else { b };
    let day_s: Vec<String> = days.iter().map(ToString::to_string).collect();
    write(
        &Frame::new()
            .with("date", texts(day_s.iter().map(String::as_str)))
            .with("open", texts(days.iter().map(|_| "09:30")))
            .with("close", texts(days.iter().map(|d| early_s(d, "13:00", "16:00"))))
            .with("session_open", texts(days.iter().map(|_| "04:00")))
            .with("session_close", texts(days.iter().map(|d| early_s(d, "17:00", "20:00")))),
        &dir.join("meta/calendar.parquet"),
    )?;
    let first = ts.first().copied().unwrap_or_default();
    let yes = |n: usize| Col::Bool(vec![Some(true); n]);
    let k = SYMS.len();
    write(
        &Frame::new()
            .with("symbol", texts(SYMS.iter().map(|s| s.t)))
            .with("name", texts(SYMS.iter().map(|s| s.name)))
            .with("exchange", texts(SYMS.iter().map(|s| s.ex)))
            .with("tradable", yes(k))
            .with("fractionable", yes(k))
            .with("shortable", yes(k))
            .with("easy_to_borrow", yes(k))
            .with("marginable", yes(k))
            .with("is_etf", Col::Bool(SYMS.iter().map(|s| Some(s.etf)).collect()))
            .with("noncommon", Col::Bool(vec![Some(false); k]))
            .with("status", texts(SYMS.iter().map(|_| "active")))
            .with("first_seen", Col::Date(vec![Some(crate::pq::days(spec.start)); k]))
            .with("inactive_since", Col::Date(vec![None; k])),
        &dir.join("meta/assets.parquet"),
    )?;
    let m = universe.len();
    write(
        &Frame::new()
            .with("symbol", texts(universe.iter().map(|u| u.0.t)))
            .with("med_dv", Col::F64(universe.iter().map(|u| Some(u.1)).collect()))
            .with("med_price", Col::F64(universe.iter().map(|u| Some(u.2)).collect()))
            .with("last_price", Col::F64(universe.iter().map(|u| Some(u.3)).collect()))
            .with("ndays", Col::I64(vec![Some(n as i64); m]))
            .with("med_range", Col::F64(universe.iter().map(|u| Some(u.4)).collect()))
            .with("first_ts", Col::Ts(vec![Some(first); m]))
            .with("name", texts(universe.iter().map(|u| u.0.name)))
            .with("exchange", texts(universe.iter().map(|u| u.0.ex)))
            .with("is_etf", Col::Bool(universe.iter().map(|u| Some(u.0.etf)).collect()))
            .with("noncommon", Col::Bool(vec![Some(false); m]))
            .with("context", Col::Bool(vec![Some(false); m])),
        &dir.join("meta/universe.parquet"),
    )?;
    let summary = Summary {
        symbols: SYMS.len(),
        days: closed,
        bars: bars + minutes,
        dividends: divs,
        splits: 1,
        seed: spec.seed,
        start: spec.start.to_string(),
        end: spec.end.to_string(),
    };
    std::fs::write(
        dir.join("meta/demo.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "what": "the Norsty demo market: made up by a seeded model, not real prices",
            "generator": GENERATOR,
            "summary": summary,
            "today": play.to_string(),
        }))
        .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    Ok(summary)
}

/// Whether `dir` holds the demo market.
pub fn is_demo(dir: &Path) -> bool {
    dir.join("meta/demo.json").exists()
}

/// The last day of the demo in `dir`, if it is one.
pub fn built_to(dir: &Path) -> Option<Date> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("meta/demo.json")).ok()?).ok()?;
    v["summary"]["end"].as_str()?.parse().ok()
}

/// Builds the demo in `dir` when it is missing or ends before the last closed day; the
/// state beside the bars (emulator, journals) is kept. `Some` when it was built.
pub fn ensure(dir: &Path) -> Result<Option<Summary>, String> {
    let spec = Spec::default();
    let same = std::fs::read(dir.join("meta/demo.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .is_some_and(|v| v["generator"].as_u64() == Some(u64::from(GENERATOR)));
    if same && built_to(dir).is_some_and(|e| e >= spec.end) {
        return Ok(None);
    }
    build(dir, &spec).map(Some)
}

/// 1-minute bars of the given daily bars: 30 minutes of pre-market, the 390 minutes of the
/// session (a bridge from the open to the close that touches the high and the low, with
/// the volume in a U shape) and 30 minutes of after-hours. Prices as integers of 1/10,000.
fn minute_bars<'a>(
    out: &mut Vec<Minute<'a>>,
    rows: &[(&'a str, Date, f64, f64, f64, f64, f64)],
    seed: u64,
) -> usize {
    let mut count = 0;
    let q = |x: f64| (x * 1e4).round() as i64;
    for (sym, day, o, h, l, c, v) in rows {
        let mut r = stream(seed, &format!("minutes {sym} {day}"));
        let n = if early(*day) { 210 } else { 390 };
        // A random walk, bent to end at the close, then stretched to touch the high and low.
        let mut w = vec![0.0f64; n + 1];
        for k in 1..=n {
            w[k] = w[k - 1] + normal(&mut r);
        }
        let end = w[n];
        let mut p: Vec<f64> = (0..=n).map(|k| w[k] - end * k as f64 / n as f64).collect();
        let (lo, hi) = p.iter().fold((0.0f64, 0.0f64), |a, x| (a.0.min(*x), a.1.max(*x)));
        let up_room = h - o.max(*c);
        let down_room = o.min(*c) - l;
        for (k, x) in p.iter_mut().enumerate() {
            let base = o + (c - o) * k as f64 / n as f64;
            let dev = if *x >= 0.0 {
                if hi > 0.0 { *x / hi * up_room } else { 0.0 }
            } else if lo < 0.0 {
                *x / -lo * down_room
            } else {
                0.0
            };
            *x = (base + dev).clamp(*l, *h);
        }
        let at = |hh: i8, mm: i8, k: usize| norsty_core::time::ny_at(*day, hh, mm) + k as i64 * 60;
        let weight: Vec<f64> = (0..n)
            .map(|k| {
                let x = k as f64 / n as f64;
                1.0 + 3.0 * (2.0 * x - 1.0).powi(2)
            })
            .collect();
        let wsum: f64 = weight.iter().sum();
        let (mut top, mut bottom) = (0usize, 0usize);
        for k in 0..n {
            if p[k + 1] > p[top + 1] {
                top = k;
            }
            if p[k + 1] < p[bottom + 1] {
                bottom = k;
            }
        }
        for k in 0..n {
            let (a, z) = (p[k], p[k + 1]);
            let wig = (z - a).abs() * 0.3 + a * 0.0004;
            let mut bh = a.max(z) + wig * r.random::<f64>();
            let mut bl = a.min(z) - wig * r.random::<f64>();
            bh = bh.min(*h);
            bl = bl.max(*l);
            if k == top {
                bh = *h;
            }
            if k == bottom {
                bl = *l;
            }
            let vol = (v * weight[k] / wsum * r.random_range(0.6..1.4)).round() as i64;
            out.push(Minute {
                symbol: sym,
                ts: at(9, 30, k),
                px: [q(a), q(bh), q(bl), q(z)],
                v: vol,
                session: "rth",
            });
            count += 1;
        }
        // Thin extended hours around the session.
        let close_h: i8 = if n == 210 { 13 } else { 16 };
        for (session, hh, mm, from) in [("pre", 9i8, 0i8, *o), ("post", close_h, 0i8, *c)] {
            let mut x = from;
            for k in 0..30 {
                let y = (x * (1.0 + 0.0006 * normal(&mut r))).max(0.01);
                let vol = (v * 0.0004 * r.random_range(0.2..1.5)).round() as i64;
                out.push(Minute {
                    symbol: sym,
                    ts: at(hh, mm, k),
                    px: [q(x), q(x.max(y)), q(x.min(y)), q(y)],
                    v: vol,
                    session,
                });
                x = y;
                count += 1;
            }
        }
    }
    count
}

/// One made-up 1-minute bar (prices in 1/10,000).
struct Minute<'a> {
    symbol: &'a str,
    ts: i64,
    px: [i64; 4],
    v: i64,
    session: &'static str,
}

fn blake(s: &str) -> u64 {
    let h = blake3::hash(s.as_bytes());
    u64::from_le_bytes(h.as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nyse_days() {
        // 2024: 252 exchange days; Good Friday 2024-03-29 and Juneteenth are closed.
        let d = days(date(2024, 1, 1), date(2024, 12, 31));
        assert_eq!(d.len(), 252);
        assert!(!d.contains(&date(2024, 3, 29)) && !d.contains(&date(2024, 6, 19)));
        assert!(early(date(2024, 11, 29)) && early(date(2024, 12, 24)) && early(date(2024, 7, 3)));
    }

    #[test]
    fn the_played_session_is_the_next_day_and_stays_out_of_the_bars() {
        let dir = tempfile::tempdir().expect("dir");
        let spec = Spec { seed: 13, start: date(2024, 1, 2), end: date(2024, 3, 28) };
        build(dir.path(), &spec).expect("build");
        // 2024-03-29 is Good Friday: the played day is the Monday after.
        let play = next_day(spec.end);
        assert_eq!(play, date(2024, 4, 1));
        let daily = crate::pq::read(&dir.path().join("bars/tf=1440/daily.parquet"), None, &[])
            .expect("daily");
        let last = daily.i64s("ts").into_iter().flatten().max().expect("bars");
        assert_eq!(norsty_core::time::ny_date(last), spec.end);
        let today = crate::pq::read(&dir.path().join(TODAY), None, &[]).expect("today");
        let aapl: Vec<i64> = (0..today.len())
            .filter(|&i| today.strs("symbol")[i].as_deref() == Some("AAPL"))
            .filter_map(|i| today.i64s("ts")[i])
            .collect();
        assert_eq!(aapl.len(), 390 + 60, "a regular session and an hour of extended trading");
        assert!(aapl.iter().all(|t| norsty_core::time::ny_date(*t) == play));
    }
}
