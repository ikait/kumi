#!/usr/bin/env bash
# iOS のデモを、署名していない ipa にまとめる。使う人が自分の証明書で署名して端末に入れる。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(cat sdk/VERSION)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 2
out="$PWD/dist/demo"
work="$PWD/.tmp/package-demo-ios"
ipa="$out/Pine-$version-Demo-iOS-unsigned.ipa"
rm -rf "$work"
mkdir -p "$out" "$work/Payload"

scripts/build-ios-ffi.sh
tree=clean
[[ -z "$(git status --porcelain)" ]] || tree=dirty
xcodebuild archive -project examples/native/ios/PineNativeDemo.xcodeproj -scheme PineNativeDemo \
  -configuration Release -destination 'generic/platform=iOS' \
  -derivedDataPath "$work/derived" -archivePath "$work/demo.xcarchive" \
  CODE_SIGNING_ALLOWED=NO \
  PINE_GIT_REVISION="$(git rev-parse HEAD)" PINE_GIT_TREE_STATE="$tree"

cp -R "$work/demo.xcarchive/Products/Applications/PineNativeDemo.app" "$work/Payload/"
app="$work/Payload/PineNativeDemo.app"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Info.plist"
cp LICENSE "$app/"
python3 scripts/sdk-notices.py > "$app/NOTICE.txt"

# 実機用のアプリであることと、署名が付いていないことを確かめる。
[[ "$(xcrun lipo -archs "$app/PineNativeDemo")" == arm64 ]]
xcrun vtool -show-build "$app/PineNativeDemo" | grep -E 'platform IOS$'
[[ "$(plutil -extract CFBundleIdentifier raw -o - "$app/Info.plist")" == dev.pine.sample.ios ]]
if [[ -e "$app/_CodeSignature" || -e "$app/embedded.mobileprovision" ]]; then
  echo '署名のない ipa に、署名の情報が入っています' >&2
  exit 1
fi

rm -f "$ipa"
(cd "$work" && zip -qry -X "$ipa" Payload)
unzip -tq "$ipa"
echo "iOS のデモ: $ipa"
