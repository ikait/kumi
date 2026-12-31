#!/usr/bin/env bash
set -euo pipefail

PROFILE="${PROFILE:-release}"
DIST_DIR="${DIST_DIR:-dist/ios}"
CRATE="kumi-ffi"
HEADER="crates/kumi-ffi/include/kumi_ffi.h"
TARGETS=(
  "aarch64-apple-ios"
  "aarch64-apple-ios-sim"
  "x86_64-apple-ios"
)

"$(dirname "${BASH_SOURCE[0]}")/check-ffi-header.sh"

# 配布物に、ビルドした環境のフォルダー名を残さない。
export CARGO_ENCODED_RUSTFLAGS="${CARGO_ENCODED_RUSTFLAGS:+${CARGO_ENCODED_RUSTFLAGS}"$'\x1f'"}--remap-path-prefix=${CARGO_HOME:-${HOME}/.cargo}=/cargo"$'\x1f'"--remap-path-prefix=${PWD}=/kumi"

if [[ "${PROFILE}" == "release" ]]; then
  PROFILE_DIR="release"
else
  PROFILE_DIR="debug"
fi

mkdir -p "${DIST_DIR}/include"
cp "${HEADER}" "${DIST_DIR}/include/kumi_ffi.h"

for target in "${TARGETS[@]}"; do
  if [[ "${PROFILE}" == "release" ]]; then
    cargo build -p "${CRATE}" --target "${target}" --release
  else
    cargo build -p "${CRATE}" --target "${target}"
  fi
  mkdir -p "${DIST_DIR}/${target}"
  cp "target/${target}/${PROFILE_DIR}/libkumi_ffi.a" "${DIST_DIR}/${target}/libkumi_ffi.a"
done

command -v xcrun >/dev/null
SIMULATOR_DIR="${DIST_DIR}/universal-apple-ios-sim"
mkdir -p "${SIMULATOR_DIR}"
xcrun lipo -create \
  "${DIST_DIR}/aarch64-apple-ios-sim/libkumi_ffi.a" \
  "${DIST_DIR}/x86_64-apple-ios/libkumi_ffi.a" \
  -output "${SIMULATOR_DIR}/libkumi_ffi.a"

if [[ "${CREATE_XCFRAMEWORK:-0}" == "1" ]]; then
  command -v xcodebuild >/dev/null
  rm -rf "${DIST_DIR}/KumiFFI.xcframework"
  xcodebuild -create-xcframework \
    -library "${DIST_DIR}/aarch64-apple-ios/libkumi_ffi.a" -headers "${DIST_DIR}/include" \
    -library "${SIMULATOR_DIR}/libkumi_ffi.a" -headers "${DIST_DIR}/include" \
    -output "${DIST_DIR}/KumiFFI.xcframework"
fi

printf 'iOS FFI artifacts written to %s\n' "${DIST_DIR}"
