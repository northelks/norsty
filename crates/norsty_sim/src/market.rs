//! Synthetic markets. A token string such as `X5 O3 X6` becomes close-only bars that build
//! exactly that chart (checked by building it back); random walks and markets drawn from
//! token n-gram odds come from a seed.

use norsty_pnf::construction::{Bar, Kind, Scale};
use norsty_pnf::{Method, ScaleKind};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;

/// The level a synthetic chart starts at: about 100 on a 1% box.
pub const START_LEVEL: i64 = 463;

/// A column as kind and length in boxes.
pub type Column = (Kind, i64);

/// Parses `X5 O3 X6` (marks after the length are ignored).
pub fn parse(tokens: &str) -> Result<Vec<Column>, String> {
    tokens
        .split_whitespace()
        .map(|t| {
            let kind = match t.chars().next() {
                Some('X') => Kind::X,
                Some('O') => Kind::O,
                _ => return Err(format!("a token starts with X or O: {t}")),
            };
            let digits: String = t[1..].chars().take_while(char::is_ascii_digit).collect();
            let len = digits.parse::<i64>().map_err(|_| format!("a token has a length: {t}"))?;
            Ok((kind, len))
        })
        .collect()
}

/// The levels each column spans, each next column starting one box from the end of the
/// one before (as a 3-box reversal chart always does).
#[must_use]
pub fn levels(columns: &[Column]) -> Vec<(Kind, i64, i64)> {
    let mut out: Vec<(Kind, i64, i64)> = Vec::with_capacity(columns.len());
    for &(kind, len) in columns {
        let col = match (out.last(), kind) {
            (None, Kind::X) => (kind, START_LEVEL, START_LEVEL + len - 1),
            (None, Kind::O) => (kind, START_LEVEL - len + 1, START_LEVEL),
            (Some(&(_, _, hi)), Kind::O) => (kind, hi - len, hi - 1),
            (Some(&(_, lo, _)), Kind::X) => (kind, lo + 1, lo + len),
        };
        out.push(col);
    }
    out
}

/// Close-only bars that build `columns` on a `box_pct` box, `bars_per_box` bars a box.
#[must_use]
pub fn bars(columns: &[Column], box_pct: f64, bars_per_box: usize) -> Vec<Bar> {
    let Ok(scale) = Scale::new(ScaleKind::Pct, box_pct) else { return Vec::new() };
    let mut closes: Vec<f64> = Vec::new();
    let spans = levels(columns);
    // A first bar at the level before the first column, so the first column forms.
    if let Some(&(kind, lo, hi)) = spans.first() {
        let before = match kind {
            Kind::X => lo,
            Kind::O => hi,
        };
        closes.push(scale.price(before));
    }
    for (i, &(kind, lo, hi)) in spans.iter().enumerate() {
        let path: Vec<i64> = match kind {
            Kind::X => (lo..=hi).collect(),
            Kind::O => (lo..=hi).rev().collect(),
        };
        let skip = usize::from(i == 0);
        for level in path.into_iter().skip(skip) {
            // A hair beyond the level, so the box is filled however the float rounds.
            let nudge = match kind {
                Kind::X => 1.0 + 1e-9,
                Kind::O => 1.0 - 1e-9,
            };
            for _ in 0..bars_per_box.max(1) {
                closes.push(scale.price(level) * nudge);
            }
        }
    }
    closes.into_iter().map(|c| Bar { open: c, high: c, low: c, close: c }).collect()
}

/// The closes of `bars`.
#[must_use]
pub fn closes(bars: &[Bar]) -> Vec<f64> {
    bars.iter().map(|b| b.close).collect()
}

/// The columns of the chart `bars` build (close method, `reversal`), as kind and length.
#[must_use]
pub fn built(bars: &[Bar], box_pct: f64, reversal: i64) -> Vec<Column> {
    let c = closes(bars);
    let s = norsty_pnf::Series { close: &c, high: None, low: None, open: None };
    norsty_pnf::build(s, box_pct, reversal, Method::Close, ScaleKind::Pct)
        .map(|chart| chart.columns.iter().map(|col| (col.kind, col.size())).collect())
        .unwrap_or_default()
}

/// A seeded random walk of `n` close-only bars from 100, with a daily drift and volatility.
#[must_use]
pub fn random_walk(seed: u64, n: usize, drift: f64, vol: f64) -> Vec<Bar> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut price = 100.0_f64;
    (0..n)
        .map(|_| {
            // A sum of uniforms: near-normal steps without a distribution crate.
            let z: f64 = (0..12).map(|_| rng.random::<f64>()).sum::<f64>() - 6.0;
            price *= (drift + vol * z).exp();
            Bar { open: price, high: price, low: price, close: price }
        })
        .collect()
}

/// A length for a letter's bucket (`s`, `m`, `l`, `h`) on a `reversal`-box chart.
fn length(bucket: char, reversal: i64, rng: &mut ChaCha8Rng) -> i64 {
    let (lo, hi) = match bucket {
        's' => (reversal, 3.max(reversal)),
        'm' => (4, 6),
        'l' => (7, 10),
        _ => (11, 14),
    };
    rng.random_range(lo.max(reversal)..=hi.max(reversal))
}

/// A market of `n` columns drawn from next-letter odds (`norsty_pnf::sequence::next_odds`
/// with runs of `k` letters): letters give the kind and the length bucket; the kinds
/// alternate as on any chart. Unknown runs fall back to a uniform bucket.
#[must_use]
pub fn from_odds(
    seed: u64,
    odds: &std::collections::BTreeMap<Vec<String>, std::collections::BTreeMap<String, usize>>,
    k: usize,
    n: usize,
    reversal: i64,
) -> Vec<Column> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut letters: Vec<String> = Vec::new();
    let mut out: Vec<Column> = Vec::new();
    for i in 0..n {
        let kind = if i % 2 == 0 { Kind::X } else { Kind::O };
        let want = if kind == Kind::X { 'X' } else { 'O' };
        let context = letters.len().checked_sub(k).map(|from| letters[from..].to_vec());
        let next = context
            .and_then(|c| odds.get(&c))
            .and_then(|choices| {
                let fit: Vec<(&String, usize)> = choices
                    .iter()
                    .filter(|(l, _)| l.starts_with(want))
                    .map(|(l, n)| (l, *n))
                    .collect();
                let total: usize = fit.iter().map(|f| f.1).sum();
                if total == 0 {
                    return None;
                }
                let mut pick = rng.random_range(0..total);
                fit.into_iter()
                    .find(|(_, n)| {
                        if pick < *n {
                            true
                        } else {
                            pick -= n;
                            false
                        }
                    })
                    .map(|(l, _)| l.clone())
            })
            .unwrap_or_else(|| {
                let bucket = ['s', 'm', 'l', 'h'][rng.random_range(0..4)];
                format!("{want}{bucket}.")
            });
        let bucket = next.chars().nth(1).unwrap_or('m');
        out.push((kind, length(bucket, reversal, &mut rng)));
        letters.push(next);
    }
    out
}

/// The same columns with column `index` made `delta` boxes longer (or shorter, never under
/// `reversal` boxes): the perturbation test's input.
#[must_use]
pub fn perturb(columns: &[Column], index: usize, delta: i64, reversal: i64) -> Vec<Column> {
    let mut out = columns.to_vec();
    if let Some(c) = out.get_mut(index) {
        c.1 = (c.1 + delta).max(reversal);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_token_string_builds_back_exactly() {
        for tokens in ["X5 O3 X6", "X4 O3 X4 O3 X5 O4 X8", "O6 X3 O7 X4 O3 X9"] {
            let columns = parse(tokens).unwrap();
            let bars = bars(&columns, 1.0, 1);
            assert_eq!(built(&bars, 1.0, 3), columns, "{tokens}");
            assert_eq!(
                built(&super::bars(&columns, 1.0, 3), 1.0, 3),
                columns,
                "{tokens}, 3 bars a box"
            );
        }
    }

    #[test]
    fn seeds_repeat() {
        assert_eq!(random_walk(7, 50, 0.0, 0.01), random_walk(7, 50, 0.0, 0.01));
        assert_ne!(random_walk(7, 50, 0.0, 0.01), random_walk(8, 50, 0.0, 0.01));
        let odds = std::collections::BTreeMap::new();
        let a = from_odds(3, &odds, 2, 20, 3);
        assert_eq!(a, from_odds(3, &odds, 2, 20, 3));
        assert_eq!(built(&bars(&a, 1.0, 1), 1.0, 3), a, "a drawn market builds back");
    }
}
