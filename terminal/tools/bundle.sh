#!/bin/sh
# Builds Norsty and wraps it in a self-contained macOS app: ../target/release/Norsty.app
# (the root workspace's target, which the Terminal shares).
# Inside, Contents/Resources holds everything the app reads at run time: bin/norsty (the
# CLI), tickers/, skills/ and demo/ (the prepared demo store of tools/demo.sh, from
# ../data/demo). The app needs nothing from the repository once built. It does not install
# or launch anything: tools/install-app.sh installs it, tools/make-dmg.sh packs it.
set -e
cd "$(dirname "$0")/.."
root=$(cd .. && pwd)
export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:$PATH"
[ -f "$root/data/demo/programs.db" ] || { echo "no prepared demo: run tools/demo.sh at the repository root" >&2; exit 1; }
(cd "$root" && cargo build -q --release -p norsty_cli -p norsty-terminal)
APP="$root/target/release/Norsty.app"
VER=$(awk -F'"' '/^\[workspace.package\]/{w=1} w&&/^version/{print $2; exit}' "$root/Cargo.toml")
BUILD=$(cat BUILD_NUMBER 2>/dev/null || echo 1)
rm -rf "$APP" "$root/target/release/NorstyTerminal.app"
RES="$APP/Contents/Resources"
mkdir -p "$APP/Contents/MacOS" "$RES/bin"
cp "$root/target/release/norsty-terminal" "$APP/Contents/MacOS/norsty-terminal"
cp "$root/target/release/norsty" "$RES/bin/norsty"
cp -R "$root/tickers" "$RES/"
cp -R "$root/.claude/skills" "$RES/skills"
# The demo store without what a run leaves behind (the played day's session, logs).
rsync -a --exclude 'lab/demo-session' --exclude 'logs' --exclude '*.db-shm' --exclude '*.db-wal' \
  --exclude 'runtime/ps.json' "$root/data/demo/" "$RES/demo/"
ICON=assets/icon/app_icon_1024.png
ICONSET=$(mktemp -d)/AppIcon.iconset
mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$ICON" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) "$ICON" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$RES/AppIcon.icns"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Norsty</string>
  <key>CFBundleDisplayName</key><string>Norsty</string>
  <key>CFBundleIdentifier</key><string>org.norsty.app</string>
  <key>CFBundleExecutable</key><string>norsty-terminal</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundleShortVersionString</key><string>$VER</string>
  <key>CFBundleVersion</key><string>$BUILD</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSArchitecturePriority</key><array><string>arm64</string></array>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
# Ad hoc signatures: the inner binary first, then the bundle (a notarised build signs with
# a Developer ID in tools/make-dmg.sh).
codesign --force --sign - "$RES/bin/norsty" >/dev/null 2>&1 || true
codesign --force --deep --sign - "$APP" >/dev/null 2>&1 || true
echo "$APP"
