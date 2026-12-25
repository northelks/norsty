# The crates

The core, and `norsty_ui`, the graphics the desktop app in `terminal/` is built from.

One Cargo workspace (the root `Cargo.toml`); the map is `docs/design/layout.md`.

```
cargo build --release -p norsty_cli     # the `norsty` binary
tools/clippy.sh -p <crate>              # clippy as the dev loop runs it
```
