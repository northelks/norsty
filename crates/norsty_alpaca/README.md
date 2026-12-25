# norsty_alpaca

Alpaca for Rust programs that must not send an order twice: a paced client for market data, a stream, and an order path with hard limits, a halt kept in a file, idempotent ids, a journal and reconciliation. It refuses live accounts.

```rust
use norsty_alpaca::orders::limits::Limits;

let limits = Limits { allowed_symbols: vec!["AAPL".to_owned()], ..Limits::default() };
// 3 shares at $200, a position of $600 after it, a quiet day, no order in the last minute.
assert!(limits.check("AAPL", 3.0, 200.0, 600.0, 0.0, 0, false).is_ok());
assert!(limits.check("MSFT", 3.0, 200.0, 600.0, 0.0, 0, false).is_err());
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
