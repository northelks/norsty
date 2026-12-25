#!/usr/bin/env bash
# The demo store: the synthetic market, the fifty companies' SEC data and a recorded run of
# the agents on it. Local only (data/ stays out of git); the bundle carries the result. The
# agents call Claude on your subscription; NORSTY_SEC_USER_AGENT is read from .env.
# Usage: tools/demo.sh [DIR]   (default data/demo)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
dir="${1:-$root/data/demo}"
norsty="$root/target/release/norsty"
[[ -x "$norsty" ]] || { echo "build it first: cargo build --release -p norsty_cli"; exit 1; }

rm -rf "$dir"
"$norsty" data demo "$dir" >/dev/null
"$norsty" data demo-sec "$dir"

# The strategy the demo trades: tested, judged and explained.
NORSTY_DATA="$dir" "$norsty" run study --strategy momentum --group 40 2>/dev/null | tail -4
echo "demo store: $dir"
