#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."

case "${1:-}" in
  ios|android) platform="$1" ;;
  *) echo "usage: $0 ios|android" >&2; exit 2 ;;
esac

python3 examples/aozora/prepare.py
scripts/build-sdk.sh "$platform"
if [[ "$platform" == ios ]]; then
  (cd examples/aozora/ios && xcodegen generate)
  echo "Xcode: examples/aozora/ios/KumiLibrary.xcodeproj"
else
  "${GRADLE_BIN:-gradle}" -p examples/aozora/android assembleDebug
  echo "APK: examples/aozora/android/build/outputs/apk/debug/KumiLibrary-debug.apk"
fi
