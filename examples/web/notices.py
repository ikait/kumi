"""WebAssembly に組み込むライブラリのライセンスを、実際の版から集めて出力する。"""
import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
MANIFEST = Path(__file__).with_name("engine") / "Cargo.toml"


# 二つ目からの引数は、組み込む機能を選ぶ cargo の引数。
FEATURES = sys.argv[2:]


def cargo(*args):
    command = ["cargo", *args, "--locked", "--manifest-path", str(MANIFEST), *FEATURES]
    return subprocess.check_output(command, text=True)


def main(target):
    graph = json.loads(cargo("metadata", "--filter-platform", target, "--format-version", "1"))
    tree = cargo("tree", "--target", target, "--edges", "normal", "--prefix", "none",
                 "--no-dedupe", "--format", "{p}")
    used = {line.split(" (")[0] for line in tree.splitlines()}
    print("Kumi\n")
    print((ROOT / "LICENSE").read_text())
    for package in sorted(graph["packages"], key=lambda p: (p["name"], p["version"])):
        if not package["source"] or f"{package['name']} v{package['version']}" not in used:
            continue
        folder = Path(package["manifest_path"]).parent
        files = [p for p in sorted(folder.iterdir())
                 if p.is_file() and p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "UNLICENSE"))]
        print("-" * 72)
        print(package["name"], package["version"], package["license"])
        print("著者:", ", ".join(package["authors"]) or "記載なし", package["repository"] or "", "\n")
        if not files:
            if "Apache-2.0" not in package["license"]:
                raise RuntimeError(f"{package['name']} のライセンスの全文がない")
            print("Apache License 2.0 を適用する。全文は、このファイルのほかの項目にある。\n")
        for path in files:
            print(path.read_text(errors="replace"))


if __name__ == "__main__":
    main(sys.argv[1])
