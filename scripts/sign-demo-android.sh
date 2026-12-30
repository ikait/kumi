#!/usr/bin/env bash
# Android のデモに署名する。
#   sign-demo-android.sh 署名前.apk 署名後.apk
# 鍵は PINE_DEMO_KEYSTORE（PKCS#12 のファイル）と PINE_DEMO_KEYSTORE_PASSWORD で渡す。
# --throwaway を付けると、検査だけに使う鍵をその場で作る。配布には使わない。
set -euo pipefail
throwaway=false
if [[ "${1:-}" == --throwaway ]]; then throwaway=true; shift; fi
input="${1:?署名前の APK を指定する}"
output="${2:?署名後の APK を指定する}"
tools="$(find "${ANDROID_HOME:?}/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
if "$throwaway"; then
  PINE_DEMO_KEYSTORE="$work/throwaway.p12"
  export PINE_DEMO_KEYSTORE_PASSWORD=throwaway
  keytool -genkeypair -keystore "$PINE_DEMO_KEYSTORE" -storetype PKCS12 -alias demo \
    -storepass:env PINE_DEMO_KEYSTORE_PASSWORD -keyalg RSA -keysize 2048 -validity 1 -dname 'CN=Pine throwaway'
fi
: "${PINE_DEMO_KEYSTORE:?署名の鍵を指定する}" "${PINE_DEMO_KEYSTORE_PASSWORD:?鍵のパスワードを指定する}"
"$tools/zipalign" -c -P 16 4 "$input"
"$tools/apksigner" sign --ks "$PINE_DEMO_KEYSTORE" --ks-type PKCS12 \
  --ks-pass env:PINE_DEMO_KEYSTORE_PASSWORD --out "$output" "$input"
rm -f "$output.idsig"
"$tools/apksigner" verify --print-certs "$output"
