#!/usr/bin/env bash
# Local CI: lint, types, tests and unused dependencies for the core workspace. The
# Terminal (terminal/, its own workspace) has its own in `terminal/tools/ci.sh`.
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
  && cargo nextest run --cargo-quiet --status-level fail --workspace --no-fail-fast && cargo test -q --workspace --doc \
  && { ! command -v cargo-deny >/dev/null || cargo deny -L error check -s; } \
  && { ! command -v cargo-machete >/dev/null || cargo machete; })

echo "ok"
