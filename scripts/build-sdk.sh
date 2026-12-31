#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
platform="${1:-}"
mkdir -p dist/sdk
case "$platform" in
  ios)
    scripts/build-ios-ffi.sh
    dir="$(mktemp -d "$PWD/dist/sdk/.kumi-XXXXXX")"
    trap 'rm -rf "$dir"' EXIT
    mkdir -p "$dir/Kumi/Sources/Kumi" "$dir/headers"
    cp dist/ios/include/kumi_ffi.h "$dir/headers/"
    echo 'module KumiFFI { header "kumi_ffi.h" export * }' > "$dir/headers/module.modulemap"
    xcodebuild -create-xcframework \
      -library dist/ios/aarch64-apple-ios/libkumi_ffi.a -headers "$dir/headers" \
      -library dist/ios/universal-apple-ios-sim/libkumi_ffi.a -headers "$dir/headers" \
      -output "$dir/Kumi/KumiFFI.xcframework"
    cp sdk/apple/Package.swift.in "$dir/Kumi/Package.swift"
    cp examples/native/ios/{KumiNativeRendererSample,KumiMetalRenderer}.swift sdk/apple/*.swift "$dir/Kumi/Sources/Kumi/"
    (cd "$dir/Kumi" && swift package dump-package >/dev/null)
    rm -rf dist/sdk/Kumi
    mv "$dir/Kumi" dist/sdk/
    echo 'Swift Package: dist/sdk/Kumi'
    ;;
  android)
    scripts/build-android-ffi.sh
    "${GRADLE_BIN:-gradle}" -p sdk/android assembleRelease publishAllPublicationsToSdkRepository
    cp sdk/android/build/outputs/aar/kumi-release.aar dist/sdk/Kumi.aar
    echo 'Android library: dist/sdk/Kumi.aar'
    ;;
  *) echo "usage: $0 ios|android" >&2; exit 2 ;;
esac
