//! 実際の書体で組み、文字の欠けや紙面からのはみ出しがないことを確かめる。
//! 書体は scripts/build-web-demo.sh が .tmp/web-fonts に取得する。
use pine_web_engine::{
    compose::compose,
    text::{Face, Faces},
    Engine,
};
use serde_json::{json, Value};
use std::path::Path;

const FONTS: [&str; 4] = [
    "NotoSerifJP-Regular",
    "NotoSerifJP-Bold",
    "NotoSansJP-Regular",
    "NotoSansJP-Bold",
];
const BOOKLET: &str = include_str!("../../site/samples/booklet.txt");
const REPORT: &str = include_str!("../../site/samples/report.txt");

fn font(name: &str) -> Vec<u8> {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.tmp/web-fonts");
    std::fs::read(folder.join(format!("{name}.otf")))
        .expect("先に scripts/build-web-demo.sh を実行して書体を取得してください")
}

fn faces() -> Faces {
    Faces(FONTS.map(|name| Face::new(font(name))))
}

fn options(text: &str, changes: Value) -> Value {
    let mut options = json!({
        "text": text, "vertical": true, "width": 148, "height": 210,
        "marginTop": 20, "marginBottom": 20, "marginSide": 18,
        "fontSize": 10, "lineHeight": 1.75, "columns": 1,
        "sans": false, "sansHeadings": false, "justify": true, "indent": true,
        "proportional": false, "hanging": false, "pageNumbers": false,
    });
    for (key, value) in changes.as_object().unwrap() {
        options[key] = value.clone();
    }
    options
}

#[test]
fn every_character_stays_inside_the_sheet() {
    let faces = faces();
    for text in [BOOKLET, REPORT] {
        for vertical in [true, false] {
            for columns in [1, 2, 3] {
                for proportional in [true, false] {
                    let changes = json!({ "vertical": vertical, "columns": columns, "proportional": proportional });
                    let options = serde_json::from_value(options(text, changes)).unwrap();
                    let composed = compose(&options, &faces, &Default::default()).unwrap();
                    let case = format!("縦 {vertical} 段 {columns} 詰め {proportional}");
                    assert!(composed.missing.is_empty(), "{case}");
                    let mut found: Vec<char> = vec![];
                    for page in &composed.pages {
                        for glyph in &page.glyphs {
                            let size = glyph.size;
                            assert!(
                                glyph.x > -size && glyph.x < composed.width + size,
                                "{case} {glyph:?}"
                            );
                            assert!(
                                glyph.y > 0. && glyph.y < composed.height + size,
                                "{case} {glyph:?}"
                            );
                            found.extend(glyph.text.chars());
                        }
                    }
                    // 記法の記号と空白を除いた文字の数を、過不足なく比べる。
                    let count = |c: char, all: &[char]| all.iter().filter(|x| **x == c).count();
                    let source: Vec<char> = text
                        .replace("--:", "")
                        .chars()
                        .filter(|c| !c.is_whitespace() && !"#《》｜-|*".contains(*c))
                        .collect();
                    for c in source.iter().copied() {
                        assert_eq!(count(c, &source), count(c, &found), "{case}: {c}");
                    }
                }
            }
        }
    }
}

#[test]
fn pdf_has_the_composed_pages() {
    let mut engine = Engine::default();
    assert!(engine.pdf().is_err());
    for (slot, name) in FONTS.iter().enumerate() {
        engine.add_font(slot, font(name)).unwrap();
    }
    let long = "吾輩は猫である。名前はまだ無い。\n".repeat(300);
    let result = engine
        .compose(&options(&long, json!({ "pageNumbers": true })).to_string())
        .unwrap();
    let pages = serde_json::from_str::<Value>(&result).unwrap()["pages"]
        .as_array()
        .unwrap()
        .len();
    assert!(pages > 3);
    let pdf = engine.pdf().unwrap();
    assert!(pdf.starts_with(b"%PDF-"));
    let count = format!("/Count {pages}");
    assert!(pdf
        .windows(count.len())
        .any(|part| part == count.as_bytes()));
}

/// 番号、入れ子、太字、色の位置を、字形から確かめる。
#[test]
fn lists_and_styles_are_placed() {
    let text = "段落の文。\n1. 甲《こう》の**太字**\n  - 乙\n1. [赤]{赤}丙\n《《点》》";
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical, "headingColor": "青" });
        let options = serde_json::from_value(options(text, changes)).unwrap();
        let composed = compose(&options, &faces(), &Default::default()).unwrap();
        let glyphs = &composed.pages[0].glyphs;
        let find = |text: &str| {
            let found = glyphs.iter().find(|glyph| glyph.text == text);
            found.unwrap_or_else(|| panic!("{text}"))
        };
        let along = |text: &str| if vertical { find(text).y } else { find(text).x };
        let across = |text: &str| if vertical { find(text).x } else { find(text).y };
        // 項目の文章は、深さに応じて下がる。
        assert!(along("段") < along("甲") && along("甲") < along("乙"));
        assert!((along("甲") - along("赤")).abs() < 0.01);
        for (mark, item) in [("1", "甲"), ("2", "赤")] {
            assert!(along(mark) < along(item));
            assert!((across(mark) - across(item)).abs() < 10. * 0.6, "{mark}");
        }
        assert_eq!((find("太").face, find("甲").face), (1, 0));
        assert_eq!((find("赤").color, find("丙").color), ([192, 0, 0], [0; 3]));
        // 傍点は「点」だけに付く。
        let dots = glyphs.iter().filter(|glyph| glyph.text.is_empty()).count();
        assert_eq!(dots, 1);
    }
}

#[test]
fn unusable_settings_are_explained() {
    let faces = faces();
    for (changes, message) in [
        (json!({ "width": -1 }), "用紙の幅"),
        (json!({ "fontSize": 100 }), "文字の大きさ"),
        (json!({ "marginSide": 80 }), "余白"),
        (json!({ "headingColor": "#12" }), "見出しの色"),
        (
            json!({ "marginBottom": 0, "pageNumbers": true }),
            "ページ番号",
        ),
    ] {
        let options = serde_json::from_value(options("本文", changes)).unwrap();
        let error = compose(&options, &faces, &Default::default())
            .map(|_| ())
            .unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn joined_characters_keep_their_text() {
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical });
        let options =
            serde_json::from_value(options("か\u{3099}き《は\u{309a}》", changes)).unwrap();
        let composed = compose(&options, &faces(), &Default::default()).unwrap();
        let text: String = composed.pages[0]
            .glyphs
            .iter()
            .map(|glyph| glyph.text.as_str())
            .collect();
        assert!(text.contains("か\u{3099}") && text.contains('き'), "{text}");
    }
}

#[test]
fn empty_text_makes_a_blank_page() {
    let options = serde_json::from_value(options(" \n\n", json!({}))).unwrap();
    assert_eq!(
        compose(&options, &faces(), &Default::default())
            .unwrap()
            .pages
            .len(),
        1
    );
}

#[cfg(feature = "agent")]
#[test]
fn agent_can_check_and_see_pages() {
    let mut engine = Engine::default();
    for (slot, name) in FONTS.iter().enumerate() {
        engine.add_font(slot, font(name)).unwrap();
    }
    let mut check = |text: &str, changes: Value| -> Value {
        engine.compose(&options(text, changes).to_string()).unwrap();
        serde_json::from_str(&engine.check().unwrap()).unwrap()
    };
    let kinds = |result: &Value| -> Vec<String> {
        let issues = result["issues"].as_array().unwrap();
        issues
            .iter()
            .map(|issue| issue["kind"].as_str().unwrap().into())
            .collect()
    };
    for text in [BOOKLET, REPORT] {
        for vertical in [true, false] {
            let result = check(text, json!({ "vertical": vertical }));
            let found = kinds(&result);
            assert!(
                found.iter().all(|kind| kind == "short_last_page"),
                "{found:?}"
            );
        }
    }
    // 段の終わりの太字を、離れた見出しと取り違えない。
    let bold = check(&"**太字の段落**\n".repeat(200), json!({}));
    assert!(!kinds(&bold).contains(&"stranded_heading".into()), "{bold}");
    let columns = format!("|{}\n", " 項目の名前 |".repeat(12));
    let narrow = check(&columns, json!({ "vertical": false }));
    assert_eq!(kinds(&narrow), ["narrow_table"]);
    let wide = check(&"W".repeat(200), json!({ "vertical": false }));
    let rare = check("本文\u{1f600}", json!({}));
    assert_eq!(kinds(&rare), ["missing_glyph"]);
    assert!(wide["pages"] == 1, "{wide}");
    let png = engine.png(1, 400).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert!(engine.png(2, 400).is_err() && engine.png(0, 400).is_err());
}

fn pages(text: &str, changes: Value) -> Result<Vec<String>, String> {
    let options = serde_json::from_value(options(text, changes)).unwrap();
    let composed = compose(&options, &faces(), &Default::default())?;
    for glyph in composed.pages.iter().flat_map(|page| &page.glyphs) {
        let inside = (-1. ..=composed.width + 1.).contains(&glyph.x)
            && (0. ..=composed.height + 1.).contains(&glyph.y);
        assert!(inside, "{glyph:?}");
    }
    let text = |page: &pine_web_engine::compose::Page| {
        page.glyphs
            .iter()
            .map(|glyph| glyph.text.as_str())
            .collect()
    };
    Ok(composed.pages.iter().map(text).collect())
}

#[test]
fn tables_keep_every_cell_and_repeat_the_heading_row() {
    let rows: String = (0..80)
        .map(|i| format!("| 品{i:03} | 値{i:03} |\n"))
        .collect();
    let text = format!("前の文。\n| 項目 | 内容 |\n|---|--:|\n{rows}後の文。");
    for vertical in [true, false] {
        for columns in [1, 2] {
            // 縦書きでは半角の数字の並びを変えず、一字ずつ調べられるようにする。
            let changes = json!({ "vertical": vertical, "columns": columns });
            let pages = pages(&text, changes).unwrap();
            assert!(pages.len() > 1);
            let all = pages.concat();
            for i in 0..80 {
                assert_eq!(all.matches(&format!("品{i:03}")).count(), 1, "{i}");
                assert_eq!(all.matches(&format!("値{i:03}")).count(), 1, "{i}");
            }
            for page in pages.iter().filter(|page| page.contains('品')) {
                assert!(page.contains("項目"), "{page}");
            }
        }
    }
}

#[test]
fn a_small_table_stays_on_one_page() {
    for lines in 0..40 {
        let text = "文。\n".repeat(lines)
            + "| 項目 | 数 |\n|---|--:|\n| 甲 | 一 |\n| 乙 | 二 |\n| 丙 | 三 |";
        for vertical in [true, false] {
            let pages = pages(&text, json!({ "vertical": vertical })).unwrap();
            let table = |page: &&String| page.contains(['甲', '乙', '丙']);
            assert_eq!(pages.iter().filter(table).count(), 1, "{lines}");
        }
    }
}

#[test]
fn tables_that_do_not_fit_are_explained() {
    let wide = format!("|{}\n", " あ |".repeat(60));
    let tall = format!("| {} | あ |\n", "長い文章。".repeat(1500));
    for text in [wide, tall] {
        let error = pages(&text, json!({})).unwrap_err();
        assert!(error.contains('表'), "{error}");
    }
}

/// 一色の PNG。圧縮しない形で書く。
#[cfg(feature = "agent")]
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut image = tiny_skia::Pixmap::new(width, height).unwrap();
    image.fill(tiny_skia::Color::from_rgba8(200, 30, 30, 255));
    image.encode_png().unwrap()
}

#[test]
#[cfg(feature = "agent")]
fn images_are_placed_inside_the_text_area() {
    let mut engine = Engine::default();
    for (slot, name) in FONTS.iter().enumerate() {
        engine.add_font(slot, font(name)).unwrap();
    }
    engine.add_image("a", png(600, 300)).unwrap();
    engine.add_image("b", png(300, 600)).unwrap();
    assert!(engine.add_image("c", b"GIF89a".to_vec()).is_err());
    let text =
        "文章。\n![説明《せつめい》](横.png){width=50%}\n![](横.png) ![](縦.png)\n![](ない.png)";
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical, "images": { "横.png": "a", "縦.png": "b" } });
        let result = engine.compose(&options(text, changes).to_string()).unwrap();
        let result: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(result["missingImages"], json!(["ない.png"]));
        let points = 72. / 25.4;
        let mut rects = vec![];
        for page in result["pages"].as_array().unwrap() {
            for image in page["images"].as_array().unwrap() {
                let [x, y, w, h] = [0, 1, 2, 3].map(|i| image[1][i].as_f64().unwrap());
                assert!(x >= 18. * points - 0.5 && x + w <= 130. * points + 0.5);
                assert!(y >= 20. * points - 0.5 && y + h <= 190. * points + 0.5);
                let ratio = if image[0] == "a" { 2. } else { 0.5 };
                assert!((w / h - ratio).abs() < 0.01, "{w} {h}");
                rects.push([x, y, w, h]);
            }
        }
        assert_eq!(rects.len(), 3);
        assert!((rects[0][2] - 56. * points).abs() < 1., "{rects:?}");
        // 一行に並べた画像は、高さをそろえる。縦書きでは上下に並ぶので、幅をそろえる。
        let across = if vertical { 2 } else { 3 };
        assert!(
            (rects[1][across] - rects[2][across]).abs() < 0.5,
            "{rects:?}"
        );
        assert!(engine
            .pdf()
            .unwrap()
            .windows(8)
            .any(|part| part == b"/Subtype"));
    }
}
