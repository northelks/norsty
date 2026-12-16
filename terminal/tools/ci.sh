#!/usr/bin/env bash
# Local CI of Norsty Terminal: format, clippy, tests and the broker boundary; NB_E2E=1 also
# walks the running app (needs a screen). The core crates have their own CI at the
# repository root (`../tools/ci.sh`); both share the root workspace and its lock.
set -euo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
cd "$root"

echo "== format and clippy"
cargo fmt --all --check
terminal/tools/clippy.sh

echo "== tests"
cargo test -q --release -p nt_kit -p nt_motion -p nt_charts -p nt_data -p nt_mac -p norsty-terminal -p xtask

echo "== the Terminal knows no broker (cargo xtask boundary)"
cargo xtask boundary

if [ "${NB_E2E:-0}" = "1" ]; then
  echo "== walk of the Terminal through its control port"
  cargo build -q --release -p norsty-terminal
  target/release/norsty-terminal --no-splash --control 8766 &
  pid=$!
  trap 'kill "$pid" 2>/dev/null || true' EXIT
  sleep 4
  cargo xtask walk --port 8766
fi
echo "ok"
