use kumi_core::{
    display_list::DisplayItem,
    geometry::Rect,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::MockShaper,
    style::WritingMode,
};

#[path = "support/ink.rs"]
mod ink;

const STORY: &str = include_str!("../../../examples/native/fixtures/novel.xhtml");
const EPS: f32 = 0.001;

#[test]
fn novel_keeps_reading_order_and_clearance_when_reflowed() {
    // インポート時の脱落も検出できるよう、期待値は原文から独立に取り出す。
    let xml = roxmltree::Document::parse(STORY).unwrap();
    let expected: String = xml
        .descendants()
        .filter(|n| n.has_tag_name("p"))
        .flat_map(|p| p.descendants())
        .filter(|n| n.is_text() && !n.ancestors().any(|a| a.has_tag_name("rt")))
        .filter_map(|n| n.text())
        .collect();
    for mode in [WritingMode::HorizontalTb, WritingMode::VerticalRl] {
        for (width, height) in [(320., 568.), (390., 844.), (844., 390.), (768., 1024.)] {
            for font in [12., 16., 22.] {
                check(mode, ViewportSpec { width, height }, font, &expected);
            }
        }
    }
}

fn check(mode: WritingMode, viewport: ViewportSpec, font: f32, expected: &str) {
    let case = format!("{mode:?} {viewport:?} font={font}");
    let vertical = mode == WritingMode::VerticalRl;
    let mut book = XhtmlAdapter.import(STORY).unwrap();
    let style = &mut book.sections[0].style;
    style.writing_mode = mode;
    style.font_size = font;
    style.line_height = font * 1.5;
    let layout = LayoutEngine::new(MockShaper::new(font))
        .layout_publication(&book, viewport)
        .unwrap();
    let mut boxes: Vec<Rect> = vec![];
    let mut runs = vec![];
    let mut readings = vec![];
    let mut tcy = 0;
    for chunk in &layout.chunks {
        for item in &chunk.items {
            let rect = match item {
                DisplayItem::TextRun { text, rect, .. }
                | DisplayItem::TateChuYoko { text, rect, .. } => {
                    if matches!(item, DisplayItem::TateChuYoko { .. }) {
                        assert_eq!(text, "12");
                        tcy += 1;
                    }
                    let (line, offset) = if vertical {
                        (-rect.origin.x, rect.origin.y)
                    } else {
                        (rect.origin.y, rect.origin.x)
                    };
                    runs.push((line, offset, text.as_str()));
                    ink::ink_box(text, *rect, font, vertical)
                }
                DisplayItem::RubyText {
                    ruby_text,
                    ruby_rect,
                    ..
                } => {
                    readings.push(ruby_text.as_str());
                    *ruby_rect
                }
                _ => continue,
            };
            let b = chunk.bounds;
            // スクロール方向だけは画面外に続くため、行の進む方向の端を検査する。
            if vertical {
                assert!(
                    rect.origin.y >= -EPS && rect.bottom() <= viewport.height + EPS,
                    "{case} {rect:?}"
                );
            } else {
                assert!(
                    rect.origin.x >= -EPS && rect.right() <= viewport.width + EPS,
                    "{case} {rect:?}"
                );
            }
            assert!(
                rect.size.width > 0.
                    && rect.size.height > 0.
                    && rect.origin.x >= b.origin.x - EPS
                    && rect.origin.y >= b.origin.y - EPS
                    && rect.right() <= b.right() + EPS
                    && rect.bottom() <= b.bottom() + EPS,
                "{case} {rect:?} outside {b:?}"
            );
            for r in &boxes {
                let dx = r.right().min(rect.right()) - r.origin.x.max(rect.origin.x);
                let dy = r.bottom().min(rect.bottom()) - r.origin.y.max(rect.origin.y);
                assert!(dx.min(dy) <= EPS, "{case} overlap {r:?} {rect:?}");
            }
            boxes.push(rect);
        }
    }
    // 縦中横は本文と別に出力されるため、実際の配置順で読み直す。
    runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    for line in runs.chunk_by(|a, b| a.0 == b.0) {
        assert!(
            !line[0].2.starts_with(['。', '、', '」']) && !line.last().unwrap().2.ends_with('「'),
            "{case} {line:?}"
        );
    }
    assert_eq!(
        runs.iter().map(|r| r.2).collect::<String>(),
        expected,
        "{case}"
    );
    assert_eq!(readings, ["みお", "さび"], "{case}");
    assert_eq!(tcy, 1, "{case}");
}

#[test]
fn oversized_ruby_wraps_without_losing_text_or_changing_pitch() {
    for mode in [WritingMode::HorizontalTb, WritingMode::VerticalRl] {
        for (base, reading, cells) in [
            ("東海道新幹線", "とうかいどうしんかんせん", 4),
            ("五月雨", "さみだれ", 2),
            ("東京駅八重洲口", "やえす", 2),
            ("薔薇", "は\u{3099}ら", 1),
            ("赤城", "あかき\u{3099}", 1),
            ("おか\u{3099}わ", "おがわ", 2),
        ] {
            let input = format!(
                "<html><body><p>次は<ruby>{base}<rt>{reading}</rt></ruby>です</p></body></html>"
            );
            let mut book = XhtmlAdapter.import(&input).unwrap();
            book.sections[0].style.writing_mode = mode;
            let size = cells as f32 * 16.;
            let layout = LayoutEngine::new(MockShaper::new(16.))
                .layout_publication(
                    &book,
                    ViewportSpec {
                        width: size,
                        height: size,
                    },
                )
                .unwrap();
            let mut text = String::new();
            let mut annotations = String::new();
            let mut previous = None;
            let vertical = mode == WritingMode::VerticalRl;
            for item in layout.chunks.iter().flat_map(|chunk| &chunk.items) {
                let rect = match item {
                    DisplayItem::TextRun {
                        text: part, rect, ..
                    } => {
                        assert!(!part.starts_with('\u{3099}'));
                        text.push_str(part);
                        let pos = if vertical {
                            -rect.origin.x
                        } else {
                            rect.origin.y
                        };
                        if let Some(last) = previous {
                            assert_eq!(pos - last, 24.);
                        }
                        previous = Some(pos);
                        rect
                    }
                    DisplayItem::RubyText {
                        base_rect,
                        ruby_rect,
                        ruby_text,
                        ..
                    } => {
                        assert!(!ruby_text.is_empty());
                        assert!(!ruby_text.starts_with('\u{3099}'));
                        annotations.push_str(ruby_text);
                        if vertical {
                            assert_eq!(base_rect.right(), ruby_rect.origin.x);
                            assert_eq!(base_rect.origin.y, ruby_rect.origin.y);
                            assert_eq!(base_rect.size.height, ruby_rect.size.height);
                        } else {
                            assert_eq!(base_rect.origin.y, ruby_rect.bottom());
                            assert_eq!(base_rect.origin.x, ruby_rect.origin.x);
                            assert_eq!(base_rect.size.width, ruby_rect.size.width);
                        }
                        ruby_rect
                    }
                    _ => continue,
                };
                let end = if vertical {
                    rect.bottom()
                } else {
                    rect.right()
                };
                assert!(end <= size + EPS, "{mode:?} {base} {rect:?} > {size}");
            }
            assert_eq!(text, format!("次は{base}です"));
            assert_eq!(annotations, reading);
            let labels: String = layout
                .chunks
                .iter()
                .flat_map(|chunk| &chunk.accessibility_ranges)
                .filter_map(|range| range.label.as_deref())
                .collect();
            assert_eq!(labels, text);
        }
    }
}

#[test]
fn long_readings_share_clearance_without_touching_other_readings() {
    let input = "<html><body><p>あ<ruby>志<rt>こころざし</rt></ruby>の<ruby>趣<rt>おもむき</rt></ruby>を</p></body></html>";
    for vertical in [false, true] {
        let mut book = XhtmlAdapter.import(input).unwrap();
        if vertical {
            book.sections[0].style.writing_mode = WritingMode::VerticalRl;
        }
        let layout = LayoutEngine::new(MockShaper::new(16.))
            .layout_publication(
                &book,
                ViewportSpec {
                    width: 96.,
                    height: 96.,
                },
            )
            .unwrap();
        let mut last = 0.;
        let mut count = 0;
        for item in &layout.chunks[0].items {
            if let DisplayItem::RubyText {
                base_rect,
                ruby_rect,
                ..
            } = item
            {
                let span = |r: &Rect| {
                    if vertical {
                        (r.origin.y, r.bottom())
                    } else {
                        (r.origin.x, r.right())
                    }
                };
                let (start, end) = span(ruby_rect);
                let (a, b) = span(base_rect);
                assert!(end - start > b - a && start >= last && end <= 80.);
                assert_eq!(start + end, a + b);
                last = end;
                count += 1;
            }
        }
        assert_eq!(count, 2);
    }
}

#[test]
fn formatted_chapter_keeps_the_full_thousand_characters_and_line_rules() {
    let chapter = include_str!("../../../examples/native/fixtures/chapter.xhtml");
    let xml = roxmltree::Document::parse(chapter).unwrap();
    let expected: String = xml
        .descendants()
        .filter(|n| {
            n.is_text()
                && n.ancestors().any(|p| p.has_tag_name("p"))
                && !n.ancestors().any(|p| p.has_tag_name("rt"))
        })
        .filter_map(|n| n.text())
        .collect();
    assert_eq!(expected.chars().count(), 1000);
    for mode in [WritingMode::VerticalRl, WritingMode::HorizontalTb] {
        for width in [112., 175., 344.] {
            let mut book = XhtmlAdapter.import(chapter).unwrap();
            book.sections[0].style.writing_mode = mode;
            let layout = LayoutEngine::new(MockShaper::new(16.))
                .layout_publication(
                    &book,
                    ViewportSpec {
                        width,
                        height: width,
                    },
                )
                .unwrap();
            let mut runs = vec![];
            for item in layout.chunks.iter().flat_map(|c| &c.items) {
                if let DisplayItem::TextRun { text, rect, .. }
                | DisplayItem::TateChuYoko { text, rect, .. } = item
                {
                    let vertical = mode == WritingMode::VerticalRl;
                    let rect = ink::ink_box(text, *rect, 16., vertical);
                    let (line, offset, end) = if vertical {
                        (-rect.origin.x, rect.origin.y, rect.bottom())
                    } else {
                        (rect.origin.y, rect.origin.x, rect.right())
                    };
                    assert!(end <= width + EPS);
                    runs.push((line, offset, text.as_str()));
                }
            }
            runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
            assert_eq!(runs.iter().map(|r| r.2).collect::<String>(), expected);
        }
    }
}

#[test]
fn questions_exclamations_iteration_marks_and_quotes_stay_with_their_neighbors() {
    for symbol in ["！", "？", "・", "々", "：", "”"] {
        let book = XhtmlAdapter
            .import(&format!("<html><body><p>一言{symbol}次</p></body></html>"))
            .unwrap();
        let layout = LayoutEngine::new(MockShaper::new(16.))
            .layout_publication(
                &book,
                ViewportSpec {
                    width: 32.,
                    height: 96.,
                },
            )
            .unwrap();
        for item in &layout.chunks[0].items {
            if let DisplayItem::TextRun { text, .. } = item {
                assert!(!text.starts_with(symbol), "{text}");
            }
        }
    }
}
