#!/usr/bin/env bash
# CI のエミュレーターを起動し、引数のコマンドを実行してから止める。
# 先に setup-ci-android.sh --emulator で環境を用意しておく。
set -euo pipefail
: "${ANDROID_HOME:?}" "${RUNNER_TEMP:?}"
(($# > 0)) || { echo "usage: $0 command [args...]" >&2; exit 2; }
export ANDROID_SERIAL=emulator-5554
export ANDROID_AVD_HOME="$RUNNER_TEMP/avd"
mkdir -p "$ANDROID_AVD_HOME"
echo no | "$ANDROID_HOME/cmdline-tools/latest/bin/avdmanager" create avd -n kumi -p "$ANDROID_AVD_HOME/kumi.avd" -k 'system-images;android-35;google_apis;x86_64' -d pixel_7
test -s "$ANDROID_AVD_HOME/kumi.avd/config.ini"
df -h "$ANDROID_AVD_HOME"
# ツールごとの既定の検索先に依存せず、同じ絶対パスから端末を開く。
printf 'avd.ini.encoding=UTF-8\npath=%s\ntarget=android-35\n' "$ANDROID_AVD_HOME/kumi.avd" > "$ANDROID_AVD_HOME/kumi.ini"
"$ANDROID_HOME/emulator/emulator" -list-avds | grep -Fx kumi
adb start-server
"$ANDROID_HOME/emulator/emulator" -avd kumi -port 5554 -no-window -no-audio -no-snapshot -no-boot-anim -gpu swiftshader_indirect > "$RUNNER_TEMP/emulator.log" 2>&1 &
pid=$!
trap 'kill "$pid" 2>/dev/null || true' EXIT
trap 'tail -60 "$RUNNER_TEMP/emulator.log"; timeout 10 adb logcat -b crash -d || true' ERR
for _ in {1..90}; do
  kill -0 "$pid"
  if timeout 4 adb shell getprop sys.boot_completed 2>/dev/null | grep 1 >/dev/null; then break; fi
  sleep 2
done
timeout 5 adb shell getprop sys.boot_completed | grep 1 >/dev/null
adb shell input keyevent 82
"$@"
