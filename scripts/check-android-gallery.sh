#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_SERIAL:?set ANDROID_SERIAL to a running emulator}"
export ANDROID_SERIAL
out="$PWD/.tmp/gallery/android"
apk=examples/native/android/app/build/outputs/apk
rm -rf "$out"
mkdir -p "$out"
scripts/build-android-ffi.sh
"${GRADLE_BIN:-gradle}" -p examples/native/android \
    :app:assembleStandardDebug :app:assembleStandardDebugAndroidTest \
    "-PpineFfiLibDir=$PWD/dist/android/jniLibs" "$@"
adb install -r -t "$apk/standard/debug/app-standard-debug.apk"
adb install -r -t "$apk/androidTest/standard/debug/app-standard-debug-androidTest.apk"
adb shell am instrument -w -e class dev.pine.sample.TypographyGalleryTest \
    dev.pine.sample.test/androidx.test.runner.AndroidJUnitRunner | tee "$out/result.txt"
adb pull /sdcard/Android/data/dev.pine.sample/files/gallery "$out/screens" >/dev/null || true
grep -q '^OK (1 test)' "$out/result.txt"
echo "Android の組版見本を確認しました（$out/screens）"
