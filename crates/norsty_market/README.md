# norsty_market

What a market is, with no files, no network and no keys: New York time, trading sessions with holidays and short days, columnar OHLCV bars, a clock that can be the wall or a moment in history, and momentum and volatility on a series of closes.

```rust
use norsty_market::signals;

let closes: Vec<f64> = (1..=300).map(f64::from).collect();
// The return over 231 days, the newest 21 left out.
let score = signals::momentum(&closes, 231, 21);
assert!(score.is_some_and(|score| score > 0.0));
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
