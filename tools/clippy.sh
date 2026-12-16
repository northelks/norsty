#!/usr/bin/env bash
# Clippy in the dev loop. It runs in release mode, so it shares
# target/release with the normal builds and does not fill target/debug.
# Usage: tools/clippy.sh            the core crates (the default members; the Terminal has terminal/tools/clippy.sh)
#        tools/clippy.sh -p crate   one crate of the root workspace
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"

if [[ " $* " == *" -p "* || " $* " == *" --package "* ]]; then
  (cd "$root" && cargo clippy -q --release --all-targets "$@" -- -D warnings)
  exit 0
fi

(cd "$root" && cargo clippy -q --release --all-targets "$@" -- -D warnings)
