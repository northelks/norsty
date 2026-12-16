# The core crates

One Cargo workspace (the root `Cargo.toml`); the map is `docs/design/layout.md`.

```
cargo build --release -p norsty_cli     # the `norsty` binary
cargo nextest run                       # tests of the core (the default members)
tools/clippy.sh -p <crate>              # clippy as the dev loop runs it
```

Dev tools: `samply record target/release/norsty ...` gives flame graphs.
