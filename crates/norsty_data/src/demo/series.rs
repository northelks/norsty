//! The daily series: a market factor that switches between regimes, a factor per sector, and
//! each symbol's own noise with volatility clustering, report days, a split and dividends.

use jiff::civil::{Date, Weekday, date};
use norsty_market::sessions::nth;
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

use super::draw::{blake, normal, round2, stream};
use super::symbols::{SECTORS, Sym, end_price};

/// The day of the demo's one split, 10:1.
pub(super) const SPLIT: (&str, Date, f64) = ("NVDA", date(2024, 6, 10), 10.0);

/// What every symbol shares: the days, the market's move and regime, the sectors' moves.
pub(super) struct World {
    seed: u64,
    pub(super) days: Vec<Date>,
    market: Vec<(f64, usize)>,
    sectors: Vec<Vec<f64>>,
}

impl World {
    pub(super) fn new(seed: u64, days: Vec<Date>) -> Self {
        let (market, sectors) = (market(seed, &days), sectors(seed, &days));
        Self { seed, days, market, sectors }
    }
}

/// The market's day: its return and its regime (calm bull, choppy, bear).
fn market(seed: u64, days: &[Date]) -> Vec<(f64, usize)> {
    // Drift and volatility a day, and the chance to stay in the regime.
    let regimes = [(0.0007, 0.007), (0.0, 0.011), (-0.0012, 0.022)];
    let stay = [0.985, 0.95, 0.93];
    let mut state = 0usize;
    let day = |d: &Date| {
        let mut rng = stream(seed, &format!("market {d}"));
        if rng.random::<f64>() > stay[state] {
            state = match state {
                1 if rng.random::<f64>() < 0.6 => 0,
                1 => 2,
                _ => 1,
            };
        }
        let (mu, sd) = regimes[state];
        (mu + sd * normal(&mut rng), state)
    };
    days.iter().map(day).collect()
}

fn sectors(seed: u64, days: &[Date]) -> Vec<Vec<f64>> {
    let sector = |k: usize| {
        let mut x = 0.0;
        let day = |d: &Date| {
            let mut rng = stream(seed, &format!("sector {k} {d}"));
            // A slow sector trend with its own noise.
            x = 0.995 * x + 0.00002 * normal(&mut rng);
            x + 0.004 * normal(&mut rng)
        };
        days.iter().map(day).collect()
    };
    (0..SECTORS.len()).map(sector).collect()
}

/// A made-up day of a symbol.
pub(super) struct Drawn<'a> {
    pub(super) symbol: &'a str,
    pub(super) day: Date,
    /// Open, high, low, close.
    pub(super) px: [f64; 4],
    pub(super) volume: f64,
    pub(super) trades: i64,
    pub(super) vwap: f64,
}

pub(super) struct Dividend<'a> {
    pub(super) symbol: &'a str,
    pub(super) ex: Date,
    pub(super) rate: f64,
    pub(super) payable: Date,
}

/// A symbol's days, one a day of the world, and the dividends it paid before the last, which
/// is the day played as today.
pub(super) fn series(s: &Sym, world: &World) -> (Vec<Drawn<'static>>, Vec<Dividend<'static>>) {
    let (n, seed) = (world.days.len(), world.seed);
    let split_at = world.days.iter().position(|d| *d >= SPLIT.1).unwrap_or(n);
    let splits = s.t == SPLIT.0;
    let mut r = ChaCha8Rng::seed_from_u64(seed ^ blake(s.t));
    let mut c = s.p0;
    let mut var = s.vol * s.vol;
    // Four report days a year at the symbol's own phase.
    let phase = r.random_range(0..63usize);
    let base_v = 2.0e9 / s.p0.max(1.0) * if s.etf { 3.0 } else { 1.0 } * r.random_range(0.3..1.7);
    // The drift that pays for the symbol's variance (so a price does not decay by
    // σ²/2 a day) and its own alpha, a few percent a year either way.
    let var_day = s.beta * s.beta * 1.2e-4
        + s.vol * s.vol
        + if s.etf { 0.0 } else { 16.0 * s.vol * s.vol / 63.0 };
    let drift = 0.5 * var_day + r.random_range(-0.03..0.04) / 252.0;
    let mut days = Vec::with_capacity(n);
    let mut paid = Vec::new();
    for (i, &day) in world.days.iter().enumerate() {
        let mut r = stream(seed, &format!("{} {day}", s.t));
        let (m, regime) = world.market[i];
        // GARCH(1,1) on the symbol's own noise, louder in a bear market.
        let g = var.sqrt() * normal(&mut r);
        var = s.vol * s.vol * 0.05 + 0.1 * g * g + 0.85 * var;
        let eps = g * if regime == 2 { 1.4 } else { 1.0 };
        let report = !s.etf && (i + phase) % 63 == 0;
        let jump = if report { 4.0 * s.vol * normal(&mut r) } else { 0.0 };
        let sec = world.sectors.get(s.sector).map_or(0.0, |sector| sector[i]);
        let ret = (drift + s.beta * m + 0.6 * sec + eps + jump).clamp(-0.45, 0.6);
        let gap = if report { jump * 0.7 } else { 0.25 * ret + 0.002 * normal(&mut r) };
        let mut o = c * (1.0 + gap);
        let mut close = c * (1.0 + ret);
        if splits && i == split_at {
            o /= SPLIT.2;
            close /= SPLIT.2;
        }
        let span = (var.sqrt() * (0.6 + r.random::<f64>())).max(0.002);
        let h = o.max(close) * (1.0 + span * r.random::<f64>());
        let l = o.min(close) * (1.0 - span * r.random::<f64>());
        let vol = base_v
            * (1.0 + 25.0 * ret.abs() + if report { 2.0 } else { 0.0 })
            * r.random_range(0.6..1.4)
            * if splits && i >= split_at { SPLIT.2 } else { 1.0 };
        let (o, h, l, close) = (round2(o), round2(h), round2(l), round2(close.max(0.05)));
        let trades = (vol / r.random_range(80.0..200.0)) as i64;
        days.push(Drawn {
            symbol: s.t,
            day,
            px: [o, h, l, close],
            volume: vol.round(),
            trades,
            vwap: round2((h + l + close) / 3.0),
        });
        // Dividends: the third Friday of the last month of each quarter.
        if i + 1 < n
            && s.div > 0.0
            && matches!(day.month(), 3 | 6 | 9 | 12)
            && day == nth(day.year(), day.month(), Weekday::Friday, 3)
        {
            let payable = day.saturating_add(jiff::Span::new().days(14));
            let rate = round2(close * s.div).max(0.01);
            paid.push(Dividend { symbol: s.t, ex: day, rate, payable });
        }
        c = close;
    }
    land(s, &mut days, &mut paid);
    (days, paid)
}

/// One factor for the whole series, so its last close (before today's) lands on its level.
fn land(s: &Sym, days: &mut [Drawn], paid: &mut [Dividend]) {
    let last = days.iter().rev().nth(1).map(|d| d.px[3]);
    let k = end_price(s.t).map_or(1.0, |end| end / last.unwrap_or(end).max(0.01));
    let scale = |x: f64| round2(x * k).max(0.01);
    for d in days {
        d.px = d.px.map(scale);
        d.vwap = scale(d.vwap);
        // Volume in shares goes the other way, so the money traded stays as drawn.
        d.volume = (d.volume / k).round();
    }
    for p in paid {
        p.rate = scale(p.rate);
    }
}
