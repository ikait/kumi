//! 実際の書体で組み、文字の欠けや紙面からのはみ出しがないことを確かめる。
//! 書体は scripts/build-web-demo.sh が .tmp/web-fonts に取得する。
use kumi_web_engine::{
    compose::{compose, Placed as Glyph, Shape, Step},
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
    let mut faces = Faces::default();
    for (slot, name) in FONTS.iter().enumerate() {
        faces.0[slot] = Face::new(font(name), 0, None);
    }
    faces
}

fn options(text: &str, changes: Value) -> Value {
    let mut options = json!({
        "text": text, "vertical": true, "width": 148, "height": 210,
        "marginTop": 20, "marginBottom": 20, "marginSide": 18,
        "fontSize": 10, "lineHeight": 1.75, "columns": 1,
        "sans": false, "justify": true, "indent": true,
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
    // グラフの文字は、別の検査で確かめる。
    let start = REPORT.find("[横棒グラフ]").unwrap();
    let end = start + REPORT[start..].find("\n\n").unwrap();
    let report = format!("{}{}", &REPORT[..start], &REPORT[end..]);
    for text in [BOOKLET, &report] {
        // 囲みの置き方の記述は、紙面に出ない。
        let mark = text.find("{x=").unwrap();
        let place = &text[mark..=mark + text[mark..].find('}').unwrap()];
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
                        .replace(place, "")
                        .replace("[囲み]", "")
                        .replace("[囲み終わり]", "")
                        .chars()
                        .filter(|c| !c.is_whitespace() && !"#《》｜-|*".contains(*c))
                        .collect();
                    // 段をまたぐ表では、見出しの行だけを繰り返す。
                    let header = "方法画面での読みやすさ印刷の体裁準備にかかる期間";
                    let header: Vec<char> = header.chars().collect();
                    let more = |c| count(c, &found) as isize - count(c, &source) as isize;
                    let repeats = more('準');
                    for c in source.iter().copied() {
                        let expected = repeats * count(c, &header) as isize;
                        assert_eq!(more(c), expected, "{case}: {c}");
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
        engine.add_font(slot, font(name), 0, None).unwrap();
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
        (json!({ "marginTop": 1, "runningHead": "title" }), "柱"),
        (json!({ "gutter": 60 }), "とじしろ"),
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
        engine.add_font(slot, font(name), 0, None).unwrap();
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
    let text = |page: &kumi_web_engine::compose::Page| {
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

/// 表の縦の境と、線の始まりと終わり（表の幅に対する割合）を調べる。横書きだけに使う。
fn edges(text: &str, changes: Value) -> (Vec<f32>, f32) {
    let mut changes = changes;
    changes["vertical"] = json!(false);
    changes["spots"] = json!(true);
    let composed = pages_with(text, changes);
    let table = &composed.pages[0].tables[0];
    let share = |edge: &f32| (edge / table.full * 100.).round();
    (table.edges.iter().map(share).collect(), table.full)
}

#[test]
fn columns_take_the_written_widths() {
    let table = |rule: &str| format!("| 項目 | 内容 | 数 |\n|{rule}|\n| あ | い | う |");
    let shares = |rule: &str| edges(&table(rule), json!({})).0;
    assert_eq!(shares("--- 20%|--- 50%|--: 30%"), [0., 20., 70., 100.]);
    // 合計が 100% に満たなければ、表も狭くする。
    assert_eq!(shares("--- 10%|--- 20%|--- 20%"), [0., 10., 30., 50.]);
    // 指定がない列は、残りを分ける。
    let found = shares("---|---|--- 40%");
    assert_eq!((found[2], found[3]), (60., 100.));
    // 大きすぎる指定は縮め、ほかの列の場所を残す。
    let found = shares("--- 90%|--- 90%|---");
    assert!(found[3] == 100. && found[2] > 90. && found[1] == found[2] / 2.);
    let narrow = |rule: &str| {
        let text = format!("|項目|内容|\n|{rule}|\n|international|い|");
        pages_with(&text, json!({ "vertical": false })).pages[0].narrow_table
    };
    assert!(narrow("--- 10%|---") && !narrow("---|---"));
}

#[test]
fn joined_cells_share_their_place() {
    let text = "|年度|来館者|<|\n|^|本館|分館|\n|---|--:|--:|\n|甲|1|2|\n|^|3|4|\n|乙|<|5|";
    for vertical in [false, true] {
        for filled in [false, true] {
            let composed = pages_with(
                text,
                json!({ "vertical": vertical, "spots": true, "filledHeader": filled }),
            );
            let page = &composed.pages[0];
            assert!(!page.broken_table);
            // 行の向きと、行の進む向きの位置。
            let at = |text: &str| {
                let glyph = page.glyphs.iter().find(|glyph| glyph.text == text).unwrap();
                match vertical {
                    true => (glyph.y, -glyph.x),
                    false => (glyph.x, glyph.y),
                }
            };
            let table = &page.tables[0];
            let begin = if vertical {
                table.rect[1]
            } else {
                table.rect[0]
            };
            // まとめた見出しは二つの列の中央に、行をまたぐ見出しは二つの行の中央に置く。
            let middle = begin + (table.edges[1] + table.edges[3]) / 2.;
            assert!((at("館").0 - middle).abs() < 25., "{:?} {middle}", at("館"));
            assert!(at("来").1 < at("年").1 && at("年").1 < at("本").1);
            assert!((at("甲").1 - at("1").1).abs() < 6. && at("甲").1 < at("3").1);
            // 行の間の線は、つながったセルの中に引かない。
            let length = |rect: &[f32; 4]| if vertical { rect[3] } else { rect[2] };
            let whole = length(&table.rect);
            let thin = page
                .rules
                .iter()
                .filter(|(rect, _)| rect[2].min(rect[3]) < 1.);
            let short = thin.filter(|(rect, _)| length(rect) < whole - 1.).count();
            assert_eq!(short, 2);
        }
    }
    let broken = pages_with("|A|B|\n|---|---|\n|^|C|", json!({}));
    assert!(broken.pages[0].broken_table);
}

/// 長く続く結合は途中で分け、次のページにも同じ文章を置く。
#[test]
fn long_joined_cells_continue_on_the_next_page() {
    let rows = |name: &str, count: usize| -> String {
        let row = |i: usize| format!("|{}|値{i:03}|\n", if i == 0 { name } else { "^" });
        (0..count).map(row).collect()
    };
    for vertical in [true, false] {
        let text = format!(
            "|区分|内容|\n|---|---|\n{}{}",
            rows("甲の組", 70),
            rows("乙の組", 3)
        );
        let pages = pages(&text, json!({ "vertical": vertical })).unwrap();
        assert!(pages.len() > 1);
        for page in &pages {
            assert_eq!(page.matches("区分").count(), 1);
        }
        for page in &pages[..pages.len() - 1] {
            assert_eq!(page.matches("甲の組").count(), 1, "{page}");
        }
        let all = pages.concat();
        assert_eq!(
            (all.matches("値").count(), all.matches("乙の組").count()),
            (73, 1)
        );
    }
    // 早く分けると残りが一ページに収まらない表では、どのまとまりも収まる位置で分ける。
    let text = rows(&"長".repeat(1400), 39);
    let look = json!({ "vertical": false, "width": 297., "height": 210. });
    let joined = pages(&text, look).unwrap();
    assert_eq!(joined.len(), 2);
    for page in &joined {
        assert_eq!(page.matches('長').count(), 1400);
    }
    // 短い結合は、ページの境目で分けない。
    for lines in 0..12 {
        let text = "文。\n".repeat(lines * 2) + &rows("短い組", 4).repeat(12);
        let pages = pages(&text, json!({ "vertical": false })).unwrap();
        let all = pages.concat();
        assert_eq!(all.matches("短い組").count(), 12);
        for page in &pages {
            assert_eq!(page.matches("値").count() % 4, 0);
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
        engine.add_font(slot, font(name), 0, None).unwrap();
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

fn pages_with(text: &str, changes: Value) -> kumi_web_engine::compose::Composed {
    let options = serde_json::from_value(options(text, changes)).unwrap();
    compose(&options, &faces(), &Default::default()).unwrap()
}

/// 目次の番号と行き先が、見出しのあるページと一致する。
#[test]
fn contents_point_to_the_headings() {
    let text: String = "# 題名\n".to_owned()
        + &(1..=130)
            .map(|n| format!("## 章{n}\n本文。\n### 節{n}\n本文。\n#### 四\n"))
            .collect::<String>();
    for vertical in [true, false] {
        for facing in [true, false] {
            let composed = pages_with(
                &text,
                json!({ "vertical": vertical, "cover": true, "contents": true,
                    "chapterBreaks": true, "facing": facing, "gutter": 5 }),
            );
            assert_eq!(composed.title.as_deref(), Some("題名"));
            assert_eq!(composed.headings.len(), 260);
            let front = if facing { 2 } else { 1 };
            assert!(composed.pages[..front]
                .iter()
                .all(|page| page.number.is_none()));
            let mut seen = 0;
            for page in &composed.pages {
                for (rect, heading) in &page.links {
                    assert_eq!(*heading, seen);
                    seen += 1;
                    assert!(rect[0] > 0. && rect[0] + rect[2] < composed.width);
                    assert!(rect[1] > 0. && rect[1] + rect[3] < composed.height);
                    let target = &composed.headings[*heading];
                    let number = composed.pages[target.page].number.unwrap();
                    let inside = |x: f32, y: f32| {
                        x > rect[0] - 1.
                            && x < rect[0] + rect[2] + 1.
                            && y > rect[1]
                            && y < rect[1] + rect[3] + 1.
                    };
                    let row: String = page
                        .glyphs
                        .iter()
                        .filter(|glyph| inside(glyph.x, glyph.y))
                        .map(|glyph| glyph.text.as_str())
                        .collect();
                    assert_eq!(row, format!("{}{number}", target.text));
                    let found: String = composed.pages[target.page]
                        .glyphs
                        .iter()
                        .map(|glyph| glyph.text.as_str())
                        .collect();
                    assert!(found.contains(&target.text), "{}", target.text);
                }
            }
            assert_eq!(seen, 260);
        }
    }
}

/// 見開きでは、とじしろを内側に、柱とページ番号を外側に置く。
#[test]
fn facing_pages_mirror_the_margins() {
    let text = "# 一章\n".to_owned() + &"本文。\n".repeat(200) + "===\n## 節\n後";
    for vertical in [true, false] {
        let composed = pages_with(
            &text,
            json!({ "vertical": vertical, "facing": true, "gutter": 10, "title": "本の名前",
                "runningHead": "both", "pageNumbers": true }),
        );
        let middle = composed.width / 2.;
        for (index, page) in composed.pages.iter().enumerate().skip(1) {
            let number = index + 1;
            assert_eq!(page.number, Some(number));
            let right = vertical == (number % 2 == 0);
            let heads: Vec<_> = page.glyphs.iter().filter(|glyph| glyph.y < 40.).collect();
            let head: String = heads.iter().map(|glyph| glyph.text.as_str()).collect();
            assert_eq!(head, if right { "一章" } else { "本の名前" });
            assert!(heads.iter().all(|glyph| (glyph.x > middle) == right));
            let digits = page.glyphs.last().unwrap();
            assert!(digits.y > composed.height - 40. && (digits.x > middle) == right);
        }
        // 最後のページは、改ページの後の二行だけになる。
        assert!(composed.pages.last().unwrap().fill < 0.3);
    }
    // 長い柱は、左右が重ならないように縮める。
    let long = "とても長い題名".repeat(20);
    let composed = pages_with(
        &format!("# 章{long}\n{}", "本文。\n".repeat(200)),
        json!({ "runningHead": "both", "title": long }),
    );
    let heads: String = composed.pages[1]
        .glyphs
        .iter()
        .filter(|glyph| glyph.y < 40.)
        .map(|glyph| glyph.text.as_str())
        .collect();
    assert_eq!(heads.matches('…').count(), 2);
}

#[test]
fn covers_fit_the_sheet() {
    for vertical in [true, false] {
        for title in [
            "短い題",
            "二行に\n分けた題名",
            &"とても長い題名の資料".repeat(12),
            "",
        ] {
            let composed = pages_with(
                "本文",
                json!({ "vertical": vertical, "cover": true, "contents": true, "title": title,
                    "subtitle": "副題《ふくだい》", "author": "作成者", "date": "2026年12月" }),
            );
            assert_eq!(composed.pages.len(), 2);
            assert!(composed.empty_contents);
            assert_eq!(composed.untitled_cover, title.is_empty());
            let page = &composed.pages[0];
            let text: String = page
                .glyphs
                .iter()
                .map(|glyph| glyph.text.as_str())
                .collect();
            assert!(text.starts_with(&title.replace('\n', "")), "{text}");
            assert!(text.contains("作成者") && text.contains("副題"));
            for glyph in &page.glyphs {
                assert!(glyph.x > 40. && glyph.x < composed.width - 40., "{glyph:?}");
                assert!(
                    glyph.y > 50. && glyph.y < composed.height - 50.,
                    "{glyph:?}"
                );
            }
        }
    }
}

#[test]
fn pdf_has_bookmarks_and_links() {
    let mut engine = Engine::default();
    for (slot, name) in FONTS.iter().enumerate() {
        engine.add_font(slot, font(name), 0, None).unwrap();
    }
    let changes = json!({ "cover": true, "contents": true });
    let result = engine.compose(&options(REPORT, changes).to_string());
    let result: Value = serde_json::from_str(&result.unwrap()).unwrap();
    assert!(!result["pages"][1]["links"].as_array().unwrap().is_empty());
    let pdf = engine.pdf().unwrap();
    let has = |mark: &[u8]| pdf.windows(mark.len()).any(|part| part == mark);
    for mark in [&b"/Outlines"[..], b"/PageLabels", b"/Link"] {
        assert!(has(mark), "{}", String::from_utf8_lossy(mark));
    }
}

/// 柱の章は、ページの最初の行が属する章にする。
#[test]
fn running_heads_follow_the_first_line() {
    let lines = |count: usize| "本文。\n".repeat(count);
    let text = format!("# 甲\n{}# 乙\n{}", lines(40), lines(40));
    let composed = pages_with(
        &text,
        json!({ "vertical": false, "runningHead": "chapter", "title": "題" }),
    );
    let page = composed.headings[1].page;
    assert!(page > 0 && !composed.headings[1].leads && composed.pages.len() > page + 1);
    let head = |index: usize| -> String {
        let glyphs = composed.pages[index].glyphs.iter();
        let heads = glyphs.filter(|glyph| glyph.y < 40.);
        heads.map(|glyph| glyph.text.as_str()).collect()
    };
    assert_eq!([head(0), head(page), head(page + 1)], ["", "甲", "乙"]);
}

/// 小さな紙面でも、目次と表紙を紙面の外に描かない。
#[test]
fn front_matter_never_leaves_a_small_sheet() {
    let long = "長い見出し".repeat(12);
    for vertical in [true, false] {
        for size in [50, 70, 148] {
            for font in [8, 20, 30] {
                for (heading, author) in [("章", "作成者"), (&long, "作成者"), ("章", &long)]
                {
                    let changes = json!({ "vertical": vertical, "contents": true, "cover": true,
                        "width": if vertical { size } else { 148 },
                        "height": if vertical { 148 } else { size },
                        "marginTop": 0, "marginBottom": 0, "marginSide": 0,
                        "fontSize": font, "lineHeight": 1.5, "title": heading,
                        "subtitle": heading, "author": author, "date": "日付" });
                    let options =
                        serde_json::from_value(options(&format!("## {heading}\n本文"), changes))
                            .unwrap();
                    // 収まらないときは、理由を示す。
                    let composed = match compose(&options, &faces(), &Default::default()) {
                        Ok(composed) => composed,
                        Err(error) => {
                            assert!(error.contains("収まりません"), "{error}");
                            continue;
                        }
                    };
                    for glyph in composed.pages.iter().flat_map(|page| &page.glyphs) {
                        let inside = |at: f32, end: f32| at > -1. && at < end + 1.;
                        assert!(
                            inside(glyph.x, composed.width) && inside(glyph.y, composed.height),
                            "{vertical} {size} {font} {glyph:?}"
                        );
                    }
                }
            }
        }
    }
}

/// 紙面の文字の場所から、原稿の同じ文字を引ける。
#[test]
fn spots_lead_back_to_the_manuscript() {
    let marked =
        "# A&B《》の<題>\r\n前**太&字**と[赤い<A>]{赤}12月、漢字《かんじ》と｜ＡＢ《えー》。\n\n\
        - 一つ&目\n  1. 二つ<目>\n|見出し|a\\|b| |\n|---|--:|---|\n|**太**&| 12 |\n\
        ![説明の&漢字《かんじ》](a.png)\n===\n### 終わり😀か\u{3099}\n　字下げ";
    for text in [BOOKLET, REPORT, marked] {
        for vertical in [true, false] {
            for (columns, indent) in [(1, true), (2, false)] {
                let changes = json!({ "vertical": vertical, "columns": columns, "indent": indent,
                    "spots": true, "contents": true, "runningHead": "both" });
                let composed = pages_with(text, changes);
                let mut found = vec![];
                for page in &composed.pages {
                    for spot in &page.spots {
                        let source = &text[spot.start as usize..spot.end as usize];
                        let [x, y, width, height] = spot.rect;
                        assert!(x > 0. && x + width < composed.width + 10., "{spot:?}");
                        assert!(y > 0. && y + height < composed.height + 10., "{spot:?}");
                        if source.is_empty() {
                            continue;
                        }
                        let shown = source.replace("\\|", "|");
                        let near = |glyph: &&Glyph| {
                            (glyph.x - x - width / 2.).abs() < width.max(height) * 1.5
                                && (glyph.y - y - height / 2.).abs() < width.max(height) * 1.5
                                && glyph.text == shown
                        };
                        assert!(
                            page.glyphs.iter().any(|glyph| near(&glyph)),
                            "{source} {spot:?}"
                        );
                        found.push((spot.start, shown));
                    }
                }
                if text == marked {
                    // 縦中横は、行のほかの文字より後に出る。
                    found.sort();
                    let found: String = found.into_iter().map(|spot| spot.1).collect();
                    let expected = "A&Bの<題>前太&字と赤い<A>12月、漢字とＡＢ。一つ&目二つ<目>見出しa|b太&12説明の&漢字終わり😀か\u{3099}字下げ";
                    // 字下げしない設定では、原稿の空白も文字として残る。
                    let found = found.replace('　', "").replace("《》", "");
                    assert_eq!(found, expected.replace("《》", ""));
                }
            }
        }
    }
}

/// ページごとに繰り返す表の見出しからも、原稿の位置を引ける。
#[test]
fn repeated_headers_keep_their_spots() {
    let text = format!("|A&B|漢字《かんじ》|\n|---|---|\n{}", "|a|b|\n".repeat(120));
    let composed = pages_with(&text, json!({ "vertical": false, "spots": true }));
    assert!(composed.pages.len() > 1);
    for page in &composed.pages {
        let starts: Vec<_> = page.spots.iter().map(|spot| spot.start).collect();
        assert_eq!(starts[..5], [1, 2, 3, 5, 8]);
    }
}

/// カーソルのある行は、書きかけでも一行分の場所を取る。
#[test]
fn unfinished_lines_hold_the_caret() {
    let count = |text: &str, caret: usize| {
        let composed = pages_with(text, json!({ "spots": true, "caret": caret }));
        let spots = composed.pages[0].spots.iter();
        let at = spots.filter(|spot| spot.start as usize == spot.end as usize);
        at.map(|spot| spot.start).collect::<Vec<_>>()
    };
    assert_eq!(count("ab\n\ncd", 3), [3]);
    assert!(count("ab\n\ncd", 1).is_empty());
    assert_eq!(count("ab\n", 3), [3]);
    assert_eq!(count("", 0), [0]);
    assert_eq!(count("ab\n## \ncd", 6), [6]);
    assert_eq!(count("- a\n- \ncd", 6), [6]);
    assert_eq!(count("|a||", 0), [3]);
}

const TEST_FONT: &[u8] = include_bytes!("fonts/KumiTest.ttf");

/// 紙面の文字ごとの、書体の番号。
fn used(text: &str, changes: Value, own: &[(usize, Vec<u8>, Option<f32>)]) -> Vec<(char, usize)> {
    let mut faces = faces();
    for (slot, bytes, weight) in own {
        faces.0[*slot] = Face::new(bytes.clone(), 0, *weight);
    }
    let slots: Vec<_> = own.iter().map(|own| own.0).collect();
    let mut options = options(text, changes);
    options["ownFonts"] = json!(slots);
    let options = serde_json::from_value(options).unwrap();
    let composed = compose(&options, &faces, &Default::default()).unwrap();
    assert!(composed.missing.is_empty(), "{:?}", composed.missing);
    let glyphs = composed.pages.iter().flat_map(|page| &page.glyphs);
    glyphs
        .filter_map(|glyph| Some((glyph.text.chars().next()?, glyph.face)))
        .collect()
}

#[test]
fn own_fonts_are_used_for_their_roles() {
    let (serif, bold, sans) = (font(FONTS[0]), font(FONTS[1]), font(FONTS[2]));
    let latin = |slot, weight| (slot, TEST_FONT.to_vec(), Some(weight));
    let text = "# 見a\n本b、**太c**";
    let find = |used: &[(char, usize)]| -> Vec<usize> {
        let slot = |c| used.iter().find(|used| used.0 == c).unwrap().1;
        "見a本b、太c".chars().map(slot).collect()
    };
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical });
        let used = |changes: &Value, own: &[_]| find(&used(text, changes.clone(), own));
        assert_eq!(used(&changes, &[]), [1, 1, 0, 0, 0, 1, 1]);
        // 太字のファイルがない書体では、太字と見出しに同梱の書体を使う。
        let body = (4, sans.clone(), None);
        assert_eq!(
            used(&changes, std::slice::from_ref(&body)),
            [1, 1, 4, 4, 4, 1, 1]
        );
        let own = [body.clone(), (5, bold.clone(), None)];
        assert_eq!(used(&changes, &own), [5, 5, 4, 4, 4, 5, 5]);
        // 見出しに同梱の書体を選ぶと、本文の書体は見出しに使わない。
        let gothic = json!({ "vertical": vertical, "sansHeadings": true });
        assert_eq!(used(&gothic, &own), [3, 3, 4, 4, 4, 5, 5]);
        // 一つだけ選んだ見出しの書体は、太さによらず見出しに使う。
        assert_eq!(
            used(&changes, &[(6, serif.clone(), None)]),
            [6, 6, 0, 0, 0, 1, 1]
        );
        // 欧文の書体は英数字だけに使い、和文と共通の記号には使わない。
        let own = [body, latin(7, 400.), latin(8, 700.)];
        assert_eq!(used(&changes, &own), [1, 8, 4, 7, 4, 1, 8]);
        // 仮名のない書体を本文に選んでも、和文は欠けない。
        assert_eq!(used(&changes, &[latin(4, 400.)]), [1, 1, 0, 4, 0, 1, 1]);
    }
}

#[test]
fn variable_fonts_change_their_width_with_weight() {
    let mut engine = Engine::default();
    for (slot, name) in FONTS.iter().enumerate() {
        engine.add_font(slot, font(name), 0, None).unwrap();
    }
    engine
        .add_font(7, TEST_FONT.to_vec(), 0, Some(400.))
        .unwrap();
    // 700 までの書体に 900 を求めても、範囲の端の太さにする。
    engine
        .add_font(8, TEST_FONT.to_vec(), 0, Some(900.))
        .unwrap();
    let changes = json!({ "vertical": false, "ownFonts": [7, 8] });
    let options = options("abc**abc**", changes);
    let result: Value =
        serde_json::from_str(&engine.compose(&options.to_string()).unwrap()).unwrap();
    let glyphs = result["pages"][0]["glyphs"].as_array().unwrap();
    let x: Vec<_> = glyphs
        .chunks(6)
        .map(|glyph| glyph[2].as_f64().unwrap())
        .collect();
    assert!(
        (x[1] - x[0] - 5.).abs() < 0.01 && (x[4] - x[3] - 7.).abs() < 0.01,
        "{x:?}"
    );
    // 輪郭と PDF も同じ太さで描く。
    let outlines = result["outlines"].as_array().unwrap();
    let edge = |face: u64, x: &str| {
        let mut own = outlines.iter().filter(|outline| outline[0] == face);
        own.all(|outline| outline[2].as_str().unwrap().contains(x))
    };
    assert!(edge(7, "450") && edge(8, "650"), "{outlines:?}");
    assert!(engine.pdf().unwrap().starts_with(b"%PDF"));
}

#[test]
fn font_files_are_described_or_refused() {
    let read = |bytes: &[u8]| -> Value {
        serde_json::from_str(&kumi_web_engine::font::read(bytes).unwrap()).unwrap()
    };
    let test = &read(TEST_FONT)[0];
    assert_eq!(test["name"], "組みの検査");
    assert_eq!(
        (&test["variable"], &test["japanese"]),
        (&json!(true), &json!(false))
    );
    let bold = &read(&font(FONTS[3]))[0];
    assert_eq!(
        (&bold["weight"], &bold["sans"]),
        (&json!(700.), &json!(true))
    );
    assert_eq!(bold["name"], "Noto Sans JP Bold");
    assert_eq!(bold["family"], read(&font(FONTS[2]))[0]["family"]);
    assert_eq!(read(&font(FONTS[0]))[0]["sans"], false);

    let refused = |bytes: &[u8]| kumi_web_engine::font::read(bytes).unwrap_err();
    let table = TEST_FONT.windows(4).position(|tag| tag == b"OS/2").unwrap();
    let offset = u32::from_be_bytes(TEST_FONT[table + 8..table + 12].try_into().unwrap());
    let kind = offset as usize + 8;
    for (value, allowed) in [
        (0u16, true),
        (2, false),
        (4, true),
        (8, true),
        (0x104, false),
    ] {
        let mut bytes = TEST_FONT.to_vec();
        bytes[kind..kind + 2].copy_from_slice(&value.to_be_bytes());
        assert_eq!(
            kumi_web_engine::font::read(&bytes).is_ok(),
            allowed,
            "{value}"
        );
        if value == 2 {
            assert!(refused(&bytes).contains("許していない"));
        }
    }
    assert!(refused(b"wOF2....").contains("WOFF"));
    for broken in [&b""[..], b"text", &TEST_FONT[..40], &TEST_FONT[..700]] {
        assert!(!refused(broken).is_empty());
    }
}

#[test]
fn colors_reach_tables_lists_and_text() {
    let text = "# 題\n本[社]{社の色}\n- 項\n---\n| 見 | 出 |\n|---|---|\n| 値 | 二 |";
    for vertical in [true, false] {
        for (accent, on) in [("#003366", [255; 3]), ("#ffcc00", [0; 3])] {
            let options = options(
                text,
                json!({
                    "vertical": vertical, "headingColor": "社の色", "textColor": "#333333",
                    "accentColor": accent, "filledHeader": true,
                    "colors": [{ "name": "社の色", "value": "#cc0033" }],
                }),
            );
            let options = serde_json::from_value(options).unwrap();
            let composed = compose(&options, &faces(), &Default::default()).unwrap();
            let page = &composed.pages[0];
            let color = |text: &str| {
                page.glyphs
                    .iter()
                    .find(|glyph| glyph.text == text)
                    .unwrap()
                    .color
            };
            let value = u32::from_str_radix(&accent[1..], 16).unwrap().to_be_bytes();
            let accent = [value[1], value[2], value[3]];
            assert_eq!([color("題"), color("社")], [[0xcc, 0, 0x33]; 2]);
            assert_eq!([color("本"), color("項"), color("値")], [[0x33; 3]; 3]);
            assert_eq!(color("・"), accent);
            assert_eq!(color("見"), on);
            assert!(page.rules.iter().all(|rule| rule.1 == accent));
            // 塗った見出しの行に、見出しの文字が収まる。
            let header = page.glyphs.iter().find(|glyph| glyph.text == "見").unwrap();
            assert!(page.rules.iter().any(|&([x, y, width, height], _)| {
                let middle = header.x + header.size / 2.;
                width.min(height) > header.size
                    && middle > x
                    && middle < x + width
                    && header.y > y
                    && header.y < y + height
            }));
        }
    }
}

const KINDS: [&str; 5] = [
    "棒グラフ",
    "積み上げ棒グラフ",
    "横棒グラフ",
    "折れ線グラフ",
    "円グラフ",
];

/// 項目の数、系列の数、名前の長さ、数値の桁と符号を変えても、図が枠に収まり、文字が重ならない。
#[test]
fn charts_fit_their_frames() {
    let faces = faces();
    let mut seed = 7u32;
    let mut next = |limit: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % limit
    };
    let names = [
        "駅",
        "4月",
        "北海道",
        "Webからの予約",
        "職員の対応がていねいだった",
        "2026",
    ];
    for case in 0..150 {
        let (kind, vertical) = (KINDS[case % 5], next(2) == 0);
        let (items, series) = (1 + next(12), 1 + next(4));
        let size = [10, 1000, 100_000][next(3) as usize];
        let negative = next(3) == 0 && kind != "円グラフ";
        let percent = [5, 25, 50, 100][next(4) as usize];
        let mut text = format!("[{kind}] 題名（人）{{width={percent}%}}\n| 項目 |");
        for column in 0..series {
            text += &format!(" {}{column} |", names[next(6) as usize]);
        }
        text += &format!("\n|---|{}", "--:|".repeat(series as usize));
        for item in 0..items {
            text += &format!("\n| {}{item} |", names[next(6) as usize]);
            for _ in 0..series {
                let sign = if negative && next(2) == 0 { "▲" } else { "" };
                text += &format!(" {sign}{} |", next(size));
            }
        }
        let changes = json!({ "vertical": vertical, "sans": true, "columns": 1 + next(2), "width": 210, "height": 297 });
        let parsed = serde_json::from_value(options(&text, changes)).unwrap();
        let composed = compose(&parsed, &faces, &Default::default()).unwrap();
        let page = &composed.pages[0];
        let image = page.images.iter().find(|image| image.chart).unwrap();
        let [left, top, width, height] = image.rect;
        let inside = |x: f32, y: f32| {
            let slack = 2.5;
            x > left - slack
                && x < left + width + slack
                && y > top - slack
                && y < top + height + slack
        };
        for shape in &page.shapes {
            for step in &shape.steps {
                if let Step::Move(x, y) | Step::Line(x, y) | Step::Curve([.., x, y]) = *step {
                    assert!(inside(x, y), "{x} {y} {:?}\n{text}", image.rect);
                }
            }
        }
        // 題名は枠の外にある。
        let labels: Vec<_> = page
            .glyphs
            .iter()
            .filter(|glyph| (glyph.size - 8.).abs() < 0.01)
            .collect();
        assert!(!labels.is_empty());
        for (index, glyph) in labels.iter().enumerate() {
            assert!(
                inside(glyph.x, glyph.y - glyph.size * 0.4),
                "「{}」\n{text}",
                glyph.text
            );
            if !page.troubles.is_empty() {
                continue;
            }
            for other in &labels[..index] {
                let (x, y) = ((glyph.x - other.x).abs(), (glyph.y - other.y).abs());
                assert!(
                    x > glyph.size * 0.2 || y > glyph.size * 0.8,
                    "「{}」と「{}」\n{text}",
                    other.text,
                    glyph.text
                );
            }
        }
    }
}

#[test]
fn bars_show_the_numbers_as_written() {
    let faces = faces();
    let text = "[棒グラフ] 増減{width=50%}\n\n| 月 | 数 |\n|---|--:|\n| 4月 | 1,200 |\n| 5月 | ▲600 |\n| 6月 |  |\n| 7月 | 未定 |\n本文";
    let changes = json!({ "vertical": false, "accentColor": "#c8102e" });
    let options = serde_json::from_value(options(text, changes)).unwrap();
    let composed = compose(&options, &faces, &Default::default()).unwrap();
    let page = &composed.pages[0];
    let shown: String = page
        .glyphs
        .iter()
        .map(|glyph| glyph.text.as_str())
        .collect();
    assert_eq!(shown, "増減4月5月6月7月1,200▲600本文");
    let image = &page.images[0];
    assert!((image.rect[2] / image.full - 0.5).abs() < 0.01);
    assert!(composed.missing_images().is_empty());
    // 二本の棒は、設定した色で、数値に比例した長さになる。
    let bars: Vec<_> = page
        .shapes
        .iter()
        .filter(|shape| shape.stroke.is_none())
        .collect();
    let length = |shape: &Shape| {
        let ys = shape.steps.iter().filter_map(|step| match *step {
            Step::Move(_, y) | Step::Line(_, y) | Step::Curve([.., y]) => Some(y),
            Step::Close => None,
        });
        let (low, high) = ys.fold((f32::MAX, f32::MIN), |(low, high), y| {
            (low.min(y), high.max(y))
        });
        high - low
    };
    assert_eq!(bars.len(), 2);
    assert!(bars.iter().all(|bar| bar.color == [0xc8, 0x10, 0x2e]));
    assert!((length(bars[0]) / length(bars[1]) - 2.).abs() < 0.01);
    let kinds: Vec<_> = page.troubles.iter().map(|trouble| trouble.kind).collect();
    assert_eq!(kinds, ["not_a_number"]);
}

/// 二つの長方形が、`gap` より深く重なる。
fn crosses(a: [f32; 4], b: [f32; 4], gap: f32) -> bool {
    (0..2).all(|i| a[i] + gap < b[i] + b[i + 2] && b[i] + gap < a[i] + a[i + 2])
}

const STORY: &str = "[囲み] 利用者の声{PLACE}\n返却口が**近く**なりました。\n- 平日は週に二回\n\n| 日 | 人 |\n|---|---|\n| 月 | 12 |\n[囲み終わり]\n";

#[test]
fn body_flows_around_frames_on_the_page() {
    let faces = faces();
    let paragraph = "夜間開館を始めてから、仕事の帰りに立ち寄る人が増えた。返却だけの利用も多い。";
    let body = format!("{}\n", paragraph.repeat(3)).repeat(12);
    for vertical in [false, true] {
        for columns in [1, 2] {
            for place in [
                "x=右 y=上",
                "x=左 y=下 width=60%",
                "x=中央 y=中央 height=40%",
                "x=20mm y=30% width=50% background=#0b4f9e",
                "page=2 x=0% y=0% width=100% height=30%",
            ] {
                let case = format!("縦 {vertical} 段 {columns} {place}");
                let story = STORY.replace("PLACE", place);
                let text = format!("{body}{story}{body}");
                let changes = json!({
                    "vertical": vertical, "columns": columns, "width": 210, "height": 297, "spots": true,
                    "text": text,
                });
                let options = serde_json::from_value(options(&text, changes)).unwrap();
                let composed = compose(&options, &faces, &Default::default()).unwrap();
                let start = text.find("[囲み]").unwrap() as u32;
                let end = start + story.trim_end().len() as u32;
                let framed: Vec<_> = composed
                    .pages
                    .iter()
                    .filter(|p| !p.boxes.is_empty())
                    .collect();
                assert_eq!(framed.len(), 1, "{case}");
                let page = framed[0];
                assert!(page.troubles.is_empty(), "{case} {:?}", page.troubles);
                assert_eq!(page.boxes.len(), 1);
                let frame = &page.boxes[0];
                assert_eq!(frame.place, (start, end), "{case}");
                let mut inside = 0;
                for spot in &page.spots {
                    if (start..end).contains(&spot.start) {
                        inside += 1;
                        let [x, y, width, height] = spot.rect;
                        let [left, top, across, down] = frame.rect;
                        assert!(
                            x > left
                                && y > top
                                && x + width < left + across
                                && y + height < top + down,
                            "{case} {spot:?} {frame:?}"
                        );
                    } else {
                        assert!(
                            !crosses(spot.rect, frame.rect, 0.),
                            "{case} {spot:?} {frame:?}"
                        );
                    }
                }
                assert!(inside == 29, "{case} {inside}");
                let count = |c: char| {
                    composed
                        .pages
                        .iter()
                        .flat_map(|p| &p.glyphs)
                        .filter(|g| g.text.contains(c))
                        .count()
                };
                assert_eq!(count('夜'), 72, "{case}");
            }
        }
    }
}

#[test]
fn frames_follow_their_text_and_explain_problems() {
    let paragraph = "夜間開館を始めてから、仕事の帰りに立ち寄る人が増えた。\n".repeat(60);
    let story = STORY.replace("PLACE", "x=右 y=上");
    // 次の文章があるページに置く。
    let composed = pages_with(
        &format!("{paragraph}===\n{story}あとがき"),
        json!({ "vertical": false }),
    );
    let last = composed.pages.last().unwrap();
    assert_eq!(last.boxes.len(), 1);
    assert!(last.glyphs.iter().any(|glyph| glyph.text == "が"));

    let kinds = |text: &str, changes: Value| -> Vec<&'static str> {
        let composed = pages_with(text, changes);
        let troubles = composed.pages.iter().flat_map(|page| &page.troubles);
        troubles.map(|trouble| trouble.kind).collect()
    };
    let one = |place: &str| {
        kinds(
            &format!("本文\n{}", STORY.replace("PLACE", place)),
            json!({}),
        )
    };
    assert_eq!(one("x=右 y=上"), [""; 0]);
    assert_eq!(one("x = 右 y= 10 % width=　45%"), [""; 0]);
    assert_eq!(one("x=右 y=うえ"), ["broken_frame"]);
    assert_eq!(one("x=右 page=1000000000000"), ["broken_frame"]);
    assert_eq!(one("x=右 background=虹"), ["broken_frame"]);
    assert_eq!(one("x=-90mm y=上"), ["frame_outside"]);
    assert_eq!(one("page=9"), ["frame_page"]);
    assert_eq!(one("page=表紙"), ["frame_page"]);
    assert_eq!(kinds(&story.repeat(2), json!({})), ["frame_overlap"]);
    let long = story.replace(
        "- 平日",
        &format!("{}\n- 平日", "長い文章です。".repeat(400)),
    );
    assert_eq!(kinds(&long, json!({})), ["frame_overflow"]);
    let cover = |place: &str| {
        let text = format!("# 題名\n![](写真){{page=表紙 {place}}}\n本文");
        kinds(&text, json!({ "cover": true, "vertical": false }))
    };
    assert_eq!(cover("全面"), [""; 0]);
    assert_eq!(cover("x=左端 y=下端 width=用紙"), [""; 0]);
    assert_eq!(cover("x=左 y=24% width=20% height=5mm"), ["cover_overlap"]);
    // 閉じていない囲みは、書いた文字のまま残す。
    let open = pages_with("[囲み] 題\n本文", json!({}));
    assert!(open.pages[0].boxes.is_empty());
    assert_eq!(open.pages[0].glyphs.len(), 8);
}

#[test]
fn headings_in_boxes_are_not_chapters() {
    let text = "[囲み]\n# 囲みの見出し\n[囲み終わり]\n# 文書の題名\n## 一章\n本文\n## 二章\n本文";
    let composed = pages_with(text, json!({ "contents": true, "chapterBreaks": true }));
    assert_eq!(composed.title.as_deref(), Some("文書の題名"));
    let found: Vec<_> = composed.headings.iter().map(|h| h.text.as_str()).collect();
    assert_eq!(found, ["一章", "二章"]);
}

/// 一部の文字の大きさと書体が、本文、表、囲みのどれでも変わる。
#[test]
fn parts_of_the_text_change_size_and_family() {
    let text = "前の行\n小[大]{size=200% font=ゴシック}《《点》》\n次の行\n> 引用\n\
        | 甲 | [乙]{size=50%} |\n[囲み] 題{x=右 y=下 width=40%}\n[丙]{size=150% font=見出し}\n[囲み終わり]";
    for vertical in [true, false] {
        let changes = json!({ "vertical": vertical, "lineHeight": 1.5, "sansHeadings": true });
        let composed = pages_with(text, changes);
        let page = &composed.pages[0];
        let find = |text: &str| page.glyphs.iter().find(|glyph| glyph.text == text).unwrap();
        let (small, large) = (find("小"), find("大"));
        assert_eq!((small.size, small.face), (10., 0));
        assert_eq!((large.size, large.face), (20., 2));
        // 表の文字は、本文より小さい。
        assert!((find("乙").size * 2. - find("甲").size).abs() < 0.01);
        assert_eq!(find("丙").face, 2);
        assert!(find("丙").size > find("題").size);
        if vertical {
            // 行の中央をそろえ、隣の行との空きを保つ。
            let middle = |glyph: &Glyph| glyph.x + glyph.size / 2.;
            let next = middle(find("次"));
            assert!((middle(small) - middle(large)).abs() < 0.01);
            assert!((middle(large) - next - 20.).abs() < 0.1);
        } else {
            assert!((small.y - large.y).abs() < 0.01);
            assert!((find("次").y - small.y - 5. - 10. * 0.88 - 20. * 0.12).abs() < 0.1);
        }
        let indent = |glyph: &Glyph| if vertical { glyph.y } else { glyph.x };
        assert!((indent(find("引")) - indent(find("前")) - 20.).abs() < 0.1);
    }
}

#[test]
fn links_cover_their_text_and_open_from_the_pdf() {
    let text = "前[案内](https://example.com/a)後\n| [表](https://example.com/b) | 乙 |\n\
        [囲み] 題{x=右 y=下 width=40%}\n[囲](mailto:c@example.com)\n[囲み終わり]\n\
        ===\n[次](https://example.com/d)";
    for vertical in [true, false] {
        let options = options(text, json!({ "vertical": vertical }));
        let composed = pages_with(text, json!({ "vertical": vertical }));
        let found: Vec<_> = composed.pages.iter().map(|page| page.urls.len()).collect();
        assert_eq!(found, [3, 1]);
        for (page, name, url) in [
            (0, "案", "https://example.com/a"),
            (0, "表", "https://example.com/b"),
            (0, "囲", "mailto:c@example.com"),
            (1, "次", "https://example.com/d"),
        ] {
            let page = &composed.pages[page];
            let glyph = page.glyphs.iter().find(|glyph| glyph.text == name).unwrap();
            assert_eq!(glyph.color, [0x0b, 0x4f, 0x9e]);
            let (rect, _) = page.urls.iter().find(|(_, found)| found == url).unwrap();
            let (x, y) = if vertical {
                (glyph.x + glyph.size / 2., glyph.y - glyph.size * 0.38)
            } else {
                (glyph.x + glyph.size / 2., glyph.y)
            };
            assert!(
                (rect[0]..rect[0] + rect[2]).contains(&x),
                "{name} {rect:?} {x}"
            );
            assert!(
                (rect[1]..rect[1] + rect[3]).contains(&y),
                "{name} {rect:?} {y}"
            );
        }
        let mut engine = Engine::default();
        for (slot, name) in FONTS.iter().enumerate() {
            engine.add_font(slot, font(name), 0, None).unwrap();
        }
        engine.compose(&options.to_string()).unwrap();
        let pdf = engine.pdf().unwrap();
        let count = |mark: &str| {
            pdf.windows(mark.len())
                .filter(|part| *part == mark.as_bytes())
                .count()
        };
        assert_eq!(count("(https://example.com/"), 3);
        assert_eq!(count("(mailto:c@example.com)"), 1);
    }
}

/// 項目の最初の文字を大きくしても、番号と記号は、ほかの項目と同じ大きさと位置にする。
#[test]
fn list_marks_ignore_the_style_of_the_first_letter() {
    let text = "1. 小項\n2. [大]{size=250% font=ゴシック}項";
    for vertical in [true, false] {
        let page = &pages_with(text, json!({ "vertical": vertical })).pages[0];
        let find = |text: &str| page.glyphs.iter().find(|g| g.text == text).unwrap();
        let (first, second, last) = (find("1"), find("2"), find("項"));
        assert_eq!((second.size, second.face), (first.size, first.face));
        if vertical {
            assert!((second.y - first.y).abs() < 0.1);
            assert!(second.y < find("大").y - find("大").size * 0.8);
        } else {
            assert!((second.x - first.x).abs() < 1.);
            assert!((second.y - find("大").y).abs() < 0.01);
            assert!(second.x + second.size * 0.5 < find("大").x);
        }
        assert_eq!(last.size, first.size);
    }
}
