use kumi_core::{
    display_list::DisplayItem,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    pagination::PaginatedChapter,
    shaping::MockShaper,
    style::WritingMode,
};

fn paginate(body: &str, vertical: bool, lines: usize) -> PaginatedChapter {
    let mut chapter = XhtmlAdapter
        .import(&format!("<html><body>{body}</body></html>"))
        .unwrap();
    let capacity = (lines * 24) as f32;
    let viewport = if vertical {
        chapter.sections[0].style.writing_mode = WritingMode::VerticalRl;
        ViewportSpec {
            width: capacity,
            height: 64.0,
        }
    } else {
        ViewportSpec {
            width: 64.0,
            height: capacity,
        }
    };
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    let pages = engine.layout_chapter(&chapter, viewport).unwrap();
    assert_eq!(
        pages.layout,
        engine.layout_publication(&chapter, viewport).unwrap()
    );
    pages
}

#[test]
fn headings_and_short_paragraphs_stay_together() {
    for vertical in [true, false] {
        let chapter = paginate(
            "<p>一二三四五六七八</p><h2>続き</h2><p>九十</p>",
            vertical,
            3,
        );
        assert_eq!(
            chapter
                .pages
                .iter()
                .map(|p| p.line_count)
                .collect::<Vec<_>>(),
            [2, 2]
        );
        assert_eq!(chapter.page_at(0), Some(0));
        assert_eq!(chapter.page_at(chapter.pages[1].source.start), Some(1));
        assert_eq!(chapter.page_at(u32::MAX), Some(1));
        let pair = paginate("<p>一二三四五六七八九十十一十二十三</p>", vertical, 3);
        assert_eq!(
            pair.pages.iter().map(|p| p.line_count).collect::<Vec<_>>(),
            [2, 2]
        );
        let (a, b) = (pair.pages[0].clip, pair.pages[1].clip);
        if vertical {
            assert_eq!(a.origin.x, b.right());
        } else {
            assert_eq!(a.bottom(), b.origin.y);
        }
        // 一行しか入らない場合にも欠落や無限ループを起こさない。
        let one = paginate("<h2>題</h2><p>一二三四五六七八</p>", vertical, 1);
        assert_eq!(one.pages.len(), 3);
        assert_eq!(paginate("", vertical, 2).page_at(0), None);
    }
}

#[test]
fn page_boundary_keeps_small_kana_and_quotes_with_their_neighbors() {
    for vertical in [true, false] {
        for tail in ["ヶ", "ヵ", "〻", "〟", "％"] {
            let body = format!("<p>一二三四{tail}五六</p>");
            let chapter = paginate(&body, vertical, 1);
            let texts: Vec<_> = chapter.layout.chunks[0]
                .items
                .iter()
                .filter_map(|item| match item {
                    DisplayItem::TextRun { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(texts[0], "一二三");
            assert_eq!(texts.concat(), format!("一二三四{tail}五六"));
        }
    }
}

#[test]
fn invalid_or_unrepresentable_chapters_fail_explicitly() {
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    for (input, height) in [
        ("<body><p>文字</p></body>", 12.),
        ("<body><p>文字</p></body>", f32::NAN),
        (
            "<body><table><tr><td>一二三四五六七八九十十一</td><td>二</td></tr></table></body>",
            30.,
        ),
    ] {
        let book = XhtmlAdapter.import(input).unwrap();
        assert!(engine
            .layout_chapter(
                &book,
                ViewportSpec {
                    width: 320.,
                    height
                }
            )
            .is_err());
    }
}

#[test]
fn styled_headings_share_the_page_with_body_and_can_start_a_new_page() {
    for vertical in [false, true] {
        let chapter = paginate(
            "<style>h2{font-size:1.25em;font-weight:bold;text-indent:1em;line-height:1.5;\
             margin-block-start:1em;margin-block-end:0.5em;break-before:page}</style>\
             <p>前</p><h2>章</h2><p>後</p><h2>次</h2><p>末</p>",
            vertical,
            12,
        );
        assert_eq!(
            chapter
                .pages
                .iter()
                .map(|p| p.line_count)
                .collect::<Vec<_>>(),
            [1, 2, 2]
        );
        let runs: Vec<_> = chapter
            .layout
            .chunks
            .iter()
            .flat_map(|c| &c.items)
            .filter_map(|item| {
                if let DisplayItem::TextRun { style, rect, .. } = item {
                    Some((
                        style.font_size,
                        style.font_weight,
                        if vertical {
                            288. - rect.right()
                        } else {
                            rect.origin.y
                        },
                        if vertical {
                            rect.origin.y
                        } else {
                            rect.origin.x
                        },
                    ))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(runs[1], (20., 700, 44., 20.));
        assert_eq!(runs[2], (16., 400, 84., 0.));
    }
}

#[test]
fn page_ranges_match_the_paged_scroll_layout() {
    use kumi_core::pagination::{BookIndex, PaginatedBook};
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    for vertical in [false, true] {
        for columns in [1, 2, 3] {
            let size = if vertical { (72., 304.) } else { (304., 72.) };
            let viewport = ViewportSpec {
                width: size.0,
                height: size.1,
            };
            let mode = if vertical {
                "vertical-rl"
            } else {
                "horizontal-tb"
            };
            let chapter = {
                let body = "<p>雨の停車場で傘を待つ人がいた。</p>".repeat(24);
                XhtmlAdapter
                    .import(&format!(
                        "<html><head><style>body{{writing-mode:{mode};column-count:{columns};\
                         column-gap:1em;--kumi-page-extent:72}}</style></head><body>{body}</body></html>"
                    ))
                    .unwrap()
            };
            let pages = engine.layout_chapter_pages(&chapter, viewport).unwrap();
            assert!(pages.sources.len() > 2);
            assert_eq!(pages.writing_mode == WritingMode::VerticalRl, vertical);
            // 端末の表示部品はページ寸法の倍数だけスクロールする。その紙面に現れる本文が、
            // 番号の計算に使う原文範囲と一致しなければ、別のページを開いてしまう。
            let shown = engine.layout_publication(&chapter, viewport).unwrap();
            for item in shown.chunks.iter().flat_map(|chunk| &chunk.items) {
                let DisplayItem::TextRun { source, rect, .. } = item else {
                    continue;
                };
                let start = if vertical {
                    size.0 - rect.right()
                } else {
                    rect.origin.y
                };
                let page = ((start + 0.01) / 72.) as usize;
                let range = pages.sources[page];
                assert!(
                    range.start <= source.start && source.end <= range.end,
                    "{mode} {columns} {source:?} {range:?}"
                );
            }
            if columns == 1 {
                let book =
                    PaginatedBook::layout(&engine, &[chapter.clone(), chapter], viewport).unwrap();
                let mut index = BookIndex::default();
                assert!(!index.set_chapter(1, pages.clone()));
                assert!(index.set_chapter(0, pages.clone()) && index.set_chapter(1, pages));
                assert_eq!(index.page_count(), book.page_count());
                for number in 0..=book.page_count() {
                    assert_eq!(index.address(number), book.address(number));
                }
            }
        }
    }
}

#[test]
fn saving_a_page_with_a_shared_source_range_does_not_move_forward() {
    use kumi_core::{
        pagination::{BookIndex, ChapterPages},
        source::SourceRange,
    };
    let mut index = BookIndex::default();
    index.set_chapter(
        0,
        ChapterPages {
            writing_mode: WritingMode::HorizontalTb,
            sources: [(0, 10), (10, 90), (10, 90), (10, 90), (90, 95)]
                .map(|(start, end)| SourceRange::new(start, end))
                .to_vec(),
        },
    );
    assert_eq!(index.page_at(0, 10), Some(1));
    assert_eq!(index.page_at(0, 50), Some(1));
    assert_eq!(index.page_at(0, 90), Some(4));
    assert_eq!(index.page_at(0, u32::MAX), Some(4));
}

#[test]
fn separators_take_one_line_and_move_with_the_page() {
    for vertical in [false, true] {
        let chapter = paginate("<p>前</p><hr/><p>後</p><hr/>", vertical, 2);
        let lines: Vec<_> = chapter.pages.iter().map(|page| page.line_count).collect();
        assert_eq!(lines, [2, 2]);
        for (index, page) in chapter.pages.iter().enumerate() {
            let rules = chapter
                .layout
                .chunks
                .iter()
                .flat_map(|chunk| &chunk.items)
                .filter(|item| match item {
                    DisplayItem::Rule { rect, .. } if vertical => {
                        rect.origin.x >= page.clip.origin.x && rect.right() <= page.clip.right()
                    }
                    DisplayItem::Rule { rect, .. } => {
                        rect.origin.y >= page.clip.origin.y && rect.bottom() <= page.clip.bottom()
                    }
                    _ => false,
                })
                .count();
            assert_eq!(rules, 1, "page {index}");
        }
    }
}

#[test]
fn oversized_tables_can_fall_back_to_paragraphs() {
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    let long = "雨".repeat(40);
    for direction in ["horizontal-tb", "vertical-rl"] {
        for (cells, side) in [(2, 96.), (12, 160.)] {
            let row = format!("<td>{long}</td>").repeat(cells);
            let body = |rule: &str| {
                let source = format!(
                    "<body style='writing-mode:{direction};{rule}'><p>前</p>\
                     <table><tr>{row}</tr></table><p>後</p></body>"
                );
                XhtmlAdapter.import(&source).unwrap()
            };
            let viewport = ViewportSpec {
                width: side,
                height: side,
            };
            assert!(engine.layout_chapter(&body(""), viewport).is_err());
            let chapter = body("--kumi-oversized-table:stack");
            let paged = engine.layout_chapter(&chapter, viewport).unwrap();
            let pages = engine.layout_chapter_pages(&chapter, viewport).unwrap();
            assert!(engine.layout_publication(&chapter, viewport).is_ok());
            assert_eq!(pages.sources.len(), paged.pages.len());
            let text: String = paged
                .layout
                .chunks
                .iter()
                .flat_map(|chunk| &chunk.items)
                .filter_map(|item| match item {
                    DisplayItem::TextRun { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(text, format!("前{}後", long.repeat(cells)));
        }
    }
}

#[test]
fn chained_and_nested_tables_can_fall_back_to_paragraphs() {
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    let viewport = ViewportSpec {
        width: 160.,
        height: 160.,
    };
    // 二列の結合が一行ずつずれて続くため、表全体が分けられない一つのまとまりになる。
    let chain: String = (0..30)
        .map(|n| {
            let first = if n == 0 { "<td>頭</td>" } else { "" };
            format!("<tr>{first}<td rowspan='2'>第{n}</td></tr>")
        })
        .collect();
    // 入れ子の内側だけが収まらない場合も、外側と一緒に並べ直す。
    let nested = format!(
        "<tr><td>外</td><td><table><tr>{}</tr></table></td></tr>",
        "<td>内</td>".repeat(12)
    );
    for (rows, words) in [
        (
            chain,
            std::iter::once("頭".to_string())
                .chain((0..30).map(|n| format!("第{n}")))
                .collect::<String>(),
        ),
        (nested, format!("外{}", "内".repeat(12))),
    ] {
        for direction in ["horizontal-tb", "vertical-rl"] {
            let body = |rule: &str| {
                let source = format!(
                    "<body style='writing-mode:{direction};{rule}'>\
                     <table><caption>題</caption>{rows}</table></body>"
                );
                XhtmlAdapter.import(&source).unwrap()
            };
            assert!(engine.layout_chapter(&body(""), viewport).is_err());
            let chapter = body("--kumi-oversized-table:stack");
            let paged = engine.layout_chapter(&chapter, viewport).unwrap();
            let pages = engine.layout_chapter_pages(&chapter, viewport).unwrap();
            assert_eq!(pages.sources.len(), paged.pages.len());
            let text: String = paged
                .layout
                .chunks
                .iter()
                .flat_map(|chunk| &chunk.items)
                .filter_map(|item| match item {
                    DisplayItem::TextRun { text, .. } => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(text, format!("題{words}"));
        }
    }
}

#[test]
fn only_sections_that_allow_it_lose_their_table_layout() {
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    let section = |rule: &str, cells: usize| {
        let row = "<td>雨</td>".repeat(cells);
        let source = format!("<body style='{rule}'><table><tr>{row}</tr></table></body>");
        XhtmlAdapter.import(&source).unwrap().sections.remove(0)
    };
    let viewport = ViewportSpec {
        width: 96.,
        height: 96.,
    };
    let layout = |sections| {
        let mut book = XhtmlAdapter.import("<body/>").unwrap();
        book.sections = sections;
        engine.layout_publication(&book, viewport)
    };
    let stack = "--kumi-oversized-table:stack";
    // 許可していない表が収まらなければ、別のセクションの許可で崩さずに失敗を返す。
    assert!(layout(vec![section(stack, 2), section("", 12)]).is_err());
    // 許可した表だけを並べ直し、収まる表の列は残す。
    let result = layout(vec![section(stack, 12), section("", 2)]).unwrap();
    let mut origins: Vec<_> = result
        .chunks
        .iter()
        .flat_map(|chunk| &chunk.items)
        .filter_map(|item| match item {
            DisplayItem::TextRun { rect, .. } => Some(rect.origin.x),
            _ => None,
        })
        .collect();
    let last = origins.split_off(12);
    assert!(origins.iter().all(|x| *x == origins[0]));
    assert!(last.len() == 2 && last[0] != last[1]);
}
