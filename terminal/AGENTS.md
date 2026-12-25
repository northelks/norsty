# Norsty Terminal

The desktop app of Norsty for macOS, in Rust on GPUI: Market (candles, news, paper positions
and orders, the stock's own panel beside the chart), Strategies (each one's code with captions and fields for its numbers, a
talk with Claude, the test, paper trading and tries) and Agents (agents and function agents: role,
limits, settings, answers); a position, an order, Company and Settings
(with Data) are windows. No order is placed by hand: only the kill switch is.

`terminal/` is the app; its graphics are the crate `crates/norsty_ui`. Both are members of the
root Cargo workspace (one `Cargo.lock`), left out of its `default-members`, so a plain `cargo build` at the root stays on the core
and GPUI is built only when a Terminal crate is named (`-p norsty-terminal`). Builds go to
the root `target/`. It reads the repository root at run
time through `data::paths`: inside `Norsty.app` everything comes from
`Contents/Resources`, run from the repository the repository's own files. The rules
of the root `AGENTS.md` hold here unless this file says otherwise.

## Rules

- The Terminal knows no broker (`cargo xtask boundary`); it reaches data and orders through
  the `norsty` CLI and the core crates.
- `norsty_ui` (`crates/norsty_ui`) is where the look lives, and of the core it may know only `norsty_market`
  (bars, New York time). One component is one file: `theme/`, `format.rs` (numbers, money,
  times), `controls/`, `layout/`, `list.rs`, `overlay/`, `desk.rs`, `charts/`.
- A screen (`app/src/places/`) is put together from those parts: no panel, row, heading or
  number format of its own. A view that a second screen needs moves to `norsty_ui`, and the
  component gallery (`--gallery`, a debug build) shows it.
- The talk about a strategy (`app/src/claude.rs`) starts `claude` with file tools only, inside
  `crates/` of the source; it gets no shell, no MCP server and no key. Building is the user's button.
- Times on the screen are New York's, through `norsty_market::time` and `sessions`; never a
  fixed offset.
- Low priority: GPUI code is reviewed last; the Rust style of the root `AGENTS.md` applies
  on touch. The lints are the root workspace's; the `mac` crate alone expects `unsafe_code`
  (AppKit), and `clippy.toml` here keeps the Terminal's own list of disallowed methods.
- Version: the root workspace's, inherited; `tools/install-app.sh` bumps `BUILD_NUMBER`.

## Commands

```
cargo run --release -p norsty-terminal      # the app (--page market|strategies|agents|mvp|company, --shot f.png, --size 1840x1100, --control 8766)
tools/bundle.sh                              # ../target/release/Norsty.app, self-contained (needs ../data/demo: ../tools/demo.sh)
tools/install-app.sh                         # bundle and install /Applications/Norsty.app
tools/make-dmg.sh                            # dist/: norsty-<v>.dmg, norsty-<v>-macos.tar.gz, SHA256SUMS (what ../tools/install.sh fetches)
tools/ci.sh                                  # fmt, clippy, boundary (NB_E2E=1: the walk)
cargo xtask walk | cargo xtask shots | cargo xtask boundary
```
