#!/bin/bash
# Builds Pounce.app: tools/bundle.sh [cargo profile] [output dir]
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
PROFILE="${1:-release}"
OUT="${2:-out}"
TARGET="${CARGO_TARGET_DIR:-target/main}"
DIR="$PROFILE"; [ "$PROFILE" = dev ] && DIR=debug
CARGO_TARGET_DIR="$TARGET" cargo build --profile "$PROFILE" -p pounce
CARGO_TARGET_DIR="$TARGET" cargo build --profile "$PROFILE" -p pn-audio --bin pounce-au-host
tools/frameworks.sh "$TARGET/$DIR/pounce"
tools/frameworks.sh "$TARGET/$DIR/pounce-au-host"
APP="$OUT/Pounce.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET/$DIR/pounce" "$APP/Contents/MacOS/pounce"
# hosts Audio Units of other makers: it alone may load code that is not ours
cp "$TARGET/$DIR/pounce-au-host" "$APP/Contents/MacOS/pounce-au-host"
cp tools/Info.plist "$APP/Contents/Info.plist"
# what is distributed names the licences of what it is made of
cp LICENSE THIRD-PARTY-LICENSES.md "$APP/Contents/Resources/"
[ -f assets/icon/Pounce.icns ] && cp assets/icon/Pounce.icns "$APP/Contents/Resources/Pounce.icns"
# "-" signs ad hoc; POUNCE_SIGN_ID="Developer ID Application: NAME (TEAM)" signs for tools/notarize.sh, with a time stamp of Apple's
SIGN=(--force --sign "${POUNCE_SIGN_ID:--}" --options runtime)
[ -n "${POUNCE_SIGN_ID:-}" ] && SIGN+=(--timestamp)
codesign "${SIGN[@]}" --entitlements tools/AuHost.entitlements "$APP/Contents/MacOS/pounce-au-host"
codesign "${SIGN[@]}" --entitlements tools/Pounce.entitlements "$APP"
codesign --verify --deep --strict "$APP"
echo "$APP"
