#!/usr/bin/env bash
# CI で使う iPhone のシミュレーターを選んで起動し、識別子だけを標準出力に書く。
set -euo pipefail
device="$(xcrun simctl list devices available -j | python3 -c '
import json, re, sys
devices = json.load(sys.stdin)["devices"]
# 画面が2つある機種では撮影先を1つに決められないため、機種専用でない iOS の iPhone から選ぶ。
print(next(d["udid"] for runtime in reversed(list(devices)) if re.search(r"\.iOS-\d+-\d+$", runtime)
           for d in devices[runtime] if d["name"].startswith("iPhone")))')"
xcrun simctl bootstatus "$device" -b >&2
echo "$device"
