# norsty_agents

Model calls as typed Rust functions, with a schema, a budget, rules for the answer and a cache; and a runtime that runs agents as processes with signals, quotas, one clock, a journal and an exact replay.

```rust
use norsty_agents::runtime::clock::Pace;

// A past day run forward ten times faster than the wall.
assert_eq!(Pace::parse("10x"), Ok(Pace::Speed(10.0)));
```

A part of [Norsty](https://norsty.org), a desktop terminal for quant development in Rust. An early version: the
API changes without notice. How it works inside is in the [docs](https://norsty.org/docs/crates/).

MIT OR Apache-2.0.
