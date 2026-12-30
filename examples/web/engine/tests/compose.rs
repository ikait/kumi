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
                    let composed = compose(&options, &faces).unwrap();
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
                        .chars()
                        .filter(|c| !c.is_whitespace() && !"#《》｜-".contains(*c))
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

#[test]
fn unusable_settings_are_explained() {
    let faces = faces();
    for (changes, message) in [
        (json!({ "width": -1 }), "用紙の幅"),
        (json!({ "fontSize": 100 }), "文字の大きさ"),
        (json!({ "marginSide": 80 }), "余白"),
        (
            json!({ "marginBottom": 0, "pageNumbers": true }),
            "ページ番号",
        ),
    ] {
        let options = serde_json::from_value(options("本文", changes)).unwrap();
        let error = compose(&options, &faces).map(|_| ()).unwrap_err();
        assert!(error.contains(message), "{error}");
    }
}

#[test]
fn joined_characters_keep_their_text() {
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical });
        let options =
            serde_json::from_value(options("か\u{3099}き《は\u{309a}》", changes)).unwrap();
        let composed = compose(&options, &faces()).unwrap();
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
    assert_eq!(compose(&options, &faces()).unwrap().pages.len(), 1);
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
    let wide = check(&"W".repeat(200), json!({ "vertical": false }));
    let rare = check("本文\u{1f600}", json!({}));
    assert_eq!(kinds(&rare), ["missing_glyph"]);
    assert!(wide["pages"] == 1, "{wide}");
    let png = engine.png(1, 400).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    assert!(engine.png(2, 400).is_err() && engine.png(0, 400).is_err());
}
