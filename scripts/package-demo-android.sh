#!/usr/bin/env bash
# Android のデモを、署名していない APK にまとめる。署名は sign-demo-android.sh で付ける。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(cat sdk/VERSION)
out="$PWD/dist/demo"
notices="$PWD/.tmp/package-demo-android/notices"
mkdir -p "$out" "$notices"
cp LICENSE "$notices/"
{
  python3 scripts/sdk-notices.py
  # Apache License 2.0 の全文は、上の Rust ライブラリの表示に含まれる。
  echo 'kotlin-stdlib Apache-2.0'
  echo 'Copyright JetBrains s.r.o. and Kotlin Programming Language contributors.'
} > "$notices/NOTICE.txt"
grep -q 'Apache License' "$notices/NOTICE.txt"

scripts/build-android-ffi.sh
"${GRADLE_BIN:-gradle}" -p examples/native/android :app:assembleStandardRelease \
  "-PkumiFfiLibDir=$PWD/dist/android/jniLibs" "-PkumiNoticesDir=$notices"
cp examples/native/android/app/build/outputs/apk/standard/release/app-standard-release-unsigned.apk \
  "$out/Kumi-$version-Demo-Android-unsigned.apk"
echo "Android のデモ（署名前）: $out/Kumi-$version-Demo-Android-unsigned.apk"
