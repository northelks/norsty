# norsty_backtest

A strategy is one method that says what to hold and why. This crate shows it a market that ends at the close, turns its weights into whole shares, deals at the next open with fees and slippage, and counts every variant tried. No files, no network, no model.

`cargo run -p norsty_backtest --example hold` runs a strategy on a made-up market of two stocks, in one
file: [examples/hold.rs](examples/hold.rs).

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
