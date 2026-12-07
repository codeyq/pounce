#!/bin/bash
# Builds Pounce.app: tools/bundle.sh [cargo profile] [output dir]
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
PROFILE="${1:-release}"
OUT="${2:-out}"
TARGET="${CARGO_TARGET_DIR:-target/main}"
DIR="$PROFILE"; [ "$PROFILE" = dev ] && DIR=debug
# what is built does not name the folders of the Mac that it is built on
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$HOME=~" CXXFLAGS="${CXXFLAGS:-} -ffile-prefix-map=$HOME=~"
build() { CARGO_TARGET_DIR="$TARGET" cargo --config "build.rustflags=['--remap-path-prefix=$HOME=~']" build --profile "$PROFILE" "$@"; }
build -p pounce
build -p pn-audio --bin pounce-au-host --bin pounce-vst3-host
build -p pn-media --bin pounce-ofx-host --bin pounce-web
tools/frameworks.sh "$TARGET/$DIR/pounce"
tools/frameworks.sh "$TARGET/$DIR/pounce-au-host"
tools/frameworks.sh "$TARGET/$DIR/pounce-vst3-host"
tools/frameworks.sh "$TARGET/$DIR/pounce-ofx-host"
tools/frameworks.sh "$TARGET/$DIR/pounce-web" tools/frameworks-web.txt
APP="$OUT/Pounce.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$TARGET/$DIR/pounce" "$APP/Contents/MacOS/pounce"
# hosts Audio Units of other makers: it alone may load code that is not ours
cp "$TARGET/$DIR/pounce-au-host" "$APP/Contents/MacOS/pounce-au-host"
# and VST3 plug-ins, with the same rights
cp "$TARGET/$DIR/pounce-vst3-host" "$APP/Contents/MacOS/pounce-vst3-host"
# hosts OpenFX plug-ins of other makers, one effect a process
cp "$TARGET/$DIR/pounce-ofx-host" "$APP/Contents/MacOS/pounce-ofx-host"
# draws HTML graphics and panels with WebKit: in the sandbox, without the network (the application itself names no web view)
cp "$TARGET/$DIR/pounce-web" "$APP/Contents/MacOS/pounce-web"
strip -S "$APP"/Contents/MacOS/*
cp tools/Info.plist "$APP/Contents/Info.plist"
cp tools/Pounce.sdef "$APP/Contents/Resources/Pounce.sdef"
# what macOS itself says of the application (permissions, kinds of files), in every language of the interface
cp -R assets/lproj/*.lproj "$APP/Contents/Resources/"
# what is distributed names the licences of what it is made of
cp LICENSE THIRD-PARTY-LICENSES.md "$APP/Contents/Resources/"
[ -f assets/icon/Pounce.icns ] && cp assets/icon/Pounce.icns "$APP/Contents/Resources/Pounce.icns"
tools/intents.sh "$APP"
# "-" signs ad hoc; POUNCE_SIGN_ID="Developer ID Application: NAME (TEAM)" signs for tools/notarize.sh, with a time stamp of Apple's
SIGN=(--force --sign "${POUNCE_SIGN_ID:--}" --options runtime)
[ -n "${POUNCE_SIGN_ID:-}" ] && SIGN+=(--timestamp)
codesign "${SIGN[@]}" --entitlements tools/AuHost.entitlements "$APP/Contents/MacOS/pounce-au-host"
codesign "${SIGN[@]}" --entitlements tools/AuHost.entitlements "$APP/Contents/MacOS/pounce-vst3-host"
codesign "${SIGN[@]}" --entitlements tools/AuHost.entitlements "$APP/Contents/MacOS/pounce-ofx-host"
# the sandbox without network.client or network.server: WebKit's processes of its pages reach no network (crates/media/tests/b_web.rs). WebKit
# starts them only for a process that may look up nsurlsessiond, which is the one exception; the helper has no code that uses it
codesign "${SIGN[@]}" --entitlements tools/PounceWeb.entitlements "$APP/Contents/MacOS/pounce-web"
EXT="$APP/Contents/Extensions/PounceIntents.appex"
[ -d "$EXT" ] && codesign "${SIGN[@]}" --entitlements assets/intents/Intents.entitlements "$EXT"
codesign "${SIGN[@]}" --entitlements tools/Pounce.entitlements "$APP"
codesign --verify --deep --strict "$APP"
echo "$APP"
