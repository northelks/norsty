//! Prices per million tokens (Anthropic first-party rates, checked 2026-11-21). A cache
//! write costs 1.25x the input price (5-minute TTL); a cache read is the model's listed
//! cache price.

use super::Usage;

/// `(model, input, output, cache read)` dollars per million tokens.
pub const PRICES: &[(&str, f64, f64, f64)] = &[
    ("claude-fable-5-2", 8.0, 40.0, 0.20),
    ("claude-opus-5-5", 4.0, 20.0, 0.20),
    ("claude-opus-5", 5.0, 25.0, 0.50),
    ("claude-sonnet-5-5", 2.0, 10.0, 0.10),
    ("claude-sonnet-5", 2.0, 10.0, 0.20),
    ("claude-haiku-5-5", 0.10, 0.50, 0.01),
];

/// The dollars of a call; an unknown model counts at the default model's prices.
/// Whether the price table knows the model (others: an outside or local model, priced 0
/// here; its own bill is the provider's).
pub fn known(model: &str) -> bool {
    PRICES.iter().any(|p| p.0 == model)
}

pub fn usd(model: &str, u: &Usage) -> f64 {
    let (_, i, o, r) = PRICES.iter().find(|p| p.0 == model).copied().unwrap_or(PRICES[1]);
    let m = 1e6;
    (u.input_tokens as f64 * i
        + u.output_tokens as f64 * o
        + u.cache_creation_input_tokens as f64 * i * 1.25
        + u.cache_read_input_tokens as f64 * r)
        / m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices() {
        let u = Usage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 1_000_000,
        };
        assert!((usd("claude-opus-5-5", &u) - (4.0 + 2.0 + 0.2)).abs() < 1e-9);
        assert!((usd("claude-haiku-5-5", &u) - (0.1 + 0.05 + 0.01)).abs() < 1e-9);
    }
}
