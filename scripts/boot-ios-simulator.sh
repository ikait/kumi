#!/usr/bin/env bash
# CI で使う iPhone のシミュレーターを選んで日本語の設定で起動し、識別子だけを標準出力に書く。
set -euo pipefail
device="$(xcrun simctl list devices available -j | python3 -c '
import json, re, sys
devices = json.load(sys.stdin)["devices"]
# 画面が2つある機種では撮影先を1つに決められないため、機種専用でない iOS の iPhone から選ぶ。
# 一覧の順番は決まっていないので、版の番号を比べて最も新しい iOS を使う。
runtimes = {tuple(map(int, m.groups())): found for name, found in devices.items()
            if (m := re.search(r"\.iOS-(\d+)-(\d+)$", name))}
print(next(d["udid"] for version in sorted(runtimes, reverse=True)
           for d in runtimes[version] if d["name"].startswith("iPhone")))')"
xcrun simctl bootstatus "$device" -b >&2
# 書体の指定がない本文では、端末の言語によって漢字やかなの字形が変わる。基準画像と同じ日本語にする。
xcrun simctl spawn "$device" defaults write -g AppleLanguages -array ja-JP
xcrun simctl spawn "$device" defaults write -g AppleLocale ja_JP
xcrun simctl shutdown "$device" >&2
xcrun simctl bootstatus "$device" -b >&2
echo "$device"
