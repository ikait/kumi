#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
platform="${1:-}"
mkdir -p dist/sdk
case "$platform" in
  ios)
    scripts/build-ios-ffi.sh
    dir="$(mktemp -d "$PWD/dist/sdk/.pine-XXXXXX")"
    trap 'rm -rf "$dir"' EXIT
    mkdir -p "$dir/Pine/Sources/Pine" "$dir/headers"
    cp dist/ios/include/pine_ffi.h "$dir/headers/"
    echo 'module PineFFI { header "pine_ffi.h" export * }' > "$dir/headers/module.modulemap"
    xcodebuild -create-xcframework \
      -library dist/ios/aarch64-apple-ios/libpine_ffi.a -headers "$dir/headers" \
      -library dist/ios/universal-apple-ios-sim/libpine_ffi.a -headers "$dir/headers" \
      -output "$dir/Pine/PineFFI.xcframework"
    cp sdk/apple/Package.swift.in "$dir/Pine/Package.swift"
    cp examples/native/ios/{PineNativeRendererSample,PineMetalRenderer}.swift sdk/apple/*.swift "$dir/Pine/Sources/Pine/"
    (cd "$dir/Pine" && swift package dump-package >/dev/null)
    rm -rf dist/sdk/Pine
    mv "$dir/Pine" dist/sdk/
    echo 'Swift Package: dist/sdk/Pine'
    ;;
  android)
    scripts/build-android-ffi.sh
    "${GRADLE_BIN:-gradle}" -p sdk/android assembleRelease publishAllPublicationsToSdkRepository
    cp sdk/android/build/outputs/aar/pine-release.aar dist/sdk/Pine.aar
    echo 'Android library: dist/sdk/Pine.aar'
    ;;
  *) echo "usage: $0 ios|android" >&2; exit 2 ;;
esac
