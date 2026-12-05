#!/bin/bash
# The intents of Pounce for Shortcuts, as an extension in Pounce.app: tools/intents.sh Pounce.app (tools/bundle.sh calls it and signs what it makes)
# It takes what comes with Xcode (swiftc and appintentsmetadataprocessor), and no project of Xcode. Where that is missing the application has no intents.
set -euo pipefail
cd "$(dirname "$0")/.."
META="$(xcrun --find appintentsmetadataprocessor 2>/dev/null)" || { echo "no intents for Shortcuts: Xcode is not here" >&2; exit 0; }
EXT="$1/Contents/Extensions/PounceIntents.appex/Contents"
WORK="$(mktemp -d)"
trap 'rm -r "$WORK"' EXIT
SDK="$(xcrun --sdk macosx --show-sdk-path)"
TRIPLE=arm64-apple-macos15.0
mkdir -p "$EXT/MacOS" "$EXT/Resources"
cp assets/intents/Info.plist "$EXT/Info.plist"
cp -R assets/intents/zh-Hans.lproj "$EXT/Resources/"
for k in CFBundleShortVersionString CFBundleVersion; do
  plutil -replace $k -string "$(plutil -extract $k raw tools/Info.plist)" "$EXT/Info.plist"
done
# what the system reads of the intents without running them is told by the values of these protocols
echo '["AppIntent","AppEntity","AppEnum","EntityQuery","AppShortcutsProvider","AppIntentsPackage","DynamicOptionsProvider"]' > "$WORK/protocols.json"
xcrun swiftc -parse-as-library -application-extension -swift-version 5 -O -wmo -target $TRIPLE -sdk "$SDK" -module-name PounceIntents -emit-executable -o "$EXT/MacOS/PounceIntents" \
  -emit-const-values-path "$WORK/values" -Xfrontend -const-gather-protocols-file -Xfrontend "$WORK/protocols.json" assets/intents/Intents.swift
echo "$PWD/assets/intents/Intents.swift" > "$WORK/sources"
echo "$WORK/values" > "$WORK/list"
"$META" --output "$EXT/Resources" --toolchain-dir "$(dirname "$(dirname "$(dirname "$META")")")" --module-name PounceIntents --sdk-root "$SDK" --xcode-version "$(xcodebuild -version | awk '/Build/ {print $3}')" \
  --platform-family macOS --deployment-target 15.0 --target-triple $TRIPLE --source-file-list "$WORK/sources" --swift-const-vals-list "$WORK/list" --force > "$WORK/said" 2>&1 || { cat "$WORK/said" >&2; exit 1; }
# every intent of the source is one that the system will find
WANT="$(grep -c ': AppIntent {' assets/intents/Intents.swift)"
HAVE="$(python3 -c 'import json,sys; print(len(json.load(open(sys.argv[1]))["actions"]))' "$EXT/Resources/Metadata.appintents/extract.actionsdata")"
[ "$WANT" = "$HAVE" ] || { echo "$HAVE of $WANT intents were found" >&2; exit 1; }
