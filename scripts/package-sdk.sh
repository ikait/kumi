#!/usr/bin/env bash
# リリースに載せるファイルを作る。タグ作成やアップロードは行わない。
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(cat sdk/VERSION)
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || exit 2
for crate in kumi-core kumi-ffi; do
  grep -Fxq "version = \"$version\"" "crates/$crate/Cargo.toml"
done
export PROFILE=release
scripts/build-sdk.sh ios
scripts/build-sdk.sh android

out="$PWD/dist/sdk/release-$version"
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
mkdir -p "$out"
cp -R dist/sdk/Kumi "$stage/"
for module in kumi kumi-compose; do
  directory="maven/dev/kumi/$module/$version"
  mkdir -p "$stage/$directory"
  cp dist/sdk/"$directory"/* "$stage/$directory/"
  test -s "$stage/$directory/$module-$version.aar"
done
cp LICENSE sdk/{README.md,VERSION} "$stage/"
python3 scripts/sdk-notices.py > "$stage/NOTICE.txt"
(cd "$stage/Kumi" && swift package dump-package >/dev/null)
(cd "$stage" && python3 - "$out" "$version" <<'PY'
from pathlib import Path
from zipfile import ZipFile, ZIP_DEFLATED
import sys
for suffix, root in [('Swift', 'Kumi'), ('Maven', 'maven')]:
    target = Path(sys.argv[1]) / f'Kumi-{sys.argv[2]}-{suffix}.zip'
    with ZipFile(target,'w',ZIP_DEFLATED) as archive:
        for path in sorted(Path(root).rglob('*')):
            if path.is_file() and path.name != '.DS_Store' and '.build' not in path.parts:
                archive.write(path)
        for name in ('LICENSE','NOTICE.txt','README.md','VERSION'):
            archive.write(name)
PY
)
(cd "$out" && shasum -a 256 Kumi-"$version"-{Swift,Maven}.zip > SHA256SUMS && shasum -c SHA256SUMS)
