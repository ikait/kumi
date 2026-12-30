#!/usr/bin/env bash
# 組版デモと MCP サーバーに同梱する書体と、そのライセンスを、指定したフォルダーに取得する。
set -euo pipefail
cache="$1"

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
