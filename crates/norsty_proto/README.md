# norsty_proto

The messages between Norsty's core and its clients. A method is a type that names its question and its answer, so both sides are checked by the compiler and the JSON Schemas come from the same types.

```rust
use norsty_proto::methods::{DataBars, Method};

assert_eq!(DataBars::NAME, "data.bars");
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
