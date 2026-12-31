"""検査に使う小さな書体を作る。英数字の代わりに四角を描く、太さを変えられる欧文の書体。

pip install fonttools
python3 make.py
"""
import string
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib.tables.TupleVariation import TupleVariation

letters = string.ascii_letters + string.digits
names = [".notdef", "space", *(f"g{ord(c):04x}" for c in letters)]


def box(width):
    pen = TTGlyphPen(None)
    pen.moveTo((50, 0))
    pen.lineTo((50, 700))
    pen.lineTo((width - 50, 700))
    pen.lineTo((width - 50, 0))
    pen.closePath()
    return pen.glyph()


font = FontBuilder(1000, isTTF=True)
font.setupGlyphOrder(names)
font.setupCharacterMap({32: "space", **{ord(c): f"g{ord(c):04x}" for c in letters}})
glyphs = {name: box(500) for name in names}
glyphs["space"] = TTGlyphPen(None).glyph()
font.setupGlyf(glyphs)
font.setupHorizontalMetrics({name: (500, 0 if name == "space" else 50) for name in names})
font.setupHorizontalHeader(ascent=880, descent=-120)
font.setupNameTable({"familyName": {"en": "Kumi Test", "ja": "組みの検査"}, "styleName": "Regular", "psName": "KumiTest-Regular"})
font.setupFvar([("wght", 400, 400, 700, "Weight")], [])
# 太さ 700 では、右の辺と送りを 200 だけ広げる。
wider = [(0, 0), (0, 0), (200, 0), (200, 0), (0, 0), (200, 0), (0, 0), (0, 0)]
font.setupGvar({
    name: [TupleVariation({"wght": (0, 1, 1)}, wider if name != "space" else wider[4:])] for name in names
})
font.setupOS2(sTypoAscender=880, sTypoDescender=-120, fsType=0, usWeightClass=400)
font.setupPost()
font.font["head"].created = font.font["head"].modified = 0
font.font.recalcTimestamp = False
font.save(Path(__file__).with_name("KumiTest.ttf"))
