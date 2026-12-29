"""配布する Rust ライブラリの通常依存について、実際の版のライセンス全文を同梱する。"""
import json
import subprocess
from pathlib import Path


def cargo(*args):
    return subprocess.check_output(["cargo", *args, "--locked"], text=True)


def main():
    packages = {}
    for target in ("aarch64-apple-ios", "aarch64-linux-android"):
        graph = json.loads(cargo("metadata", "--filter-platform", target, "--format-version", "1"))
        names = set(cargo("tree", "-p", "pine-ffi", "--target", target, "--edges", "normal",
                          "--prefix", "none", "--no-dedupe", "--format", "{p}").splitlines())
        for package in graph["packages"]:
            name = package["name"] + " v" + package["version"]
            if package["source"] and any(n.split(" (")[0] == name for n in names):
                packages[name] = package
    if not packages:
        raise RuntimeError("依存関係を確認できません")
    for name, package in sorted(packages.items()):
        print(name, package["license"])
        folder = Path(package["manifest_path"]).parent
        paths = [p for p in sorted(folder.glob("LICENSE*")) if p.is_file()]
        if not paths:
            raise RuntimeError(name)
        for path in paths:
            print(path.read_text())


if __name__ == "__main__":
    main()
