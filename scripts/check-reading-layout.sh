#!/usr/bin/env bash
# 短編の組版と、保存済みの基準画像にあるルビと縦中横を調べる。画像の検査は macOS で動く。
set -euo pipefail
cd "$(dirname "$0")/.."
cargo test --locked -p pine-core --test reading_layout_tests
checker="$(mktemp -d)"
trap 'rm -rf "$checker"' EXIT
swiftc scripts/check-reading-pixels.swift -o "$checker/check"
"$checker/check" examples/native/goldens/{ios-*,android-api*}/*-{horizontal,vertical}.png
echo "組版と固定サイズの描画検査に合格しました"
