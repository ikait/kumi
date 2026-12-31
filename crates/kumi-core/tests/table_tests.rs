use kumi_core::{
    display_list::{AccessibilityRole, ChunkLayout, DisplayItem, HitKind, LayoutResult},
    geometry::{Point, Rect},
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    model::{Block, Publication, TableCell},
    selection::selection_fragments,
    shaping::MockShaper,
    source::SourceRange,
};

const MODES: [(&str, bool); 2] = [("horizontal-tb", false), ("vertical-rl", true)];

fn source(css: &str, body: &str) -> String {
    format!("<body style='{css}'>{body}</body>")
}

fn import(css: &str, body: &str) -> Publication {
    XhtmlAdapter.import(&source(css, body)).unwrap()
}

fn engine() -> LayoutEngine<MockShaper> {
    LayoutEngine::new(MockShaper::new(16.))
}

/// 行の進む方向の長さと、一行の長さで領域を作る。
fn viewport(vertical: bool, block: f32, inline: f32) -> ViewportSpec {
    if vertical {
        ViewportSpec {
            width: block,
            height: inline,
        }
    } else {
        ViewportSpec {
            width: inline,
            height: block,
        }
    }
}

fn runs(layout: &LayoutResult) -> Vec<(&str, SourceRange, Rect)> {
    layout
        .chunks
        .iter()
        .flat_map(|c| &c.items)
        .filter_map(|item| match item {
            DisplayItem::TextRun {
                text, source, rect, ..
            } => Some((text.as_str(), *source, *rect)),
            _ => None,
        })
        .collect()
}

/// 縦横を同じ値で比べられるよう、（行の位置、行内の位置、行方向の長さ、行内の長さ）に直す。
fn logical(rect: Rect, vertical: bool, width: f32) -> (f32, f32, f32, f32) {
    if vertical {
        (
            width - rect.right(),
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        )
    } else {
        (
            rect.origin.y,
            rect.origin.x,
            rect.size.height,
            rect.size.width,
        )
    }
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.origin.x >= outer.origin.x - 0.01
        && inner.origin.y >= outer.origin.y - 0.01
        && inner.right() <= outer.right() + 0.01
        && inner.bottom() <= outer.bottom() + 0.01
}

/// 重なり、はみ出し、原文順、選択、操作範囲、読み上げを文字の表示位置と照合する。
fn check_geometry(layout: &LayoutResult, input: &str) {
    let chars: Vec<_> = input.chars().collect();
    let all = runs(layout);
    for (index, (text, source, rect)) in all.iter().enumerate() {
        let original: String = chars[source.start as usize..source.end as usize]
            .iter()
            .collect();
        assert_eq!(*text, original);
        for (other, other_source, other_rect) in &all[index + 1..] {
            assert!(
                !rect.intersects(*other_rect),
                "{text} と {other} が重なる: {rect:?} {other_rect:?}"
            );
            assert!(source.end <= other_source.start, "{text} {other}");
        }
        let selected = selection_fragments(layout, *source);
        assert_eq!(selected.len(), 1);
        assert_eq!((selected[0].source, selected[0].rect), (*source, *rect));
    }
    let spoken: String = layout
        .chunks
        .iter()
        .flat_map(|c: &ChunkLayout| &c.accessibility_ranges)
        .filter_map(|r| r.label.as_deref())
        .collect();
    let shown: String = all.iter().map(|(text, ..)| *text).collect();
    assert_eq!(spoken, shown);
    for chunk in &layout.chunks {
        for (_, _, rect) in all
            .iter()
            .filter(|(_, s, _)| chunk.source.start <= s.start && s.end <= chunk.source.end)
        {
            assert!(inside(*rect, chunk.bounds));
            let center = Point::new(
                rect.origin.x + rect.size.width / 2.,
                rect.origin.y + rect.size.height / 2.,
            );
            let hits = chunk.hit_regions.iter().flat_map(|h| &h.rects);
            assert_eq!(hits.filter(|r| r.contains(center)).count(), 1);
            let labels = chunk.accessibility_ranges.iter().flat_map(|a| &a.rects);
            assert_eq!(labels.filter(|r| r.contains(center)).count(), 1);
        }
    }
}

fn layout(body: &str, vertical: bool, mode: &str, inline: f32) -> LayoutResult {
    let css = format!("writing-mode:{mode}");
    let result = engine()
        .layout_publication(&import(&css, body), viewport(vertical, 480., inline))
        .unwrap();
    check_geometry(&result, &source(&css, body));
    result
}

fn placed(layout: &LayoutResult, vertical: bool) -> Vec<(String, f32, f32)> {
    runs(layout)
        .into_iter()
        .map(|(text, _, rect)| {
            let (block, inline, ..) = logical(rect, vertical, 480.);
            (text.to_string(), block, inline)
        })
        .collect()
}

fn expect(actual: Vec<(String, f32, f32)>, expected: &[(&str, f32, f32)]) {
    let expected: Vec<_> = expected
        .iter()
        .map(|(t, b, i)| (t.to_string(), *b, *i))
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn spans_follow_rows_and_columns_in_both_writing_modes() {
    for (mode, vertical) in MODES {
        let result = layout(
            "<table><tr><th colspan='2'>一二三四五</th><th>六</th></tr>\
             <tr><td rowspan='2'>七八九十百</td><td>千</td><td>万</td></tr>\
             <tr><td>月</td><td>火</td></tr><tr><td>水</td><td>木</td><td>金</td></tr></table>",
            vertical,
            mode,
            96.,
        );
        // 結合した見出しは二列分の四文字で折り返す。三行に折り返した結合セルの次に最後の行を置く。
        expect(
            placed(&result, vertical),
            &[
                ("一二三四", 0., 0.),
                ("五", 24., 0.),
                ("六", 0., 64.),
                ("七八", 48., 0.),
                ("九十", 72., 0.),
                ("百", 96., 0.),
                ("千", 48., 32.),
                ("万", 48., 64.),
                ("月", 72., 32.),
                ("火", 72., 64.),
                ("水", 120., 0.),
                ("木", 120., 32.),
                ("金", 120., 64.),
            ],
        );
    }
}

#[test]
fn nested_tables_keep_surrounding_text_and_reading_order() {
    for (mode, vertical) in MODES {
        let result = layout(
            "<table><tr><td>前<div>\n<table><caption>題</caption>\
             <tr><td rowspan='2'>一</td><td>二</td></tr><tr><td>三</td></tr></table>\n</div>後</td>\
             <td>隣</td></tr><tr><td>次</td><td>末</td></tr></table>",
            vertical,
            mode,
            128.,
        );
        expect(
            placed(&result, vertical),
            &[
                ("前", 0., 0.),
                ("題", 24., 0.),
                ("一", 48., 0.),
                ("二", 48., 32.),
                ("三", 72., 32.),
                ("後", 96., 0.),
                ("隣", 0., 64.),
                ("次", 120., 0.),
                ("末", 120., 64.),
            ],
        );
    }
}

#[test]
fn links_match_the_text_inside_spanned_and_nested_cells() {
    for (mode, vertical) in MODES {
        let css = format!("writing-mode:{mode}");
        let body = "<table><tr><td rowspan='2'><a href='x'>一</a></td><td>二</td></tr>\
             <tr><td><a href='y'><table><tr><td>三</td><td>四</td></tr></table></a></td></tr></table>";
        let result = engine()
            .layout_publication(&import(&css, body), viewport(vertical, 480., 128.))
            .unwrap();
        assert_eq!(result.actions.len(), 3);
        let chunk = &result.chunks[0];
        let linked: Vec<_> = runs(&result)
            .into_iter()
            .filter(|(text, ..)| *text != "二")
            .collect();
        let hits: Vec<_> = chunk
            .hit_regions
            .iter()
            .filter(|h| h.kind == HitKind::Link)
            .collect();
        let spoken: Vec<_> = chunk
            .accessibility_ranges
            .iter()
            .filter(|a| a.role == AccessibilityRole::Link)
            .collect();
        assert_eq!((hits.len(), spoken.len()), (3, 3));
        for (index, (text, _, rect)) in linked.iter().enumerate() {
            assert_eq!(hits[index].rects, [*rect]);
            assert_eq!(spoken[index].rects, [*rect]);
            assert_eq!(spoken[index].label.as_deref(), Some(*text));
            assert_eq!(spoken[index].action_id, hits[index].action_id);
        }
    }
}

#[test]
fn pages_never_split_rows_joined_by_a_span() {
    // 一・二行目と、三・四行目がそれぞれつながる。前の段落の後には三行分しか残らない。
    let body = "<p>始</p><table><tr><td rowspan='2'>一</td><td>二</td></tr><tr><td>三</td></tr>\
         <tr><td>四</td><td rowspan='2'>五</td></tr><tr><td>六</td></tr>\
         <tr><td>七</td><td>八</td></tr></table>";
    for (mode, vertical) in MODES {
        let css = format!("writing-mode:{mode}");
        let book = import(&css, body);
        let chapter = engine()
            .layout_chapter(&book, viewport(vertical, 96., 64.))
            .unwrap();
        let pages: Vec<String> = chapter
            .pages
            .iter()
            .map(|page| {
                runs(&chapter.layout)
                    .into_iter()
                    .filter(|(_, _, rect)| page.clip.intersects(*rect))
                    .map(|(text, _, rect)| {
                        assert!(inside(rect, page.clip));
                        text
                    })
                    .collect()
            })
            .collect();
        assert_eq!(pages, ["始一二三", "四五六七八"]);
        for (text, source, _) in runs(&chapter.layout) {
            let page = chapter.page_at(source.start).unwrap();
            assert!(pages[page].contains(text));
        }

        // 紙面を並べた表示でも、まとまりは次の紙面の先頭へ一緒に移る。
        let extent = format!("{css};--kumi-page-extent:96");
        let scrolled = engine()
            .layout_publication(&import(&extent, body), viewport(vertical, 96., 64.))
            .unwrap();
        check_geometry(&scrolled, &source(&extent, body));
        let starts: Vec<_> = runs(&scrolled)
            .into_iter()
            .map(|(text, _, rect)| (text, logical(rect, vertical, 96.).0))
            .collect();
        assert_eq!(
            starts[1..],
            [
                ("一", 24.),
                ("二", 24.),
                ("三", 48.),
                ("四", 96.),
                ("五", 96.),
                ("六", 120.),
                ("七", 144.),
                ("八", 144.)
            ]
        );

        // 二行のまとまりが入らない紙面では、途中で切らずに失敗を返す。
        assert!(engine()
            .layout_chapter(&book, viewport(vertical, 47., 64.))
            .is_err());
    }
}

#[test]
fn book_pages_match_the_displayed_tables() {
    // まとまりは二行分と四行分。紙面は五行分なので、位置によって末尾に空きが残る。
    let rows = "<tr><td rowspan='2'>一</td><td>二</td></tr><tr><td>三</td></tr>\
         <tr><td rowspan='2'>四<table><tr><td>五</td></tr><tr><td>六</td></tr></table>七</td>\
         <td>八</td></tr><tr><td>九</td></tr><tr><td colspan='2'>十</td></tr>"
        .repeat(8);
    for (mode, vertical) in MODES {
        for columns in [1, 2] {
            let css = format!("writing-mode:{mode};column-count:{columns};--kumi-page-extent:120");
            let book = import(&css, &format!("<p>始</p><table>{rows}</table>"));
            let size = viewport(vertical, 120., 208.);
            let pages = engine().layout_chapter_pages(&book, size).unwrap().sources;
            assert!(pages.len() > 2);
            let shown = engine().layout_publication(&book, size).unwrap();
            let mut last = 0;
            for (text, source, rect) in runs(&shown) {
                let page = (logical(rect, vertical, 120.).0 / 120.) as usize;
                let range = pages[page];
                assert!(
                    range.start <= source.start && source.end <= range.end,
                    "{text}"
                );
                last = last.max(page);
            }
            assert_eq!(last + 1, pages.len());
        }
    }
}

#[test]
fn spans_stay_in_one_chunk_and_later_rows_share_columns() {
    let rows: String = (0..30)
        .map(|i| match i % 3 {
            0 => "<tr><td rowspan='2'>一</td><td>二</td><td>三</td></tr>",
            1 => "<tr><td colspan='2'>四五六</td></tr>",
            _ => "<tr><td>七</td></tr>",
        })
        .collect();
    for (mode, vertical) in MODES {
        let result = layout(&format!("<table>{rows}</table>"), vertical, mode, 96.);
        assert!(result.chunks.len() > 1);
        for (text, _, rect) in runs(&result) {
            let expected = match text {
                "一" | "七" => 0.,
                "二" | "四五六" => 32.,
                _ => 64.,
            };
            assert_eq!(logical(rect, vertical, 480.).1, expected, "{text}");
        }
    }
}

fn grid(table: &str) -> Vec<[usize; 5]> {
    let book = import("", &format!("<table>{table}</table>"));
    let mut first = 0;
    let mut cells = Vec::new();
    for block in &book.sections[0].blocks {
        if let Block::TableRows {
            cells: group,
            rows,
            columns,
            ..
        } = block
        {
            cells.extend(
                group
                    .iter()
                    .map(|c| [first + c.row, c.row_span, c.column, c.column_span, *columns]),
            );
            first += rows;
        }
    }
    cells
}

#[test]
fn span_values_follow_html_limits() {
    let second = "<tr><td>三</td></tr>";
    // 不正な値は 1。数字の後ろの文字は無視し、colspan の 0 だけは 1 とする。
    for value in ["-1", "abc", "", "1.9", "+1", " 1x", "-0", "0"] {
        let cells = grid(&format!(
            "<tr><td colspan='{value}'>一</td><td>二</td></tr>{second}"
        ));
        assert_eq!(cells[0], [0, 1, 0, 1, 2], "{value}");
    }
    for value in ["-1", "abc", ""] {
        let cells = grid(&format!(
            "<tr><td rowspan='{value}'>一</td><td>二</td></tr>{second}"
        ));
        assert_eq!(cells[0], [0, 1, 0, 1, 2], "{value}");
    }
    // 大きすぎる値は実在する列と行で止まり、0 は行の組の最後まで続く。
    for value in ["0", "2", "65535", "99999999999999999999999999"] {
        let cells = grid(&format!(
            "<tbody><tr><td rowspan='{value}'>一</td><td>二</td></tr>{second}</tbody>\
             <tbody><tr><td>四</td></tr></tbody>"
        ));
        assert_eq!(cells[0], [0, 2, 0, 1, 2], "{value}");
        assert_eq!(cells[2], [1, 1, 1, 1, 2], "{value}");
        assert_eq!(cells[3], [2, 1, 0, 1, 2], "{value}");
    }
    let wide =
        grid("<tr><td colspan='999999999999999999999'>一</td></tr><tr><td>二</td><td>三</td></tr>");
    assert_eq!(wide[0], [0, 1, 0, 2, 2]);
    // セルのない行も結合数には数えるが、空の行は作らない。
    let empty = grid("<tr><td rowspan='2'>一</td></tr><tr/><tr><td>二</td></tr>");
    assert_eq!(empty, [[0, 1, 0, 1, 1], [1, 1, 0, 1, 1]]);
}

#[test]
fn irregular_and_conflicting_cells_do_not_overlap() {
    // 二行目の結合列は、上から続く三列目の手前で止まる。
    let cells = grid(
        "<tr><td>一</td><td>二</td><td rowspan='2'>三</td></tr>\
         <tr><td colspan='3'>四</td><td>五</td></tr><tr><td>六</td></tr>",
    );
    assert_eq!(cells[3], [1, 1, 0, 2, 4]);
    assert_eq!(cells[4], [1, 1, 3, 1, 4]);
    assert_eq!(cells[5], [2, 1, 0, 1, 4]);

    // 決まった手順で多様な結合を作り、縦横とも重なりとはみ出しがないことを確かめる。
    let mut seed = 7u32;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) % n
    };
    for _ in 0..60 {
        let mut table = String::from("<table>");
        for _ in 0..next(6) + 1 {
            table.push_str("<tr>");
            for _ in 0..next(5) {
                let text = &"一二三四五六七"[..3 * (next(7) as usize + 1)];
                table.push_str(&format!(
                    "<td colspan='{}' rowspan='{}'>{text}</td>",
                    next(4),
                    next(4)
                ));
            }
            table.push_str("</tr>");
        }
        table.push_str("</table>");
        for (mode, vertical) in MODES {
            layout(&table, vertical, mode, 640.);
        }
    }
}

#[test]
fn excessive_nesting_is_limited_on_a_small_stack() {
    let nested = |n: usize| {
        format!(
            "{}奥{}",
            "<table><tr><td>外".repeat(n),
            "</td></tr></table>".repeat(n)
        )
    };
    let spans = |n: usize| format!("<p>{}字{}</p>", "<b>".repeat(n), "</b>".repeat(n));
    // 配布用の構成では iOS の補助スレッドと同じ 512 KiB で動く。最適化しない構成は
    // XML の解析だけで一段あたり数倍のスタックを使い、量も環境で変わるため、余裕を持たせる。
    let stack = if cfg!(debug_assertions) { 4096 } else { 512 };
    std::thread::Builder::new()
        .stack_size(stack * 1024)
        .spawn(move || {
            // 枠を作る上限より深い表も、内容は順に残す。
            for depth in [3, 8, 9, 30] {
                let input = source("", &nested(depth));
                let result = engine()
                    .layout_publication(
                        &XhtmlAdapter.import(&input).unwrap(),
                        viewport(false, 480., 320.),
                    )
                    .unwrap();
                let text: String = runs(&result).iter().map(|(text, ..)| *text).collect();
                assert_eq!(text, format!("{}奥", "外".repeat(depth)));
            }
            for body in [nested(20_000), spans(100_000)] {
                assert!(XhtmlAdapter.import(&source("", &body)).is_err());
                assert!(XhtmlAdapter
                    .import(&format!("<kumi-source format='text'>{body}<a/>"))
                    .is_err());
            }
            assert!(XhtmlAdapter.import(&source("", &spans(120))).is_ok());
            // 注釈や属性値の中のタグは深さに数えない。
            let text = format!(
                "<!--{0}--><p title='{1}'>字<![CDATA[{0}]]></p>",
                "<b>".repeat(200),
                ">".repeat(200)
            );
            assert!(XhtmlAdapter.import(&source("", &text)).is_ok());
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn large_spans_use_memory_for_cells_only() {
    let row = "<tr><td colspan='1000' rowspan='65534'>一</td><td colspan='1000'>二</td></tr>";
    let cells = grid(&row.repeat(500));
    assert_eq!(cells.len(), 1000);
    assert!(cells.iter().all(|c| c[2] + c[3] <= c[4] && c[4] <= 1000));
}

#[test]
fn hand_built_grids_outside_the_table_are_rejected() {
    let cell = |row, row_span, column, column_span| TableCell {
        row,
        row_span,
        column,
        column_span,
        blocks: Vec::new(),
    };
    for (cells, rows, columns) in [
        (vec![cell(0, 2, 0, 1)], 1, 1),
        (vec![cell(0, 1, 0, usize::MAX)], 1, 1),
        (vec![cell(0, 0, 0, 1)], 1, 1),
        (vec![cell(0, 1, 0, 1)], usize::MAX, 1),
        (vec![cell(0, 1, 0, 1)], 1, 0),
        (vec![cell(1, 1, 0, 1), cell(0, 1, 0, 1)], 2, 1),
    ] {
        let mut book = import("", "<p>一</p>");
        book.sections[0].blocks = vec![Block::TableRows {
            cells,
            rows,
            columns,
            source: SourceRange::new(0, 1),
        }];
        assert!(engine()
            .layout_publication(&book, viewport(false, 96., 96.))
            .is_err());
    }
}

#[test]
fn hand_built_tables_stop_at_the_nesting_limit() {
    for (depth, accepted) in [(8, true), (9, false), (100_000, false)] {
        let mut book = import("", "<p>一</p>");
        let mut blocks = std::mem::take(&mut book.sections[0].blocks);
        for _ in 0..depth {
            blocks = vec![Block::TableRows {
                cells: vec![TableCell {
                    row: 0,
                    row_span: 1,
                    column: 0,
                    column_span: 1,
                    blocks,
                }],
                rows: 1,
                columns: 1,
                source: SourceRange::new(0, 1),
            }];
        }
        book.sections[0].blocks = blocks;
        let result = engine().layout_publication(&book, viewport(false, 96., 96.));
        assert_eq!(result.is_ok(), accepted);
        // 深い木は解放するときも再帰する。組版だけを調べるため、この試験では解放しない。
        std::mem::forget(book);
    }
}

#[test]
fn labels_count_spanned_and_nested_rows_in_reading_order() {
    let spanned = "<table><tr><td rowspan='2'>一二三四五六</td><td>七</td></tr>\
         <tr><td>八</td></tr></table><p>九</p>";
    let nested = "<table><tr><td><table><tr><td>一</td></tr><tr><td>二</td></tr></table>三</td>\
         <td>四</td></tr></table>";
    for (mode, _) in MODES {
        for (body, limit, expected, lines) in [
            (spanned, 1, "一…七…", 1.),
            (spanned, 2, "一二三…七八…", 2.),
            (spanned, 3, "一二三四五六七八", 3.),
            (spanned, 4, "一二三四五六七八九", 4.),
            (nested, 1, "一…四", 1.),
            (nested, 2, "一二…四", 2.),
            (nested, 3, "一二三四", 3.),
        ] {
            let css =
                format!("writing-mode:{mode};--kumi-max-lines:{limit};text-overflow:ellipsis");
            let result = engine()
                .layout_publication(
                    &import(&css, body),
                    ViewportSpec {
                        width: 64.,
                        height: 64.,
                    },
                )
                .unwrap();
            let text: String = runs(&result).iter().map(|(text, ..)| *text).collect();
            let bounds = result.chunks[0].bounds;
            let extent = if mode == "vertical-rl" {
                bounds.size.width
            } else {
                bounds.size.height
            };
            assert_eq!((text.as_str(), extent), (expected, lines * 24.), "{body}");
        }
    }
}

#[test]
fn ruby_in_a_nested_table_keeps_one_line_pitch() {
    let body = "<table><tr><td>前<table><tr><td><ruby>山<rt>やま</rt></ruby></td></tr></table>\
         後</td></tr></table>";
    let result = engine()
        .layout_publication(
            &import("--kumi-ruby-scale:0.75", body),
            viewport(false, 480., 96.),
        )
        .unwrap();
    // 読みに合わせて既定の行送り 24 より広がり、表の前後でも変わらない。
    let rects: Vec<_> = runs(&result).iter().map(|(_, _, r)| r.origin.y).collect();
    assert_eq!(rects[1] - rects[0], rects[2] - rects[1]);
    assert!(rects[1] - rects[0] > 24.);
}
