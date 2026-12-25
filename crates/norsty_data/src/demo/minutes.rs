//! Minutes that agree with their daily bar.

use norsty_market::sessions::early;
use rand::Rng;

use super::draw::{normal, stream};
use super::series::Drawn;

/// 1-minute bars of the given daily bars: 30 minutes of pre-market, the 390 minutes of the
/// session (a bridge from the open to the close that touches the high and the low, with
/// the volume in a U shape) and 30 minutes of after-hours. Prices as integers of 1/10,000.
pub(super) fn minute_bars<'a>(
    rows: impl IntoIterator<Item = &'a Drawn<'a>>,
    seed: u64,
) -> Vec<Minute<'a>> {
    let mut out = Vec::new();
    let q = |x: f64| (x * 1e4).round() as i64;
    for Drawn { symbol: sym, day, px: [o, h, l, c], volume: v, trades: _, vwap: _ } in rows {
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
        let at =
            |hh: i8, mm: i8, k: usize| norsty_market::time::ny_at(*day, hh, mm) + k as i64 * 60;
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
            }
        }
    }
    out
}

/// One made-up 1-minute bar (prices in 1/10,000).
pub(super) struct Minute<'a> {
    pub(super) symbol: &'a str,
    pub(super) ts: i64,
    pub(super) px: [i64; 4],
    pub(super) v: i64,
    pub(super) session: &'static str,
}
