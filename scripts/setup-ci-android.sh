#!/usr/bin/env bash
# GitHub のランナーに Android の開発環境を用意し、後続のステップが使う環境変数を書き出す。
# --emulator を付けると、表示の検査に使うエミュレーターも入れる（Linux だけ）。
set -euo pipefail
: "${GITHUB_ENV:?GitHub Actions の中で実行する}" "${GITHUB_PATH:?}" "${RUNNER_TEMP:?}" "${ANDROID_HOME:?}"
emulator=false
[[ "${1:-}" != --emulator ]] || emulator=true
ndk=27.0.12077973
gradle=8.14.3

rustup update stable --no-self-update
rustup default stable
rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android

curl -fsSL --retry 3 "https://services.gradle.org/distributions/gradle-$gradle-bin.zip" -o "$RUNNER_TEMP/gradle.zip"
echo "bd71102213493060956ec229d946beee57158dbd89d0e62b91bca0fa2c5f3531  $RUNNER_TEMP/gradle.zip" | shasum -a 256 -c -
unzip -q "$RUNNER_TEMP/gradle.zip" -d "$RUNNER_TEMP"
rm "$RUNNER_TEMP/gradle.zip"

packages=('platforms;android-35' "ndk;$ndk" 'cmake;3.22.1')
if "$emulator"; then packages+=(emulator 'system-images;android-35;google_apis;x86_64'); fi
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" "${packages[@]}"
if "$emulator"; then
  # 仮想端末は初回起動で 7 GB 以上を要求する。使い捨ての GitHub ランナーでだけ、
  # ビルドで使わない別バージョンの NDK を外して空き容量を確保する。
  if [[ "${RUNNER_ENVIRONMENT:-}" == github-hosted ]]; then
    sudo find "${ANDROID_HOME:?}/ndk" -mindepth 1 -maxdepth 1 -type d -name '[0-9]*' ! -name "$ndk" -print -exec rm -rf -- {} +
  fi
  sudo chmod 666 /dev/kvm
fi

java="${JAVA_HOME_17_X64:-${JAVA_HOME_17_arm64:-}}"
test -x "$java/bin/java"
{
  echo "JAVA_HOME=$java"
  echo "ANDROID_NDK_HOME=$ANDROID_HOME/ndk/$ndk"
  echo "GRADLE_BIN=$RUNNER_TEMP/gradle-$gradle/bin/gradle"
} >> "$GITHUB_ENV"
echo "$ANDROID_HOME/platform-tools" >> "$GITHUB_PATH"
