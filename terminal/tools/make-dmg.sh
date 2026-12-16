#!/bin/sh
# Packs Norsty for download: dist/norsty-<v>.dmg, dist/norsty-<v>-macos.tar.gz (what
# tools/install.sh fetches) and their SHA-256 sums. The app comes from tools/bundle.sh,
# self-contained (the CLI, themes, tickers, skills and the prepared demo inside).
# Notarisation needs an Apple Developer account: set DEV_ID ("Developer ID Application:
# ...") and NOTARY_PROFILE (an `xcrun notarytool store-credentials` profile); without them
# the app is signed ad hoc, and install.sh, fetching with curl, sets no quarantine flag.
set -eu
cd "$(dirname "$0")/.."
app=$(tools/bundle.sh | tail -1)
ver=$(awk -F'"' '/^\[workspace.package\]/{w=1} w&&/^version/{print $2; exit}' ../Cargo.toml)
mkdir -p dist
if [ -n "${DEV_ID:-}" ]; then
  codesign --force --options runtime --sign "$DEV_ID" "$app/Contents/Resources/bin/norsty"
  codesign --deep --force --options runtime --sign "$DEV_ID" "$app"
fi
codesign --verify --deep --strict "$app"
tgz="dist/norsty-$ver-macos.tar.gz"
dmg="dist/norsty-$ver.dmg"
tar -C "$(dirname "$app")" -czf "$tgz" "Norsty.app"
hdiutil create -quiet -volname "Norsty" -srcfolder "$app" -ov -format UDZO "$dmg"
if [ -n "${NOTARY_PROFILE:-}" ]; then
  xcrun notarytool submit "$dmg" --keychain-profile "$NOTARY_PROFILE" --wait
  xcrun stapler staple "$dmg"
fi
(cd dist && shasum -a 256 "$(basename "$dmg")" "$(basename "$tgz")" > "SHA256SUMS-$ver.txt")
ls -la dist
