#!/usr/bin/env bash
# Local CI: lint, types, tests and unused dependencies for the core crates (the workspace's
# default members). The Terminal (terminal/, members out of the default) has its own in
# `terminal/tools/ci.sh`.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"

echo "== secrets"
if command -v gitleaks >/dev/null; then
  (cd "$root" && gitleaks git --no-banner --redact -l warn .)
else
  echo "gitleaks is not installed, skipped"
fi

echo "== rust (tools/clippy.sh)"
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
command -v sccache >/dev/null || export RUSTC_WRAPPER=
# Tests never touch the real Keychain.
(cd "$root" && cargo fmt --all --check && "$root/tools/clippy.sh" \
  && cargo nextest run --cargo-quiet --status-level fail --no-fail-fast && cargo test -q --doc \
  && { ! command -v cargo-deny >/dev/null || cargo deny -L error check -s; } \
  && { ! command -v cargo-machete >/dev/null || cargo machete; })

# A report, not a gate (plan C12): the share of lines the tests run, per crate, on request.
if [[ "${NORSTY_COVERAGE:-}" == 1 ]] && command -v cargo-llvm-cov >/dev/null; then
  echo "== coverage (NORSTY_COVERAGE=1)"
  (cd "$root" && cargo llvm-cov nextest --cargo-quiet --summary-only \
    | tee "$root/target/coverage-summary.txt" | tail -n 1)
fi

echo "ok"
