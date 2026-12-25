# norsty_data

The local store of market data: Parquet files read with the row groups that cannot match skipped, written whole; minute bars folded into any width; the most traded stocks of each month as they were known then; downloads that go on where they stopped; a made-up market for demos.

```rust
use norsty_data::Store;

let store = Store::open("data");
println!("{:?}", store.splits("NVDA"));
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
