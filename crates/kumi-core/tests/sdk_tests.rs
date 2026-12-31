use kumi_core::{
    display_list::DisplayItem,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::MockShaper,
};

#[test]
fn label_limits_across_paragraphs_and_keeps_graphemes() {
    for mode in ["vertical-rl", "horizontal-tb"] {
        for (max, tail, expected) in [
            (1, "ellipsis", "一…"),
            (2, "ellipsis", "一二か\u{3099}…"),
            (2, "clip", "一二か\u{3099}三"),
            (3, "ellipsis", "一二か\u{3099}三四"),
        ] {
            let input=format!("<body style='writing-mode:{mode};--kumi-max-lines:{max};text-overflow:{tail}'><p>一</p><p>二か\u{3099}三四</p></body>");
            let book = XhtmlAdapter.import(&input).unwrap();
            let layout = LayoutEngine::new(MockShaper::new(16.))
                .layout_publication(
                    &book,
                    ViewportSpec {
                        width: 64.,
                        height: 64.,
                    },
                )
                .unwrap();
            let text: String = layout
                .chunks
                .iter()
                .flat_map(|c| &c.items)
                .filter_map(|item| match item {
                    DisplayItem::TextRun { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(text, expected);
        }
    }
}

fn render(css: &str, body: &str, width: f32, height: f32) -> kumi_core::display_list::LayoutResult {
    let book = XhtmlAdapter
        .import(&format!("<body style='{css}'>{body}</body>"))
        .unwrap();
    LayoutEngine::new(MockShaper::new(16.))
        .layout_publication(&book, ViewportSpec { width, height })
        .unwrap()
}

#[test]
fn columns_move_text_and_interaction_together() {
    for vertical in [false, true] {
        let css = if vertical {
            "writing-mode:vertical-rl;column-count:2"
        } else {
            "column-count:2"
        };
        let result = render(
            css,
            "<p>一二三四五六七八九十</p>",
            if vertical { 48. } else { 80. },
            if vertical { 80. } else { 48. },
        );
        let chunk = &result.chunks[0];
        let pos = |r: kumi_core::geometry::Rect| if vertical { r.origin.y } else { r.origin.x };
        assert_eq!(pos(chunk.hit_regions[2].rects[0]), 48.);
        assert_eq!(pos(chunk.accessibility_ranges[2].rects[0]), 48.);
        assert_eq!(pos(chunk.hit_regions[4].rects[0]), 0.);
        assert_eq!(
            if vertical {
                chunk.bounds.size.width
            } else {
                chunk.bounds.size.height
            },
            96.
        );
    }
}

#[test]
fn warichu_uses_two_small_runs_and_one_spoken_note() {
    for css in ["", "writing-mode:vertical-rl"] {
        let result = render(
            css,
            "<p>山<span data-kumi-warichu='true'>やまの名</span>川</p>",
            96.,
            96.,
        );
        let chunk = &result.chunks[0];
        let notes: Vec<_> = chunk
            .items
            .iter()
            .filter_map(|i| match i {
                DisplayItem::TextRun { text, style, .. } if style.font_size == 8. => {
                    Some(text.as_str())
                }
                _ => None,
            })
            .collect();
        assert_eq!(notes, ["やま", "の名"]);
        assert_eq!(
            chunk
                .accessibility_ranges
                .iter()
                .filter(|r| r.label.as_deref() == Some("やまの名"))
                .count(),
            1
        );
    }
}

#[test]
fn words_and_ruby_respect_explicit_constraints() {
    let result = render(
        "word-break:keep-all;font-family:Missing,serif",
        "<p>山ABCD</p>",
        64.,
        96.,
    );
    assert!(
        matches!(&result.chunks[0].items[0],DisplayItem::TextRun{text,style,..} if text=="山" && style.font_family=="Missing,serif")
    );
    let result = render(
        "--kumi-ruby-overhang:0",
        "<p>山<ruby>駅<rt>すてーしょん</rt></ruby>前</p>",
        96.,
        96.,
    );
    assert!(result.chunks[0].items.iter().any(|i|matches!(i,DisplayItem::RubyText{base_rect,ruby_rect,..} if base_rect.size.width==ruby_rect.size.width)));
}

#[test]
fn paired_ruby_preserves_uneven_readings_on_separate_lines() {
    let result = render(
        "",
        "<p><ruby>山<rt>やま</rt>駅<rt>すてーしょん</rt></ruby></p>",
        16.,
        120.,
    );
    let readings: Vec<_> = result.chunks[0]
        .items
        .iter()
        .filter_map(|i| match i {
            DisplayItem::RubyText { ruby_text, .. } => Some(ruby_text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(readings, ["やま", "すてーしょん"]);
}

#[test]
fn epub_cascade_applies_external_and_nested_rules_without_changing_offsets() {
    let source = r##"<html xmlns="http://www.w3.org/1999/xhtml"><head>
 <link rel="stylesheet" href="book.css"/><style>.lead { color:#111111 } p {font-size:14px} #intro {color:#222222} section p.lead {color:#333333!important}</style></head>
 <body><section class="part"><div><p id="intro" class="lead" style="color:#444444">朝</p><p>夜</p></div></section><p>外</p></body></html>"##;
    let book = XhtmlAdapter
        .import_with_stylesheets(source, |name| {
            (name == "book.css")
                .then(|| ".part{font-weight:700} .part p{font-size:1.25em}".to_string())
        })
        .unwrap();
    let result = LayoutEngine::new(MockShaper::new(16.))
        .layout_publication(
            &book,
            ViewportSpec {
                width: 100.,
                height: 100.,
            },
        )
        .unwrap();
    let runs: Vec<_> = result.chunks[0]
        .items
        .iter()
        .filter_map(|item| match item {
            DisplayItem::TextRun {
                text,
                source,
                style,
                ..
            } => Some((
                text.as_str(),
                source.start,
                style.font_size,
                style.font_weight,
                style.color_rgba,
            )),
            _ => None,
        })
        .collect();
    assert_eq!(
        runs[0],
        (
            "朝",
            source.split('朝').next().unwrap().chars().count() as u32,
            20.,
            700,
            0x333333ff
        )
    );
    assert_eq!(runs[1].3, 700);
    assert_eq!(runs[2].3, 400);
    assert_eq!(runs[2].2, 14.);
}
#[test]
fn host_sheet_matches_id_and_class_on_original_xhtml() {
    let input = r##"<kumi-source format="xhtml" sheet="#p{color:#123456}.lead{color:#111111}"/><body><div><p class="lead" id="p">花</p></div></body>"##;
    let book = XhtmlAdapter.import(input).unwrap();
    let layout = LayoutEngine::new(MockShaper::new(16.))
        .layout_publication(
            &book,
            ViewportSpec {
                width: 100.,
                height: 100.,
            },
        )
        .unwrap();
    assert!(
        matches!(&layout.chunks[0].items[0],DisplayItem::TextRun{style,..} if style.color_rgba==0x123456ff)
    );
}

#[test]
fn book_reflows_only_changed_chapter_and_preserves_last_good_layout() {
    use kumi_core::pagination::{PageAddress, PaginatedBook};
    let engine = LayoutEngine::new(MockShaper::new(16.));
    let parse = |s: &str| XhtmlAdapter.import(&format!("<body>{s}</body>")).unwrap();
    let mut book = PaginatedBook::layout(
        &engine,
        &[parse("<p>朝</p>"), parse(""), parse("<p>夜</p>")],
        ViewportSpec {
            width: 64.,
            height: 24.,
        },
    )
    .unwrap();
    assert_eq!(
        book.spread(1, true),
        Some([
            Some(PageAddress {
                chapter: 2,
                page: 0
            }),
            Some(PageAddress {
                chapter: 0,
                page: 0
            })
        ])
    );
    let previous = book.chapter(2).unwrap().layout.chunks.as_ptr();
    book.replace_chapter(&engine, 0, &parse("<p>朝</p><p>昼</p>"))
        .unwrap();
    assert_eq!(book.page_count(), 3);
    assert_eq!(book.page_at(2, 0), Some(2));
    assert_eq!(book.chapter(2).unwrap().layout.chunks.as_ptr(), previous);
    assert!(book
        .replace_chapter(
            &engine,
            0,
            &parse("<table><tr><td>一二三四五六</td></tr></table>")
        )
        .is_err());
    assert_eq!(book.page_count(), 3);
    assert_eq!(book.spread(2, false).unwrap()[1], None);
}

#[test]
fn paged_rows_lists_and_figures_stay_inside_paper() {
    for vertical in [false, true] {
        let css = if vertical {
            "writing-mode:vertical-rl;--kumi-page-extent:72"
        } else {
            "--kumi-page-extent:72"
        };
        let result=render(css,"<p>表</p><table><tbody><tr><th>朝</th><th>昼</th></tr><tr><td>一</td><td>二</td></tr></tbody></table><ul><li>三</li></ul><img width='120' height='400' alt='絵'/>",72.,72.);
        let c = &result.chunks[0];
        assert_eq!(c.accessibility_ranges.len(), 7);
        assert!(c.items.iter().any(|i|matches!(i,DisplayItem::Image{rect,..} if rect.size.width<=72. && rect.size.height<=72.)));
        let axis = |r: kumi_core::geometry::Rect| {
            if vertical {
                72. - r.right()
            } else {
                r.origin.y
            }
        };
        assert_eq!(
            axis(c.hit_regions[1].rects[0]),
            axis(c.hit_regions[2].rects[0])
        );
        assert_eq!(axis(c.hit_regions[5].rects[0]), 72.);
    }
}

#[test]
fn footnote_moves_to_trailing_edge_with_hit_target() {
    for (css, vertical) in [
        ("--kumi-page-extent:96", false),
        ("writing-mode:vertical-rl;--kumi-page-extent:96", true),
    ] {
        let result = render(
            css,
            "<p>本文</p><aside role='doc-footnote'><p>脚注</p></aside><p>続き</p>",
            96.,
            96.,
        );
        let c = &result.chunks[0];
        let axis = |r: kumi_core::geometry::Rect| {
            if vertical {
                96. - r.right()
            } else {
                r.origin.y
            }
        };
        assert_eq!(axis(c.accessibility_ranges[1].rects[0]), 72.);
        assert_eq!(axis(c.hit_regions[1].rects[0]), 72.);
        assert_eq!(axis(c.hit_regions[2].rects[0]), 96.);
    }
}

#[test]
fn caption_is_imported_once_even_for_linked_figures() {
    let result = render(
        "",
        r#"<figure><a href="image"><img src="image.png" width="16" height="16"/></a><figcaption>説明</figcaption></figure>"#,
        240.,
        240.,
    );
    let chunk = &result.chunks[0];
    assert_eq!(
        chunk
            .items
            .iter()
            .filter(|i| matches!(i, DisplayItem::Image { .. }))
            .count(),
        1
    );
    assert_eq!(
        chunk
            .items
            .iter()
            .filter(|i| matches!(i,DisplayItem::TextRun{text,..} if text=="説明"))
            .count(),
        1
    );
    assert_eq!(
        chunk
            .accessibility_ranges
            .iter()
            .filter(|r| r.label.as_deref() == Some("説明"))
            .count(),
        1
    );
}

#[test]
fn line_limits_precede_page_padding_and_column_count() {
    for css in ["--kumi-page-extent:96", "column-count:2"] {
        let result = render(
            &format!("--kumi-max-lines:1;{css}"),
            "<p>一二三四五六七八</p>",
            64.,
            96.,
        );
        assert_eq!(result.chunks[0].bounds.size.height, 24.);
        assert!(
            matches!(result.chunks[0].items.last(),Some(DisplayItem::TextRun{text,..}) if text=="…")
        );
    }
    let source = XhtmlAdapter
        .import("<body style='--kumi-max-lines:1'><p>一二</p></body>")
        .unwrap();
    let result = LayoutEngine::new(MockShaper::new(16.))
        .layout_chapter(
            &source,
            ViewportSpec {
                width: 16.,
                height: 96.,
            },
        )
        .unwrap();
    assert_eq!(result.pages[0].line_count, 1);
}

#[test]
fn linked_notes_are_spoken_once_in_context() {
    let result = render(
        "",
        "<p><a href='target'>前<span data-kumi-warichu='true'>明治初期</span>後</a></p>",
        200.,
        100.,
    );
    let labels = &result.chunks[0].accessibility_ranges;
    assert_eq!(labels.len(), 1);
    assert_eq!(labels[0].label.as_deref(), Some("前明治初期後"));
    assert!(labels[0].action_id.is_some());
}

#[test]
fn label_shares_line_budget_with_lists_quotes_notes_and_table_cells() {
    use kumi_core::{model::Block, source::SourceRange};
    for mode in ["vertical-rl", "horizontal-tb"] {
        for (body, limit, expected, markers) in [
            ("<ul><li>一</li><li>二</li></ul>", 1, "一…", 1),
            ("<ul><li>一</li><li>二</li></ul><p>三</p>", 2, "一二…", 2),
            ("<ul><li>一</li><li>二</li></ul>", 2, "一二", 2),
            (
                "<p>一</p><aside role='doc-footnote'>二</aside><p>三</p>",
                2,
                "一二…",
                0,
            ),
            ("<p>引用一</p><p>二</p>", 1, "引用一…", 0),
            (
                "<table><tr><td>一</td><td>二三四五</td></tr></table><p>六</p>",
                1,
                "一二三…",
                0,
            ),
            (
                "<table><tr><td>一</td><td>二</td></tr></table><p>三</p>",
                2,
                "一二三",
                0,
            ),
        ] {
            let mut book = XhtmlAdapter.import(&format!(
                "<body style='writing-mode:{mode};--kumi-max-lines:{limit};text-overflow:ellipsis'>{body}</body>"
            )).unwrap();
            if body.contains("引用") {
                let section = &mut book.sections[0];
                section.blocks = vec![Block::BlockQuote {
                    blocks: std::mem::take(&mut section.blocks),
                    source: SourceRange::new(0, 100),
                }];
            }
            let result = LayoutEngine::new(MockShaper::new(16.))
                .layout_publication(
                    &book,
                    ViewportSpec {
                        width: 96.,
                        height: 96.,
                    },
                )
                .unwrap();
            let mut text = String::new();
            let mut count = 0;
            for item in result.chunks.iter().flat_map(|c| &c.items) {
                match item {
                    DisplayItem::TextRun { text: part, .. } => text.push_str(part),
                    DisplayItem::ListMarker { .. } => count += 1,
                    _ => (),
                }
            }
            assert_eq!((text.as_str(), count), (expected, markers), "{mode} {body}");
        }
    }
}
