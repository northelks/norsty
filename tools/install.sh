#!/bin/sh
# Installs Norsty on macOS (Apple Silicon):  curl -fsSL https://norsty.org/install.sh | sh
#
# What it does, and nothing else:
#   1. finds the newest release on GitHub (or NORSTY_VERSION=x.y.z),
#   2. downloads norsty-<v>-macos.tar.gz and SHA256SUMS-<v>.txt with curl,
#   3. checks the SHA-256 sum (stops on any mismatch),
#   4. unpacks the app into /Applications (or NORSTY_APPS=~/Applications),
#   5. links the `norsty` CLI into ~/.local/bin.
# curl does not set macOS's quarantine flag, so the app opens without the Gatekeeper
# prompt even though it is not notarised yet (it is signed ad hoc). Read this file
# before running it: it is short on purpose.
set -eu

REPO="${NORSTY_REPO:-northelks/norsty}"
APPS="${NORSTY_APPS:-/Applications}"
BIN="${NORSTY_BIN:-$HOME/.local/bin}"

say() { printf '\033[1;33m==>\033[0m %s\n' "$*"; }
die() { printf '\033[1;31merror:\033[0m %s\n' "$*" >&2; exit 1; }

[ "$(uname -s)" = Darwin ] || die "Norsty is macOS only for now (the CLI builds anywhere: cargo install --git https://github.com/$REPO norsty_cli)"
[ "$(uname -m)" = arm64 ] || die "Norsty is built for Apple Silicon (arm64) only"
command -v curl >/dev/null || die "curl is needed"
command -v shasum >/dev/null || die "shasum is needed"

if [ -n "${NORSTY_VERSION:-}" ]; then
  ver="$NORSTY_VERSION"
else
  say "Finding the newest release of $REPO"
  ver=$(curl -fsSL "https://api.github.com/repos/$REPO/releases/latest" |
    sed -n 's/.*"tag_name": *"v\{0,1\}\([^"]*\)".*/\1/p' | head -n 1)
  [ -n "$ver" ] || die "no release found (set NORSTY_VERSION=x.y.z)"
fi
case "$ver" in *[!0-9a-z.-]*) die "odd version: $ver" ;; esac

base="https://github.com/$REPO/releases/download/v$ver"
tgz="norsty-$ver-macos.tar.gz"
sums="SHA256SUMS-$ver.txt"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

say "Downloading Norsty $ver"
curl -fL --progress-bar "$base/$tgz" -o "$tmp/$tgz"
curl -fsSL "$base/$sums" -o "$tmp/$sums"

say "Checking the SHA-256 sum"
(cd "$tmp" && grep " $tgz\$" "$sums" | shasum -a 256 -c -) || die "the sum does not match: nothing was installed"

say "Installing into $APPS"
tar -xzf "$tmp/$tgz" -C "$tmp"
A="$APPS/Norsty.app"
if [ -d "$A" ]; then
  rm -rf "$A.old"
  mv "$A" "$A.old"
fi
mv "$tmp/Norsty.app" "$A" || die "cannot write to $APPS (try NORSTY_APPS=~/Applications)"
rm -rf "$A.old" "$APPS/NorstyTerminal.app"  # the app's older name

mkdir -p "$BIN"
ln -sf "$A/Contents/Resources/bin/norsty" "$BIN/norsty"
case ":$PATH:" in *":$BIN:"*) ;; *) say "Add $BIN to your PATH to use the norsty CLI" ;; esac

say "Done. Open Norsty from $APPS, or: open -a Norsty"
