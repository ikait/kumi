"""青空文庫『こころ』のローカル XHTML を、改ページ検証用に章ごとに正規化する。"""

import argparse
from html.parser import HTMLParser
from pathlib import Path
from xml.etree import ElementTree as ET
from xml.sax.saxutils import escape


class Chapters(HTMLParser):
    def __init__(self):
        super().__init__()
        self.chapters = []
        self.active = False
        self.line = []
        self.part = ""
        self.heading = ""

    def flush(self):
        text = "".join(self.line).strip(" \t\r\n")
        self.line.clear()
        if text and self.active:
            self.chapters[-1].append(f"<p>{text}</p>")

    def handle_starttag(self, tag, attrs):
        if tag == "div" and dict(attrs).get("class") == "bibliographical_information":
            self.flush()
            self.active = False
        if tag in ("h3", "h4"):
            self.flush()
            self.active = False
            self.heading = tag
        if not self.active:
            return
        if tag == "br":
            self.flush()
        elif tag in ("ruby", "rb", "rt", "rp"):
            self.line.append(f"<{tag}>")
        elif tag == "img":
            # 外字画像の代わりに、底本が提供する説明を残す。
            self.line.append(escape(dict(attrs).get("alt") or "〓"))

    def handle_endtag(self, tag):
        if tag == self.heading:
            text = "".join(self.line).strip()
            self.line.clear()
            self.heading = ""
            if tag == "h3":
                self.part = text
            else:
                self.chapters.append([f"<h1>{self.part}　{text}</h1>"])
                self.active = True
        elif self.active and tag in ("ruby", "rb", "rt", "rp"):
            self.line.append(f"</{tag}>")

    def handle_data(self, data):
        if self.active or self.heading:
            self.line.append(escape(data.strip("\r\n")))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    book = Chapters()
    book.feed(args.input.read_text(encoding="cp932"))
    book.close()
    book.flush()
    if len(book.chapters) != 110 or any(len(chapter) < 2 for chapter in book.chapters):
        parser.error("章の構成が変わっています。入力と見出しを確認してください")
    args.output.mkdir(parents=True, exist_ok=True)
    for index, chapter in enumerate(book.chapters, 1):
        source = "<html><body>" + "\n".join(chapter) + "</body></html>"
        ET.fromstring(source)
        (args.output / f"{index:03}.xhtml").write_text(source, encoding="utf-8")
    print(f"{len(book.chapters)} chapters")
