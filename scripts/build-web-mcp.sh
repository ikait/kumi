#!/usr/bin/env bash
# 組版の MCP サーバーを dist/mcp に作り、Claude Desktop に入れる dist/kumi.mcpb にまとめる。
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist/mcp
cache=.tmp/web-fonts
source=examples/web/mcp
target=wasm32-unknown-unknown

scripts/fetch-web-fonts.sh "$cache"
[[ -d "$source/node_modules" ]] || npm --prefix "$source" ci

# ビルドしたフォルダーの名前を配布物に残さない。
RUSTFLAGS="--remap-path-prefix=$PWD=/kumi --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  CARGO_TARGET_DIR=target/web cargo build --release --locked --lib --features agent \
  --target "$target" --manifest-path examples/web/engine/Cargo.toml

rm -rf "$out" dist/kumi.mcpb
mkdir -p "$out/fonts"
cp "$cache"/*.otf "$out/fonts/"
cp "$cache/OFL.txt" "$source/manifest.json" examples/web/profiles/JapanColor2011Coated.icc "$out/"
cp "target/web/$target/release/kumi_web_engine.wasm" "$out/engine.wasm"
python3 examples/web/notices.py "$target" --features agent > "$out/NOTICE.txt"
cat examples/web/profiles/NOTICE.txt >> "$out/NOTICE.txt"
node "$source/bundle.js" "$out"
"$source/node_modules/.bin/mcpb" pack "$out" dist/kumi.mcpb
