#!/usr/bin/env bash
# 署名した Android のデモをエミュレーターに入れ、起動して画面を保存する。
set -euo pipefail
cd "$(dirname "$0")/.."
: "${ANDROID_SERIAL:?set ANDROID_SERIAL to a test emulator}"
[[ "$(adb shell getprop ro.kernel.qemu | tr -d '\r')" == 1 ]] || exit 2
apk="${1:?APK を指定する}"
app=dev.pine.sample
out=.tmp/demo-android
mkdir -p "$out"
adb install -r "$apk"
adb logcat -b crash -c
adb shell am start -W -n "$app/.PineNativeDemoActivity"
sleep 5
adb exec-out screencap -p > "$out/screen.png"
adb shell pidof "$app"
[[ -z "$(adb logcat -b crash -d | grep -F "$app" || true)" ]]
adb shell dumpsys package "$app" | grep -F "versionName=$(cat sdk/VERSION)"
echo 'Android のデモが起動しました'
