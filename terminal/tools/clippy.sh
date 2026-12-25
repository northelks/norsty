#!/usr/bin/env bash
# Clippy in the dev loop, in release mode, so it shares target/release with the normal
# builds. Usage: tools/clippy.sh (the Terminal's crates) or tools/clippy.sh -p crate. The
# Terminal is in the root workspace (one lock), out of its default members.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
if [[ " $* " == *" -p "* || " $* " == *" --package "* ]]; then
  (cd "$root" && cargo clippy -q --release --all-targets "$@" -- -D warnings)
else
  (cd "$root" && cargo clippy -q --release --all-targets -p norsty_ui -p nt_mac -p norsty-terminal -p xtask "$@" -- -D warnings)
fi
