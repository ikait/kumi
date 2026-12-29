"""SDK の検査に使う EPUB を作る。文章と画像は自作で、外部の書籍は使わない。"""
import struct
import sys
import zipfile
import zlib
from pathlib import Path

CONTAINER = """<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles>
<rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/>
</rootfiles></container>"""

OPF = """<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
<metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
<dc:identifier id="id">urn:uuid:rain</dc:identifier><dc:title>雨の停車場</dc:title>
<dc:creator>山田 灯</dc:creator><dc:language>ja</dc:language>
<meta property="dcterms:modified">2026-12-28T00:00:00Z</meta></metadata>
<manifest>
<item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
<item id="cover" href="text/cover.xhtml" media-type="application/xhtml+xml"/>
<item id="one" href="text/%E4%B8%80.xhtml" media-type="application/xhtml+xml"/>
<item id="two" href="text/two.xhtml" media-type="application/xhtml+xml"/>
<item id="css" href="style/book.css" media-type="text/css"/>
<item id="red" href="image/red.png" media-type="image/png" properties="cover-image"/>
</manifest>
<spine page-progression-direction="rtl"><itemref idref="cover"/><itemref idref="one"/><itemref idref="two"/></spine>
</package>"""

NAV = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="toc"><ol><li><a href="text/%E4%B8%80.xhtml">始発の傘</a></li>
<li><span>第二部</span><ol><li><a href="text/two.xhtml#station">停車場</a></li></ol></li></ol></nav>
</body></html>"""

HEAD = """<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml"><head><title>章</title>
<link rel="stylesheet" type="text/css" href="../style/book.css"/></head><body>"""

COVER = HEAD + """<div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"
viewBox="0 0 40 20"><image width="40" height="20" xlink:href="../image/red.png"/></svg></div></body></html>"""

LINE = "<p>始発の<ruby>汽笛<rt>きてき</rt></ruby>が聞こえるころ、澪は傘を持って駅に着いた。</p>"
ONE = HEAD + "<h1>始発の傘</h1>" + LINE * 6 + "<hr/><p><br/></p>" + LINE * 6 + """
<p>次は<a href="two.xhtml#station">停車場</a>へ。</p></body></html>"""

# 一行が紙面に収まらない表も、本全体のページ番号を作れなくする原因にしない。
TWO = HEAD + LINE * 12 + "<table><tr>" + ("<td>" + "雨の記録。" * 90 + "</td>") * 2 + """</tr></table>
<h2 id="station">停車場</h2><p>雨が止んだ。</p><p><img src="../image/red.png" alt="赤い旗"/></p></body></html>"""

# 要素が深すぎて読めない章、段の間隔が紙面より広くて組めない章、結合がずれて続くため一ページに収まらない表の章。
DEEP = HEAD + "<div>" * 200 + "深い章" + "</div>" * 200 + "</body></html>"
WIDE = HEAD.replace("</head>", "<style>body { column-count: 8; column-gap: 8em }</style></head>") + LINE + "</body></html>"
CHAIN = (HEAD + "<table><tr><td>記録</td><td rowspan='2'>雨量0</td></tr>"
         + "".join(f"<tr><td rowspan='2'>雨量{n}</td></tr>" for n in range(1, 80)) + "</table></body></html>")

CSS = '@charset "UTF-8";\n@import "base.css";\nbody { font-size: 18px }'


def png(width, height, color):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = (b"\0" + bytes(color) * width) * height
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def write(path, vertical, extra=(), chapters=()):
    opf = OPF
    for name, data in chapters:
        item = f'<item id="{name}" href="text/{name}.xhtml" media-type="application/xhtml+xml"/>'
        opf = opf.replace("</manifest>", item + "</manifest>")
        opf = opf.replace('<itemref idref="two"/>', f'<itemref idref="{name}"/><itemref idref="two"/>')
        extra = (*extra, (f"OEBPS/text/{name}.xhtml", data))
    direction = "vertical-rl" if vertical else "horizontal-tb"
    files = [
        ("META-INF/container.xml", CONTAINER), ("OEBPS/book.opf", opf), ("OEBPS/nav.xhtml", NAV),
        ("OEBPS/text/cover.xhtml", COVER), ("OEBPS/text/一.xhtml", ONE), ("OEBPS/text/two.xhtml", TWO),
        ("OEBPS/style/book.css", CSS), ("OEBPS/style/base.css", "html { writing-mode: %s }" % direction),
        ("OEBPS/image/red.png", png(400, 200, (220, 20, 20))), *extra,
    ]
    with zipfile.ZipFile(path, "w") as book:
        book.writestr("mimetype", "application/epub+zip", zipfile.ZIP_STORED)
        for name, data in files:
            book.writestr(name, data, zipfile.ZIP_DEFLATED)


def main():
    folder = Path(sys.argv[1])
    folder.mkdir(parents=True, exist_ok=True)
    write(folder / "vertical.epub", True)
    write(folder / "horizontal.epub", False)
    write(folder / "difficult.epub", True, chapters=[("deep", DEEP), ("wide", WIDE), ("chain", CHAIN)])
    write(folder / "outside.epub", False, [("../outside.txt", "本の外")])
    write(folder / "encrypted.epub", False, [("META-INF/encryption.xml", """<encryption
xmlns="urn:oasis:names:tc:opendocument:xmlns:container" xmlns:e="http://www.w3.org/2001/04/xmlenc#">
<e:EncryptedData><e:EncryptionMethod Algorithm="http://www.w3.org/2001/04/xmlenc#aes256-cbc"/><e:CipherData>
<e:CipherReference URI="OEBPS/text/two.xhtml"/></e:CipherData></e:EncryptedData></encryption>""")])
    (folder / "broken.epub").write_bytes((folder / "vertical.epub").read_bytes()[:-9])


if __name__ == "__main__":
    main()
