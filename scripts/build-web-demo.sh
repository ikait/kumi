#!/usr/bin/env bash
# 組版デモを dist/web に作る。--single を付けると、一つの HTML にまとめた版も作る。
set -euo pipefail
cd "$(dirname "$0")/.."

out=dist/web
cache=.tmp/web-fonts
manifest=examples/web/engine/Cargo.toml
target=wasm32-unknown-unknown

mkdir -p "$cache"
# 書体は大きいのでリポジトリに入れず、版と内容を固定して取得する。
source=https://raw.githubusercontent.com/notofonts/noto-cjk/Serif2.003
while read -r hash path; do
  file="$cache/${path##*/}"
  if ! echo "$hash  $file" | sha256sum --check --status 2>/dev/null; then
    curl --fail --silent --show-error --location --retry 3 -o "$file" "$source/$path"
    echo "$hash  $file" | sha256sum --check --quiet
  fi
done <<'FONTS'
2c9a12dbd4f2408c4610c7ee84a108b62d7236c3775baed618c64d9cb44b2f04 Serif/SubsetOTF/JP/NotoSerifJP-Regular.otf
1e03488a0d5e819f07fcd74f54703a7961ba466d3ae900f8a2a730541e6d4543 Serif/SubsetOTF/JP/NotoSerifJP-Bold.otf
dff723ba59d57d136764a04b9b2d03205544f7cd785a711442d6d2d085ac5073 Sans/SubsetOTF/JP/NotoSansJP-Regular.otf
1b0edfb500b73a4fa8a4fcaae1bbbd403994e08e73e3e0da37e70d3853f42c5f Sans/SubsetOTF/JP/NotoSansJP-Bold.otf
FONTS
[[ -s "$cache/OFL.txt" ]] || curl --fail --silent --show-error --location --retry 3 -o "$cache/OFL.txt" "$source/Serif/LICENSE"

# ビルドしたフォルダーの名前を配布物に残さない。
RUSTFLAGS="--remap-path-prefix=$PWD=/pine --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  CARGO_TARGET_DIR=target/web cargo build --release --locked --lib --target "$target" --manifest-path "$manifest"

rm -rf "$out"
mkdir -p "$out/fonts"
cp -R examples/web/site/. "$out/"
cp "$cache"/*.otf "$out/fonts/"
cp "$cache/OFL.txt" "$out/"
cp "target/web/$target/release/pine_web_engine.wasm" "$out/engine.wasm"
python3 examples/web/notices.py "$target" > "$out/NOTICE.txt"

if [[ "${1:-}" == --single ]]; then
  python3 examples/web/single_file.py "$out" dist/pine-web-demo.html
fi
echo "$out"
