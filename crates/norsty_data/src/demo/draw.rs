//! Seeded draws: every day of the market and of a symbol has a stream of its own, so a later
//! demo keeps the days of an earlier one.

use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// A stream of its own for one key (a day of the market, a symbol's day).
pub(super) fn stream(seed: u64, key: &str) -> ChaCha8Rng {
    ChaCha8Rng::seed_from_u64(seed ^ blake(key))
}

pub(super) fn blake(s: &str) -> u64 {
    let h = blake3::hash(s.as_bytes());
    u64::from_le_bytes(h.as_bytes()[..8].try_into().unwrap_or([0; 8]))
}

pub(super) fn normal(r: &mut ChaCha8Rng) -> f64 {
    // Box-Muller.
    let (u, v): (f64, f64) = (r.random::<f64>().max(1e-12), r.random());
    (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
}

pub(super) fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}
