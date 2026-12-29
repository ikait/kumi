#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
: "${ANDROID_SERIAL:?set ANDROID_SERIAL to a test emulator}"
[[ "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" == 1 ]] || exit 2
if [[ -z "${PINE_SDK_DIR:-}" ]]; then scripts/build-sdk.sh android; fi
"${GRADLE_BIN:-gradle}" -p sdk/tests/android assembleDebug
app=dev.pine.consumer
adb install -r -t sdk/tests/android/build/outputs/apk/debug/consumer-debug.apk
build=.tmp/sdk-consumer/android
mkdir -p "$build"
python3 scripts/make-test-epub.py "$build/epub"
for book in "$build"/epub/*.epub; do
  adb shell -T run-as "$app" sh -c "'mkdir -p files && cat > files/${book##*/}'" <"$book"
done
chapters=false
if [[ -n "${PINE_CHAPTER_DIR:-}" ]]; then
  for chapter in 001 055 110; do
    adb shell -T run-as "$app" sh -c "'cat > $chapter.xhtml'" <"$PINE_CHAPTER_DIR/$chapter.xhtml"
  done
  chapters=true
fi
for mode in horizontal vertical columns-horizontal columns-vertical {note,moved,returned}-{horizontal,vertical}; do
  notes=()
  case "$mode" in note-*|moved-*|returned-*) notes=(--es notes "${mode%-*}") ;; esac
  sample=false
  [[ "$mode" != columns-* ]] || sample=true
  flag=false
  [[ "$mode" != *vertical ]] || flag=true
  adb shell run-as "$app" rm -f files/status
  adb shell am start -S -W -n "$app/.ConsumerActivity" --ez vertical "$flag" --ez chapters "$chapters" --ez columns "$sample" ${notes[@]+"${notes[@]}"}
  for _ in $(seq 1 80); do
    if adb shell run-as "$app" cat files/status 2>/dev/null | grep -q passed; then break; fi
    sleep 0.25
  done
  adb shell run-as "$app" cat files/status | grep -q passed
  sleep 0.6
  adb exec-out screencap -p >"$build/$mode.png"
done
echo 'Android SDK consumer passed'
