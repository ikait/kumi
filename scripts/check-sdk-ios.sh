#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
device="${KUMI_IOS_SIMULATOR_UDID:?set KUMI_IOS_SIMULATOR_UDID}"
root="$PWD"
build="$root/.tmp/sdk-consumer/ios"
app="$build/Consumer.app"
id="dev.kumi.sdk.consumer"
mkdir -p "$app"
if [[ -z "${KUMI_SDK_DIR:-}" ]]; then scripts/build-sdk.sh ios; fi
(cd "${KUMI_SDK_DIR:-dist/sdk}/Kumi" && xcodebuild -scheme Kumi -destination "platform=iOS Simulator,id=$device" \
    -derivedDataPath "$build/Swift" -configuration Debug build)
products="$build/Swift/Build/Products/Debug-iphonesimulator"
xcrun --sdk iphonesimulator swiftc -parse-as-library -target "$(uname -m)-apple-ios15.0-simulator" \
  -I "$products" -I "$products/include" "$products/Kumi.o" "$products/libkumi_ffi.a" \
  sdk/tests/ios/{Consumer,Notes}.swift -o "$app/Consumer"
# 文書から参照している表の実装例が、今の API でコンパイルできることを確かめる。
xcrun --sdk iphonesimulator swiftc -typecheck -parse-as-library -target "$(uname -m)-apple-ios15.0-simulator" \
  -I "$products" -I "$products/include" sdk/tests/ios/Table.swift
cp examples/native/fixtures/{chapter,novel,columns}.xhtml "$app/"
python3 scripts/make-test-epub.py "$app"
cp examples/native/ios/Info.plist "$app/Info.plist"
for prop in CFBundleExecutable CFBundleName CFBundleDisplayName; do
  plutil -replace "$prop" -string Consumer "$app/Info.plist"
done
plutil -replace CFBundleIdentifier -string "$id" "$app/Info.plist"
codesign --force --sign - "$app"
xcrun simctl install "$device" "$app"
data="$(xcrun simctl get_app_container "$device" "$id" data)"
flag="--fixture"
if [[ -n "${KUMI_CHAPTER_DIR:-}" ]]; then
    cp "$KUMI_CHAPTER_DIR"/{001,055,110}.xhtml "$data/Documents/"
    flag="--chapters"
fi
for mode in horizontal vertical columns-horizontal columns-vertical {note,moved,returned}-{horizontal,vertical}; do
    sample=--default
    [[ "$mode" != *-* ]] || sample="--${mode%-*}"
    rm -f "$data/Documents/status"
    xcrun simctl launch --terminate-running-process "$device" "$id" "--${mode##*-}" "$flag" "$sample"
    # CI の混んだ Mac では、起動から検査の終わりまでに20秒を超えることがある。
    for _ in $(seq 1 300); do
        [[ -f "$data/Documents/status" ]] && break
        sleep 0.2
    done
    if ! grep -q '^passed$' "$data/Documents/status"; then
        echo "$mode: $(cat "$data/Documents/status" 2>/dev/null || echo '結果が記録されていません')" >&2
        exit 1
    fi
    sleep 0.8
    xcrun simctl io "$device" screenshot "$build/$mode.png"
done
echo 'iOS SDK consumer passed'
