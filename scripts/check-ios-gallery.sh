#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
device="${PINE_IOS_SIMULATOR_UDID:?set PINE_IOS_SIMULATOR_UDID to a booted test iPhone}"
out="$PWD/.tmp/gallery/ios"
# 手元のデモの設定や保存内容に触れないよう、検査専用の識別子で入れる。
bundle=dev.pine.tests.gallery
rm -rf "$out/screens"
mkdir -p "$out"
scripts/build-ios-ffi.sh
xcodebuild -project examples/native/ios/PineNativeDemo.xcodeproj -scheme PineNativeDemo \
    -destination "platform=iOS Simulator,id=$device" -configuration Debug \
    -derivedDataPath "$out/derived" ONLY_ACTIVE_ARCH=YES PRODUCT_BUNDLE_IDENTIFIER="$bundle" "$@" build
xcrun simctl install "$device" "$out/derived/Build/Products/Debug-iphonesimulator/PineNativeDemo.app"
data="$(xcrun simctl get_app_container "$device" "$bundle" data)/Documents/gallery"
trap 'xcrun simctl terminate "$device" "$bundle" >/dev/null 2>&1 || true' EXIT
rm -rf "$data"
xcrun simctl launch --terminate-running-process "$device" "$bundle" --pine-check-gallery
for _ in $(seq 1 900); do
    [[ -s "$data/status" ]] && break
    sleep 0.2
done
[[ -d "$data" ]] && cp -R "$data" "$out/screens"
cat "$out/screens/status"
echo
grep -q '^passed$' "$out/screens/status"
echo "iOS の組版見本を確認しました（$out/screens）"
