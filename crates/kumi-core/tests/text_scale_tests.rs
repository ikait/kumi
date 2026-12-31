use kumi_core::{
    display_list::{DisplayItem, LayoutResult},
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::{MockShaper, ShapedRun, Shaper},
    source::SourceRange,
    style::ResolvedStyle,
};

struct Em;

impl Shaper for Em {
    fn shape(
        &self,
        text: &str,
        source: SourceRange,
        style: &ResolvedStyle,
    ) -> kumi_core::error::Result<ShapedRun> {
        MockShaper::new(style.font_size).shape(text, source, style)
    }
}

fn layout(header: &str, body: &str, width: f32, height: f32) -> LayoutResult {
    let input = format!("<kumi-source format=\"xhtml\" {header}/>{body}");
    let book = XhtmlAdapter.import(&input).unwrap();
    LayoutEngine::new(Em)
        .layout_publication(&book, ViewportSpec { width, height })
        .unwrap()
}

fn sizes(result: &LayoutResult) -> Vec<(String, f32, f32)> {
    result
        .chunks
        .iter()
        .flat_map(|c| &c.items)
        .filter_map(|item| match item {
            DisplayItem::TextRun { text, style, .. } => {
                Some((text.clone(), style.font_size, style.line_height))
            }
            _ => None,
        })
        .collect()
}

const CHAPTER: &str = "<body style='font-size:24px;--kumi-paragraph-spacing:1'>\
<h1>題</h1><h2>章</h2><p>本文の<ruby>承<rt>うけたまわ</rt></ruby>る</p>\
<p class='note'>注</p><ul><li>項</li></ul></body>";
const SHEET: &str = "sheet=\"h1{font-size:3em;margin-block-end:1em}h2{font-size:18px}\
.note{font-size:0.5em}\"";

/// 倍率は、上限と下限を適用した後の配置をそのまま拡大する。
#[test]
fn enlarged_text_keeps_every_ratio() {
    for mode in ["horizontal-tb", "vertical-rl"] {
        let css = format!("style=\"writing-mode:{mode}\"");
        let plain = layout(&format!("{SHEET} {css}"), CHAPTER, 240., 240.);
        let large = layout(
            &format!("{SHEET} {css} text-sizes=\"24:72\""),
            CHAPTER,
            720.,
            720.,
        );
        let expected: Vec<_> = sizes(&plain)
            .into_iter()
            .map(|(text, size, line)| (text, size * 3., line * 3.))
            .collect();
        assert_eq!(sizes(&large), expected, "{mode}");
        assert_eq!(expected[0].1, 96., "見出しは 32 に収めてから拡大する");

        let rects = |r: &LayoutResult| -> Vec<[f32; 4]> {
            r.chunks
                .iter()
                .flat_map(|c| &c.items)
                .filter_map(|item| match item {
                    DisplayItem::TextRun { rect, .. }
                    | DisplayItem::RubyText {
                        ruby_rect: rect, ..
                    }
                    | DisplayItem::ListMarker { rect, .. } => Some(*rect),
                    _ => None,
                })
                .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height])
                .collect()
        };
        let (plain, large) = (rects(&plain), rects(&large));
        assert_eq!(plain.len(), large.len());
        for (a, b) in plain.iter().flatten().zip(large.iter().flatten()) {
            assert!((a * 3. - b).abs() < 0.01, "{mode}: {a} {b}");
        }
    }
}

/// 倍率は CSS で決まった本文の大きさに対応する値を使い、見出しごとには換算しない。
#[test]
fn conversion_table_uses_the_resolved_body_size() {
    let table = "text-sizes=\"12:24 18:30 24:36 32:38\"";
    for (size, expected) in [(12, 24.), (15, 27.), (18, 30.), (32, 38.)] {
        let body = format!("<body style='font-size:{size}px'><h1>題</h1><p>文</p></body>");
        let result = sizes(&layout(
            &format!("sheet=\"h1{{font-size:1em}}\" {table}"),
            &body,
            400.,
            400.,
        ));
        assert!((result[0].1 - expected).abs() < 0.001);
        assert_eq!(result[0].1, result[1].1);
        assert!((result[1].2 / result[1].1 - 1.5).abs() < 0.001);
    }
    for broken in ["", "x", "16", "16:0", "16:NaN", "16:16 a:b"] {
        let result = layout(
            &format!("text-sizes=\"{broken}\""),
            "<body><p>文</p></body>",
            200.,
            200.,
        );
        assert_eq!(sizes(&result)[0].1, 16., "{broken}");
    }
}

/// 拡大すると表の列やページに収まらないときも、本文を表示できる大きさまで下げて組む。
#[test]
fn text_that_cannot_fit_shrinks_instead_of_failing() {
    let cells = "<td>あ</td>".repeat(8);
    let table = format!("<body><table><tr>{cells}</tr></table></body>");
    let size = sizes(&layout("text-sizes=\"16:50\"", &table, 320., 600.))[0].1;
    assert!((36. ..=40.).contains(&size), "{size}");

    let header = "text-sizes=\"16:50\" style=\"--kumi-page-extent:60\"";
    let size = sizes(&layout(header, "<body><p>文</p></body>", 320., 600.))[0].1;
    assert!((36. ..=40.).contains(&size), "{size}");
}

/// 番号の計算と画面表示は、収まるように倍率を下げたときも同じ改ページになる。
#[test]
fn page_numbers_and_display_use_the_same_scale() {
    let cells = "<td>あ</td>".repeat(8);
    let body = format!(
        "<body>{}</body>",
        format!("<p>雨の停車場で傘を探す。</p><table><tr>{cells}</tr></table>").repeat(20)
    );
    let viewport = ViewportSpec {
        width: 300.,
        height: 400.,
    };
    for columns in ["", "column-count:2;column-gap:0.5em"] {
        let book = |style: &str| {
            let header = format!("sheet=\"body{{{columns}}}\" style=\"{style}\"");
            XhtmlAdapter
                .import(&format!(
                    "<kumi-source format=\"xhtml\" {header} text-sizes=\"16:50\"/>{body}"
                ))
                .unwrap()
        };
        let engine = LayoutEngine::new(Em);
        let pages = engine.layout_chapter_pages(&book(""), viewport).unwrap();
        let shown = engine
            .layout_publication(&book("--kumi-page-extent:400"), viewport)
            .unwrap();
        let end = shown.chunks.last().unwrap().bounds.bottom();
        assert_eq!(pages.sources.len(), (end / 400.).round() as usize);
        assert!(sizes(&shown)[0].1 > 16.);
        assert!(pages.sources.len() > 1);
    }
}

/// 等倍で組める表は、結合セルや入れ子があっても、拡大したことが原因で失敗しない。
#[test]
fn tables_that_fit_at_normal_size_never_fail_when_enlarged() {
    let cells = |n: usize| "<td>あい</td>".repeat(n);
    let tables = [
        format!("<table><tr>{}</tr></table>", cells(16)),
        format!(
            "<table><tr><td rowspan=\"3\">縦に続く説明</td><td colspan=\"5\">見出し</td></tr><tr>{0}</tr><tr>{0}</tr></table>",
            cells(5)
        ),
        format!(
            "<table><tr><td>外</td><td><table><tr>{}</tr></table></td></tr></table>",
            cells(8)
        ),
    ];
    let viewport = ViewportSpec {
        width: 300.,
        height: 300.,
    };
    let engine = LayoutEngine::new(Em);
    for table in &tables {
        for mode in ["horizontal-tb", "vertical-rl"] {
            let layout = |scaled: u32, extent: &str| {
                let input = format!(
                    "<kumi-source format=\"xhtml\" style=\"writing-mode:{mode}{extent}\" text-sizes=\"16:{scaled}\"/><body><p>前の文。</p>{table}<p>後の文。</p></body>"
                );
                let book = XhtmlAdapter.import(&input).unwrap();
                let shown = engine.layout_publication(&book, viewport).unwrap();
                (engine.layout_chapter_pages(&book, viewport).unwrap(), shown)
            };
            for scaled in [16, 20, 28, 36, 45, 50] {
                let size = sizes(&layout(scaled, "").1)[0].1;
                assert!(
                    (16. ..=scaled as f32).contains(&size),
                    "{mode} {scaled}: {size}"
                );
                let (pages, shown) = layout(scaled, ";--kumi-page-extent:300");
                let extent: f32 = shown
                    .chunks
                    .iter()
                    .map(|c| match mode {
                        "vertical-rl" => 300. - c.bounds.origin.x,
                        _ => c.bounds.bottom(),
                    })
                    .fold(0., f32::max);
                assert_eq!(pages.sources.len(), (extent / 300.).round() as usize);
            }
        }
    }
}
