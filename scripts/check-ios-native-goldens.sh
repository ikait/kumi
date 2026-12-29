#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IOS_DIR="${ROOT_DIR}/examples/native/ios"
BUILD_DIR="${ROOT_DIR}/.tmp/native-goldens/ios"
APP_DIR="${BUILD_DIR}/PineNativeDemo.app"
CAPTURE_DIR="${BUILD_DIR}/captures"
BUNDLE_ID="dev.pine.sample.ios"

command -v xcrun >/dev/null
command -v codesign >/dev/null

if [[ -n "${PINE_IOS_SIMULATOR_UDID:-}" ]]; then
  DEVICE="${PINE_IOS_SIMULATOR_UDID}"
else
  DEVICE="$(xcrun simctl list devices booted | awk -F '[()]' '/Booted/ { print $2 }')"
fi
if [[ -z "${DEVICE}" || "${DEVICE}" == *$'\n'* ]]; then
  echo "Expected exactly one booted iOS simulator; set PINE_IOS_SIMULATOR_UDID" >&2
  exit 1
fi

cleanup() {
  xcrun simctl terminate "${DEVICE}" "${BUNDLE_ID}" >/dev/null 2>&1 || true
}
trap cleanup EXIT

RUNTIME_VERSION="$(xcrun simctl getenv "${DEVICE}" SIMULATOR_RUNTIME_VERSION | tr -d '\r')"
if [[ ! "${RUNTIME_VERSION}" =~ ^[0-9]+(\.[0-9]+)+$ ]]; then
  echo "Unknown iOS simulator runtime: ${RUNTIME_VERSION}" >&2
  exit 1
fi
# CI の iOS は順次新しくなる。同じ版の基準画像がなければ、保存済みのうち最も新しい版と比べる。
GOLDENS="${ROOT_DIR}/examples/native/goldens"
BASELINE_VERSION="${RUNTIME_VERSION}"
if [[ ! -d "${GOLDENS}/ios-${BASELINE_VERSION}" ]]; then
  BASELINE_VERSION="$(ls "${GOLDENS}" | sed -n 's/^ios-//p' | sort -V | tail -1)"
fi
GOLDEN_DIR="${GOLDENS}/ios-${BASELINE_VERSION}"

"${ROOT_DIR}/scripts/build-ios-ffi.sh"
rm -rf "${BUILD_DIR}"
mkdir -p "${APP_DIR}"

HOST_ARCH="$(uname -m)"
if [[ "${HOST_ARCH}" != "arm64" && "${HOST_ARCH}" != "x86_64" ]]; then
  echo "Unsupported simulator host architecture: ${HOST_ARCH}" >&2
  exit 1
fi

# Pine文庫用の Metal 描画は、SDK としてビルドするときだけ現れる入口に依存する。
SDK_SOURCES=()
for source in "${ROOT_DIR}/sdk/apple/"*.swift; do
  [[ "${source##*/}" == LibraryMetal.swift ]] || SDK_SOURCES+=("${source}")
done

xcrun --sdk iphonesimulator swiftc \
  -target "${HOST_ARCH}-apple-ios15.0-simulator" \
  -parse-as-library \
  -emit-executable \
  -I "${IOS_DIR}" \
  -Xcc "-fmodule-map-file=${IOS_DIR}/module.modulemap" \
  -L "${ROOT_DIR}/dist/ios/universal-apple-ios-sim" \
  -lpine_ffi \
  "${IOS_DIR}/PineNativeRendererSample.swift" \
  "${IOS_DIR}/PineNativeRendererUsageSmoke.swift" \
  "${ROOT_DIR}/examples/shared/ios/ReaderInteraction.swift" \
  "${IOS_DIR}/PineReader.swift" \
  "${IOS_DIR}/PineMetalRenderer.swift" \
  "${IOS_DIR}/ReaderComparison.swift" \
  "${SDK_SOURCES[@]}" \
  "${IOS_DIR}/TypographyGallery.swift" \
  "${IOS_DIR}/PineNativeDemoViewController.swift" \
  "${IOS_DIR}/PineNativeGoldenCapture.swift" \
  "${IOS_DIR}/PineNativeDemoAppDelegate.swift" \
  -o "${APP_DIR}/PineNativeDemo"

cp "${ROOT_DIR}/examples/native/fixtures/"{novel.xhtml,chapter.xhtml,botchan.xhtml,reader-settings.json} "${APP_DIR}/"
cp -R "${ROOT_DIR}/examples/native/fixtures/gallery" "${APP_DIR}/"
cp "${IOS_DIR}/Info.plist" "${APP_DIR}/Info.plist"
plutil -replace CFBundleExecutable -string PineNativeDemo "${APP_DIR}/Info.plist"
plutil -replace CFBundleIdentifier -string "${BUNDLE_ID}" "${APP_DIR}/Info.plist"
plutil -replace CFBundleName -string PineNativeDemo "${APP_DIR}/Info.plist"
plutil -replace CFBundleDisplayName -string "Pine Native Demo" "${APP_DIR}/Info.plist"
plutil -insert MinimumOSVersion -string 15.0 "${APP_DIR}/Info.plist" 2>/dev/null || \
  plutil -replace MinimumOSVersion -string 15.0 "${APP_DIR}/Info.plist"

mkdir -p "${APP_DIR}/NativeGoldens"
for fixture in horizontal vertical; do
  # アプリは、動いている iOS の版が付いた名前で基準画像を探す。
  cp "${GOLDEN_DIR}/ios-${BASELINE_VERSION}-${fixture}.png" \
    "${APP_DIR}/NativeGoldens/ios-${RUNTIME_VERSION}-${fixture}.png"
done

codesign --force --sign - "${APP_DIR}" >/dev/null
xcrun simctl install "${DEVICE}" "${APP_DIR}"
DATA_DIR="$(xcrun simctl get_app_container "${DEVICE}" "${BUNDLE_ID}" data)"
STATUS_FILE="${DATA_DIR}/Documents/native-goldens/status.json"

# 端末の言語に日本語がなくても、同じ基準画像と一致することを確かめる。
FAILED=0
for LANGUAGE in ja-JP en-US; do
  rm -rf "${DATA_DIR}/Documents/native-goldens"
  xcrun simctl launch --terminate-running-process "${DEVICE}" "${BUNDLE_ID}" \
    --pine-capture-goldens -AppleLanguages "(${LANGUAGE})" >/dev/null
  for _ in $(seq 1 600); do
    [[ -f "${STATUS_FILE}" ]] && break
    sleep 0.1
  done
  if [[ ! -f "${STATUS_FILE}" ]]; then
    echo "iOS golden capture did not produce status.json (${LANGUAGE})" >&2
    exit 1
  fi
  # 合わなかった画像も、確認と基準画像の更新に使えるように残す。
  OUTPUT="${CAPTURE_DIR}"
  [[ "${LANGUAGE}" == ja-JP ]] || OUTPUT="${CAPTURE_DIR}/${LANGUAGE}"
  cp -R "${DATA_DIR}/Documents/native-goldens" "${OUTPUT}"
  echo "${LANGUAGE}:"
  cat "${STATUS_FILE}"
  echo
  [[ "$(plutil -extract status raw -o - "${STATUS_FILE}")" == "passed" ]] || FAILED=1
done
if [[ "${FAILED}" != 0 ]]; then
  exit 1
fi

swift "${ROOT_DIR}/scripts/check-reading-pixels.swift" \
  "${CAPTURE_DIR}/ios-${RUNTIME_VERSION}"-{horizontal,vertical}.png
echo "iOS ${RUNTIME_VERSION} の描画は、iOS ${BASELINE_VERSION} の基準画像と一致しました"
