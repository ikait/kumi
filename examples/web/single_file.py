"""dist/web の中身を一つの HTML にまとめる。サーバーがなくても、開くだけで使える。"""
import base64
import json
import re
import sys
from pathlib import Path


def main(folder, output):
    folder = Path(folder)

    def data(path, kind):
        return f"data:{kind};base64," + base64.b64encode((folder / path).read_bytes()).decode()

    def embed(match):
        assets = json.loads(match[2])
        assets = {
            "worker": data(assets["worker"], "text/javascript"),
            "engine": data(assets["engine"], "application/wasm"),
            "fonts": [data(path, "font/otf") for path in assets["fonts"]],
            "profile": data(assets["profile"], "application/vnd.iccprofile"),
            "station": data(assets["station"], "image/png"),
            **{name: data(assets[name], "text/plain") for name in ("booklet", "report")},
        }
        return match[1] + json.dumps(assets) + match[3]

    page = (folder / "index.html").read_text()
    replacements = [
        (r'(<script type="application/json" id="assets">)(.*?)(</script>)', embed),
        (r'<link rel="stylesheet" href="style.css">',
         lambda _: "<style>" + (folder / "style.css").read_text() + "</style>"),
        (r'<script src="(look|app|edit|press|ui)\.js"></script>',
         lambda m: "<script>" + (folder / f"{m[1]}.js").read_text() + "</script>"),
        (r'href="(OFL|NOTICE)\.txt"',
         lambda m: f'download="{m[1]}.txt" href="{data(m[1] + ".txt", "text/plain;charset=utf-8")}"'),
    ]
    for pattern, replacement in replacements:
        page, count = re.subn(pattern, replacement, page, flags=re.S)
        if not count:
            raise RuntimeError(f"置き換える箇所がない: {pattern}")
    Path(output).write_text(page)


if __name__ == "__main__":
    main(*sys.argv[1:])
