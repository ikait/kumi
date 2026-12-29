import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from prepare import ROOT, catalog, reading_styles


class CatalogTest(unittest.TestCase):
    work = {
        "作品ID": "001234", "作品名": "夜の森", "副題": "第一夜", "ソート用読み": "よるのもり",
        "作品名読み": "ヨルノモリ", "副題読み": "だいいちや", "文字遣い種別": "新字新仮名",
        "姓": "山田", "名": "空", "姓読み": "やまだ", "名読み": "そら", "役割フラグ": "著者",
        "作品著作権フラグ": "なし", "XHTML/HTMLファイルURL": ROOT + "cards/000123/files/1234_123.html",
        "XHTML/HTMLファイル符号化方式": "ShiftJIS", "XHTML/HTMLファイル最終更新日": "2020-01-01",
    }

    def test_shared_style_choices(self):
        styles = reading_styles()
        fields = {f["id"]: f for f in styles["fields"]}
        self.assertEqual(len(fields), len(styles["fields"]))
        self.assertEqual({f["group"] for f in fields.values()}, {"文字", "段落", "組版"})
        self.assertFalse({"panes", "copies", "speed"}.intersection(fields))
        for key in ("--pine-first-bracket", "--pine-wrap-bracket"):
            self.assertIn("flush", fields[key]["choices"])
        for preset in styles["presets"]:
            for key, value in preset["values"].items():
                self.assertIn(value, fields[key]["choices"])

    def test_one_item_per_id_with_contributors_and_readings(self):
        translator = dict(self.work, 姓="青木", 姓読み="あおき", 役割フラグ="翻訳者")
        book, = catalog([translator, self.work, self.work])
        self.assertEqual(book[:3], ("1234", "夜の森　第一夜", "山田空・青木空（翻訳者）"))
        for term in ("よるのもり", "だいいちや", "あおき", "やまだそら"):
            self.assertIn(term, book[4])

    def test_only_official_public_domain_html(self):
        rows = [dict(self.work, 作品著作権フラグ="あり")]
        for url in ("", "https://other.example/work.html", ROOT + "cards/12/files/../1.html"):
            rows.append({**self.work, "XHTML/HTMLファイルURL": url})
        self.assertEqual(list(catalog(rows)), [])
