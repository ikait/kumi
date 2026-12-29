#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ANDROID_DIR="${ROOT_DIR}/examples/native/android"
GOLDEN_DIR="${ROOT_DIR}/examples/native/goldens/android-api36"
CAPTURE_DIR="/sdcard/Android/data/dev.pine.sample/files/native-goldens"
GRADLE_BIN="${GRADLE_BIN:-}"

if [[ -z "${GRADLE_BIN}" ]]; then
  GRADLE_BIN="$(find "${HOME}/.gradle/wrapper/dists" -path '*/bin/gradle' -type f 2>/dev/null | sort -V | tail -1)"
fi
if [[ ! -x "${GRADLE_BIN}" ]]; then
  echo "Gradle executable not found; set GRADLE_BIN" >&2
  exit 1
fi
command -v adb >/dev/null

if [[ -n "${ANDROID_SERIAL:-}" ]]; then
  DEVICE="${ANDROID_SERIAL}"
else
  DEVICE="$(adb devices | awk 'NR > 1 && $2 == "device" { print $1 }')"
fi
if [[ -z "${DEVICE}" || "${DEVICE}" == *$'\n'* ]]; then
  echo "Expected exactly one Android device; set ANDROID_SERIAL" >&2
  exit 1
fi
export ANDROID_SERIAL="${DEVICE}"
LOCAL_CAPTURE="$(mktemp -d)"

cleanup() {
  rm -rf "${LOCAL_CAPTURE}"
  adb uninstall dev.pine.sample.test >/dev/null 2>&1 || true
  adb uninstall dev.pine.sample >/dev/null 2>&1 || true
}
trap cleanup EXIT

API_LEVEL="$(adb shell getprop ro.build.version.sdk | tr -d '\r')"
if [[ "${API_LEVEL}" != "36" ]]; then
  echo "Android native goldens require API 36, found API ${API_LEVEL}" >&2
  exit 1
fi

"${ROOT_DIR}/scripts/build-android-ffi.sh"

"${GRADLE_BIN}" \
  -p "${ANDROID_DIR}" \
  :app:assembleStandardDebug \
  :app:assembleStandardDebugAndroidTest \
  "-PpineFfiLibDir=${ROOT_DIR}/dist/android/jniLibs"

APP_APK="${ANDROID_DIR}/app/build/outputs/apk/standard/debug/app-standard-debug.apk"
TEST_APK="${ANDROID_DIR}/app/build/outputs/apk/androidTest/standard/debug/app-standard-debug-androidTest.apk"
adb install -r -t "${APP_APK}" >/dev/null
adb install -r -t "${TEST_APK}" >/dev/null

INSTRUMENT_ARGS=(
  -w
  -e class dev.pine.sample.PineNativeGoldenTest
)
if [[ "${UPDATE_NATIVE_GOLDENS:-0}" == "1" ]]; then
  INSTRUMENT_ARGS+=(-e pineUpdateGoldens true)
fi
INSTRUMENT_OUTPUT="$(
  adb shell am instrument \
    "${INSTRUMENT_ARGS[@]}" \
    dev.pine.sample.test/androidx.test.runner.AndroidJUnitRunner
)"
printf '%s\n' "${INSTRUMENT_OUTPUT}"
if [[ "${INSTRUMENT_OUTPUT}" != *"OK (4 tests)"* ]]; then
  echo "Android native golden instrumentation did not pass all 4 tests" >&2
  exit 1
fi

if [[ "$(uname -s)" == Darwin || "${UPDATE_NATIVE_GOLDENS:-0}" == "1" ]]; then
  for mode in horizontal vertical; do
    adb pull "${CAPTURE_DIR}/android-api36-${mode}.png" "${LOCAL_CAPTURE}/"
  done
fi
if [[ "$(uname -s)" == Darwin ]]; then
  swift "${ROOT_DIR}/scripts/check-reading-pixels.swift" sample \
    "${LOCAL_CAPTURE}/android-api36"-{horizontal,vertical}.png
else
  echo "Skipping additional pixel checks (requires macOS)" >&2
fi

if [[ "${UPDATE_NATIVE_GOLDENS:-0}" == "1" ]]; then
  mkdir -p "${GOLDEN_DIR}"
  cp "${LOCAL_CAPTURE}/android-api36"-{horizontal,vertical}.png "${GOLDEN_DIR}/"
  echo "Android native goldens updated in ${GOLDEN_DIR}"
else
  echo "Android native goldens match API 36 baselines"
fi
