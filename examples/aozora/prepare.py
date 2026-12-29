"""青空文庫の目録と、最初から読めるおすすめ作品をローカルで用意する。"""

import argparse
import csv
import io
import json
import re
import shutil
import subprocess
import unicodedata
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = "https://www.aozora.gr.jp/"
INDEX = ROOT + "index_pages/list_person_all_extended_utf8.zip"
PICKS = ("456", "127", "1567", "773", "424", "92", "624", "752", "628", "301", "43754", "799")
WORK = re.compile(re.escape(ROOT) + r"(cards/[0-9]+/files/[0-9a-zA-Z_-]+\.html)")


def catalog(rows):
    works = {}
    for row in rows:
        match = WORK.fullmatch(row["XHTML/HTMLファイルURL"])
        if row["作品著作権フラグ"] != "なし" or not match:
            continue
        book = works.setdefault(str(int(row["作品ID"])), (match[1], row, [], []))
        role = row["役割フラグ"]
        name = row["姓"] + row["名"]
        credit = name if role == "著者" else f"{name}（{role}）"
        if credit not in book[2]:
            book[2].insert(0 if role == "著者" else len(book[2]), credit)
        book[3].append(row["姓読み"] + row["名読み"])

    # 両 OS で同じ並び・同じ検索結果になるよう、読みと表記ゆれをここでまとめる。
    for key, (path, row, people, kana) in sorted(
        works.items(), key=lambda pair: pair[1][1]["ソート用読み"]
    ):
        title = row["作品名"] + ("　" + row["副題"] if row["副題"] else "")
        byline = "・".join(people)
        terms = "|".join([title, row["作品名読み"], row["副題読み"], byline, *kana])
        terms = unicodedata.normalize("NFKC", terms).lower()
        terms = "".join(chr(ord(c) - 96) if "ァ" <= c <= "ヶ" else c
                        for c in terms if not c.isspace())
        rank = PICKS.index(key) if key in PICKS else -1
        yield (key, title, byline, row["文字遣い種別"], terms, path,
               row["XHTML/HTMLファイル符号化方式"], row["XHTML/HTMLファイル最終更新日"], str(rank))


def reading_styles():
    # プリセットと組版の選択肢は Native Demo と共通。計測用の文章量や再生設定は配布しない。
    common = HERE.parent / "native/fixtures/reader-settings.json"
    data = json.loads(common.read_text(encoding="utf-8"))
    groups = {"書体と文字": "文字", "段落と組み方向": "段落", "日本語の組版": "組版"}
    fields = []
    group = None
    for field in data["fields"]:
        if "group" in field:
            group = groups.get(field["group"])
        if not group:
            continue
        field["group"] = group
        if field["id"] == "line-height":
            field["title"] = "行送り（倍）"
        fields.append(field)
        if field["id"] == "font-size":
            # SDK の表示部品を使わない Native Demo では効かないため、共通の定義には加えない。
            fields.append(dict(group=group, id="system-text-size", title="端末の文字サイズに合わせる",
                               choices=["off", "on"], labels=["オフ", "オン"], initial="off"))
        if field["id"] == "text-indent":
            for key, title, initial in [("first", "段落先頭の括弧", "full-width"),
                                        ("wrap", "折り返し後の括弧", "flush")]:
                fields.append(dict(group=group, id=f"--pine-{key}-bracket", title=title,
                                   choices=["full-width", "half-width", "flush"],
                                   labels=["全角", "半角", "詰める"], initial=initial))
    return dict(presets=data["presets"], fields=fields,
                headings=(HERE / "headings.css").read_text(encoding="utf-8"))


def gaiji():
    # 外字画像のファイル名は JIS X 0213 の面区点番号。端末の Shift_JIS だけでは
    # 第3・第4水準の漢字を復元できないため、両 OS で同じ対応表を使う。
    chars = {}
    for plane, prefix in [(1, b"\x1b$(Q"), (2, b"\x1b$(P")]:
        for row in range(1, 95):
            for cell in range(1, 95):
                encoded = prefix + bytes([row + 0x20, cell + 0x20]) + b"\x1b(B"
                try:
                    char = encoded.decode("iso2022_jp_2004")
                except UnicodeDecodeError:
                    continue
                chars[f"{plane}-{row:02}-{cell:02}.png"] = char
    return chars


def fetch(url, file, refresh):
    if not file.exists() or refresh:
        tmp = file.with_suffix(".part")
        subprocess.run(["curl", "-fsS", "--max-time", "60", "--retry", "2", url, "-o", tmp],
                       check=True)
        tmp.replace(file)


def prepare(refresh):
    cache = HERE / ".cache"
    cache.mkdir(exist_ok=True)
    index = cache / "list.zip"
    fetch(INDEX, index, refresh)
    with zipfile.ZipFile(index) as archive, archive.open("list_person_all_extended_utf8.csv") as raw:
        books = list(catalog(csv.DictReader(io.TextIOWrapper(raw, encoding="utf-8-sig"))))
    if not books:
        raise ValueError("目録を読み取れませんでした")
    assets = HERE / "assets"
    assets.mkdir(exist_ok=True)
    shutil.copyfile(HERE / "credits.txt", assets / "credits.txt")
    (assets / "styles.json").write_text(json.dumps(reading_styles(), ensure_ascii=False), encoding="utf-8")
    (assets / "gaiji.json").write_text(json.dumps(gaiji(), ensure_ascii=False), encoding="utf-8")
    bundled = set()
    for _, _, _, _, _, path, _, _, rank in books:
        if 0 <= int(rank) < 5:
            file = cache / Path(path).name
            fetch(ROOT + path, file, refresh)
            bundled.add(file.name)
            shutil.copyfile(file, assets / file.name)
    for old in assets.glob("*.html"):
        if old.name not in bundled:
            old.unlink()
    with (assets / "catalog.tsv").open("w", encoding="utf-8") as out:
        for fields in books:
            out.write("\t".join(re.sub(r"[\r\n\t]", " ", s) for s in fields) + "\n")
    print(f"{len(books):,} 作品、うち {len(bundled)} 作品の本文を同梱")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--refresh", action="store_true", help="保存済みの資料も更新する")
    prepare(parser.parse_args().refresh)
