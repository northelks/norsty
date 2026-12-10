# Norsty Terminal

The desktop app of Norsty for macOS, in Rust on GPUI: Research (the market studied through
the agents: live P&F through `norsty feed`, the paper positions and orders, the agents
beside the chart) and Agents (overview, the runtime's processes with signals, the log, the
programs with their gates, theses, the research tools); the program reader, an agent, a
position, an order, Company and Settings (with Data) are windows. Orders come only from programs (the
autonomous mode the user switched on); by hand only the kill switch.

`terminal/` is its own Cargo workspace (GPUI is large and stays out of the core build). It
reads the repository root at build time (path dependencies on `../crates/*`) and at run
time through `nt_data::paths`: inside `Norsty.app` everything comes from
`Contents/Resources`, run from the repository the repository's own files. The rules
of the root `AGENTS.md` hold here unless this file says otherwise.

## Rules

- The Terminal knows no broker (`cargo xtask boundary`); it reaches data and orders through
  the `norsty` CLI and the core crates.
- Low priority: GPUI code is reviewed last; the Rust style of the root `AGENTS.md` applies
  on touch. The `mac` crate needs `unsafe` for AppKit, so no rust lints here.
- Version: the root pre-commit hook writes the root version into `Cargo.toml` and
  `Cargo.lock` here; `tools/install-app.sh` bumps `BUILD_NUMBER`.

## Commands

```
cargo run --release -p norsty-terminal      # the app (--no-splash, --page agents|mvp|company|program:NAME, --shot f.png, --control 8766)
tools/bundle.sh                              # target/release/Norsty.app, self-contained (needs ../data/demo: ../tools/demo.sh)
tools/install-app.sh                         # bundle and install /Applications/Norsty.app
tools/make-dmg.sh                            # dist/: norsty-<v>.dmg, norsty-<v>-macos.tar.gz, SHA256SUMS (what ../tools/install.sh fetches)
tools/ci.sh                                  # fmt, clippy, tests, boundary (NB_E2E=1: the walk)
cargo xtask walk | cargo xtask shots | cargo xtask icon | cargo xtask boundary
```
