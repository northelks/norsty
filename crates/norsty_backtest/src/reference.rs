//! The code a strategy is written against, as it was when this was built: laid beside the
//! user's own strategies to be read, by them and by Claude.

/// The names of the files and their text.
pub const FILES: [(&str, &str); 12] = [
    ("strategy.rs", include_str!("portfolio.rs")),
    ("view.rs", include_str!("market.rs")),
    ("known.rs", include_str!("strategies/mod.rs")),
    ("settings.rs", include_str!("strategies/settings.rs")),
    ("prelude.rs", include_str!("prelude.rs")),
    ("weights.rs", include_str!("weights.rs")),
    ("signals.rs", include_str!("../../norsty_market/src/signals.rs")),
    ("buy_and_hold.rs", include_str!("strategies/buy_and_hold.rs")),
    ("momentum.rs", include_str!("strategies/momentum.rs")),
    ("first_half_hour.rs", include_str!("strategies/first_half_hour.rs")),
    ("steady_momentum.rs", include_str!("strategies/steady_momentum.rs")),
    ("judged_dips.rs", include_str!("strategies/judged_dips.rs")),
];
