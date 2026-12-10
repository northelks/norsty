#!/usr/bin/env bash
# The demo store of the MVP (stage D): the synthetic market, the fifty companies' SEC data
# and a recorded run of the agents on it. Local only (data/ stays out of git); the bundle
# carries the result (D5). Needs the local-model build (target/local, `--features local`)
# and NORSTY_SEC_USER_AGENT in .env. Usage: tools/demo.sh [DIR]   (default data/demo)
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
dir="${1:-$root/data/demo}"
norsty="$root/target/release/norsty"
with_model="$root/target/local/release/norsty"
[[ -x "$with_model" ]] || { echo "build it first: cargo build --release -p norsty_cli --features local --target-dir target/local"; exit 1; }

rm -rf "$dir"
"$norsty" data demo "$dir" >/dev/null
"$norsty" data demo-sec "$dir"

# The writer on the demo market as of early August 2026 (virtual time; a model call holds
# the clock): each thesis becomes a program, through the gates to the start of its shadow.
while IFS=$'\t' read -r name thesis; do
  [[ -z "$name" ]] && continue
  echo "== write $name"
  NORSTY_DATA="$dir" "$with_model" run write --local 8b --name "$name" --thesis "$thesis" \
    --from 2026-08-03 --pace 10x 2>/dev/null | tail -1
done < "$root/tools/demo-theses.tsv"

# Shadow is measured on the demo's months since August, at the real now: on to paper.
cut -f1 "$root/tools/demo-theses.tsv" | while read -r name; do
  [[ -z "$name" ]] && continue
  NORSTY_DATA="$dir" "$norsty" programs gate "$name" --through paper 2>&1 \
    | tail -c 300 || true
  echo
done

# The researcher, the critic and the auditor over the autumn, on six of the names.
NORSTY_DATA="$dir" "$with_model" run think NVDA AAPL MSFT META TSLA AMD --local 8b \
  --from 2026-09-01 --until 2026-11-30 --pace 200000x 2>/dev/null | tail -3
echo "demo store: $dir"
