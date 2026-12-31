#!/usr/bin/env bash
# 組版デモを dist/web に作る。--single を付けると、一つの HTML にまとめた版も作る。
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist/web
cache=.tmp/web-fonts
manifest=examples/web/engine/Cargo.toml
target=wasm32-unknown-unknown

scripts/fetch-web-fonts.sh "$cache"

# ビルドしたフォルダーの名前を配布物に残さない。
RUSTFLAGS="--remap-path-prefix=$PWD=/kumi --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  CARGO_TARGET_DIR=target/web cargo build --release --locked --lib --target "$target" --manifest-path "$manifest"

rm -rf "$out"
mkdir -p "$out/fonts"
cp -R examples/web/site/. "$out/"
cp "$cache"/*.otf "$out/fonts/"
cp "$cache/OFL.txt" examples/web/profiles/JapanColor2011Coated.icc "$out/"
cp "target/web/$target/release/kumi_web_engine.wasm" "$out/engine.wasm"
python3 examples/web/notices.py "$target" > "$out/NOTICE.txt"
cat examples/web/profiles/NOTICE.txt >> "$out/NOTICE.txt"

if [[ "${1:-}" == --single ]]; then
  python3 examples/web/single_file.py "$out" dist/kumi-web-demo.html
fi
echo "$out"
