#!/bin/sh
# Builds Norsty and installs it to /Applications (Spotlight skips ~/Applications here).
# Every install gets the next build number (BUILD_NUMBER).
set -e
ROOT=$(cd "$(dirname "$0")/.." && pwd)
B="$ROOT/BUILD_NUMBER"
echo $(( $(cat "$B" 2>/dev/null || echo 0) + 1 )) > "$B"
echo "build $(cat "$B")"
APP=$("$ROOT/tools/bundle.sh" | tail -1)
DEST="/Applications/Norsty.app"
# Older names of the app.
rm -rf "$DEST" /Applications/NorstyTerminal.app "/Applications/Norsty Terminal.app" "/Applications/Norsty Lab.app" /Applications/NorstyLab.app
ditto "$ROOT/$APP" "$DEST"
mdimport "$DEST" 2>/dev/null || true
echo "Installed $DEST"
