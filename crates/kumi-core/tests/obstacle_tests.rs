//! 囲み記事や写真のような場所をよけて、本文を組めることを確かめる。

use kumi_core::{
    display_list::DisplayItem,
    geometry::Rect,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    model::Publication,
    pagination::PaginatedChapter,
    shaping::MockShaper,
};

const EM: f32 = 16.;
const LINE: f32 = 28.;
/// 一行の長さと、行の進む向きの長さ。
const PAGE: (f32, f32) = (EM * 20., LINE * 10.);

fn chapter(body: &str, vertical: bool) -> Publication {
    let mode = if vertical {
        "vertical-rl"
    } else {
        "horizontal-tb"
    };
    XhtmlAdapter
        .import(&format!(
            "<html><head><style>body{{writing-mode:{mode};font-size:{EM}px;line-height:1.75;text-align:justify;text-indent:1em}}\
             h2{{font-size:1.25em}}</style></head><body>{body}</body></html>"
        ))
        .unwrap()
}

/// 行の向きと、行の進む向きで書いた範囲を、紙面の長方形にする。
fn frame(vertical: bool, along: (f32, f32), across: (f32, f32)) -> Rect {
    let (length, thick) = (along.1 - along.0, across.1 - across.0);
    if vertical {
        Rect::new(PAGE.1 - across.1, along.0, thick, length)
    } else {
        Rect::new(along.0, across.0, length, thick)
    }
}

fn compose(body: &str, vertical: bool, frames: &[Vec<Rect>]) -> PaginatedChapter {
    let viewport = if vertical {
        ViewportSpec {
            width: PAGE.1,
            height: PAGE.0,
        }
    } else {
        ViewportSpec {
            width: PAGE.0,
            height: PAGE.1,
        }
    };
    LayoutEngine::new(MockShaper::new(EM))
        .layout_chapter_around(&chapter(body, vertical), viewport, frames, &mut vec![])
        .unwrap()
}

/// ページごとの、文字の帯と文字。位置はページの左上から測る。
fn runs(pages: &PaginatedChapter, vertical: bool) -> Vec<Vec<(Rect, String)>> {
    let items: Vec<_> = pages.layout.chunks.iter().flat_map(|c| &c.items).collect();
    let mut found = 0;
    let result = pages
        .pages
        .iter()
        .map(|page| {
            let inside = |rect: &Rect| {
                let (x, y) = (
                    rect.origin.x + rect.size.width / 2.,
                    rect.origin.y + rect.size.height / 2.,
                );
                if vertical {
                    x > page.clip.origin.x && x < page.clip.right()
                } else {
                    y > page.clip.origin.y && y < page.clip.bottom()
                }
            };
            let runs: Vec<_> = items
                .iter()
                .filter_map(|item| match item {
                    DisplayItem::TextRun {
                        rect, text, style, ..
                    } if inside(rect) => {
                        let size = style.font_size;
                        let (x, y) = (rect.origin.x, rect.origin.y);
                        let ink = if vertical {
                            let left = PAGE.1 - page.clip.right();
                            let x = x + left + (rect.size.width - size) / 2.;
                            Rect::new(x, y, size, rect.size.height)
                        } else {
                            let y = y - page.clip.origin.y + (rect.size.height - size) / 2.;
                            Rect::new(x, y, rect.size.width, size)
                        };
                        Some((ink, text.clone()))
                    }
                    _ => None,
                })
                .collect();
            found += runs.len();
            runs
        })
        .collect();
    let all = items
        .iter()
        .filter(|item| matches!(item, DisplayItem::TextRun { .. }));
    assert_eq!(found, all.count(), "どのページにも入らない行がある");
    result
}

fn overlaps(a: &Rect, b: &Rect) -> bool {
    let gap = 0.1;
    a.origin.x < b.right() - gap
        && b.origin.x < a.right() - gap
        && a.origin.y < b.bottom() - gap
        && b.origin.y < a.bottom() - gap
}

fn article() -> (String, String) {
    let sentence = "図書館の夜間開館は、仕事の帰りに本を借りたいという声から始まりました。";
    let mut body = String::new();
    let mut text = String::new();
    for index in 0..14 {
        if index % 5 == 2 {
            body += "<h2>利用の移り変わり</h2>";
            text += "利用の移り変わり";
        }
        let paragraph = sentence.repeat(1 + index % 4);
        body += &format!("<p>{paragraph}</p>");
        text += &paragraph;
    }
    (body, text)
}

#[test]
fn body_flows_around_frames_without_losing_text() {
    let (body, text) = article();
    for vertical in [false, true] {
        let frame = |along, across| frame(vertical, along, across);
        let (line, page) = PAGE;
        let layouts = [
            vec![vec![frame((line * 0.6, line), (0., page * 0.4))]],
            vec![vec![frame((0., line), (page * 0.3, page * 0.6))]],
            vec![
                vec![],
                vec![frame((0., line * 0.4), (page * 0.5, page))],
                vec![
                    frame((line * 0.3, line * 0.6), (0., page * 0.5)),
                    frame((0., line), (page * 0.8, page)),
                ],
                vec![frame((0., line), (0., page * 0.35))],
            ],
            // ページのすべてをふさぐ。
            vec![vec![], vec![frame((-9., line + 9.), (-9., page + 9.))]],
        ];
        for frames in layouts {
            let pages = compose(&body, vertical, &frames);
            let runs = runs(&pages, vertical);
            let kept: String = runs.iter().flatten().map(|run| run.1.as_str()).collect();
            assert_eq!(kept, text);
            for (index, runs) in runs.iter().enumerate() {
                for (ink, text) in runs {
                    let across = if vertical {
                        (PAGE.1 - ink.right(), PAGE.1 - ink.origin.x)
                    } else {
                        (ink.origin.y, ink.bottom())
                    };
                    assert!(
                        across.0 > -0.1 && across.1 < page + 0.1,
                        "{index}: {text} {ink:?}"
                    );
                    for frame in frames.get(index).into_iter().flatten() {
                        assert!(!overlaps(ink, frame), "{index}: {text} {ink:?} {frame:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_covered_page_is_empty_and_the_body_continues() {
    let (body, _) = article();
    let cover = frame(false, (0., PAGE.0), (0., PAGE.1));
    let pages = compose(&body, false, &[vec![cover]]);
    assert_eq!(pages.pages[0].line_count, 0);
    assert_eq!(pages.pages[1].source.start, pages.pages[0].source.start);
    let plain = compose(&body, false, &[]);
    assert_eq!(pages.pages.len(), plain.pages.len() + 1);
    assert_eq!(pages.pages[1].line_count, plain.pages[0].line_count);
}

#[test]
fn lines_beside_a_frame_are_justified_to_its_edge() {
    let (body, _) = article();
    let wide = frame(false, (EM * 12., PAGE.0), (0., PAGE.1));
    let pages = compose(&body, false, &[vec![wide]]);
    let runs = runs(&pages, false);
    let full = runs[0]
        .iter()
        .filter(|run| (run.0.right() - EM * 12.).abs() < 0.1);
    assert!(full.count() >= 5);
}

#[test]
fn figures_move_past_frames() {
    let body = "<p>前の文章です。</p><figure><img src=\"a\" width=\"320\" height=\"80\"/></figure><p>後の文章です。</p>";
    for vertical in [false, true] {
        let body = if vertical {
            body.replace("width=\"320\" height=\"80\"", "width=\"80\" height=\"320\"")
        } else {
            body.into()
        };
        let box_ = frame(vertical, (0., 60.), (LINE * 2., LINE * 4.));
        let pages = compose(&body, vertical, &[vec![box_]]);
        let image = pages.layout.chunks[0]
            .items
            .iter()
            .find_map(|item| match item {
                DisplayItem::Image { rect, .. } => Some(*rect),
                _ => None,
            });
        let rect = image.unwrap();
        let start = if vertical {
            PAGE.1 - rect.right()
        } else {
            rect.origin.y
        };
        assert_eq!(start, LINE * 4.);
        assert_eq!(pages.pages.len(), 1);
    }
}

#[test]
fn no_frames_is_the_same_as_before() {
    let (body, _) = article();
    let chapter = chapter(&body, false);
    let viewport = ViewportSpec {
        width: PAGE.0,
        height: PAGE.1,
    };
    let engine = LayoutEngine::new(MockShaper::new(EM));
    let plain = engine.layout_chapter(&chapter, viewport).unwrap();
    let around = engine
        .layout_chapter_around(&chapter, viewport, &[vec![], vec![]], &mut vec![])
        .unwrap();
    assert_eq!(plain.layout, around.layout);
    assert_eq!(plain.pages, around.pages);
}

#[test]
fn known_pages_give_the_same_result() {
    let (body, _) = article();
    let chapter = chapter(&body.repeat(4), false);
    let viewport = ViewportSpec {
        width: PAGE.0,
        height: PAGE.1,
    };
    let engine = LayoutEngine::new(MockShaper::new(EM));
    let set = |frames: &[Vec<Rect>], known: &mut Vec<f32>| {
        engine
            .layout_chapter_around(&chapter, viewport, frames, known)
            .unwrap()
    };
    let mut known = vec![];
    let mut frames = vec![];
    let pages = set(&[], &mut known).pages.len();
    assert!(pages > 3, "{pages}");
    for page in 0..pages {
        frames.push(vec![frame(
            false,
            (0., 60.),
            (LINE * (page % 3) as f32, LINE * 4.),
        )]);
        let resumed = set(&frames, &mut known);
        let fresh = set(&frames, &mut vec![]);
        assert_eq!(resumed.pages, fresh.pages, "{page}");
        assert_eq!(resumed.layout, fresh.layout, "{page}");
        known.truncate(page + 2);
    }
}

/// 語の途中で改行できない段落は、文字の量から見積もるより行が増える。
#[test]
fn lines_with_wide_gaps_stay_beside_the_frame() {
    for vertical in [false, true] {
        for length in 5..13 {
            let body = format!(
                "<p style=\"word-break:keep-all\">{}</p>",
                ("a".repeat(length) + " ").repeat(9)
            );
            let frame = frame(vertical, (0., EM * 2.), (0., LINE * 9.));
            let pages = compose(&body, vertical, &[vec![frame]]);
            for (rect, text) in runs(&pages, vertical).remove(0) {
                // 長さを間違えた行は、枠の反対側で紙面からはみ出す。
                let end = if vertical {
                    rect.bottom()
                } else {
                    rect.right()
                };
                assert!(
                    !overlaps(&rect, &frame) && end < PAGE.0 + 0.1,
                    "{vertical} {length} {text} {rect:?}"
                );
            }
        }
    }
}

/// 行内の画像は、行の送りと同じ高さで描く。
#[test]
fn inline_images_do_not_touch_the_frame() {
    let body = "<p>前の段落。</p><p><img src=\"a.png\" alt=\"\" width=\"28\" height=\"28\"/>の印は、夜間も開いている館を表します。</p>"
        .to_owned()
        + &"<p>後の段落。</p>".repeat(6);
    for vertical in [false, true] {
        for step in 0..40 {
            let edge = step as f32 * 3.;
            let frame = frame(vertical, (0., PAGE.0 / 2.), (edge, edge + 5.));
            let pages = compose(&body, vertical, &[vec![frame]]);
            let clip = pages.pages[0].clip;
            let items = pages.layout.chunks.iter().flat_map(|c| &c.items);
            let mut found = 0;
            for item in items {
                let DisplayItem::Image { rect, .. } = item else {
                    continue;
                };
                found += 1;
                let mut rect = *rect;
                if vertical {
                    rect.origin.x += PAGE.1 - clip.right();
                } else {
                    rect.origin.y -= clip.origin.y;
                }
                assert!(!overlaps(&rect, &frame), "{vertical} {edge} {rect:?}");
            }
            assert_eq!(found, 1);
        }
    }
}

/// 画像は分けられないので、枠の横に入らなければ枠の先へ送る。
#[test]
fn wide_inline_images_move_past_the_frame() {
    for vertical in [false, true] {
        for step in 0..30 {
            let width = 28 + step * 9;
            for body in [
                format!("<p><img src=\"a.png\" alt=\"\" width=\"{width}\" height=\"28\"/>。印は、夜間も開いている館を表します。</p>"),
                format!("<p>夜間も開いている館を表す<img src=\"a.png\" alt=\"\" width=\"{width}\" height=\"28\"/>、の印。</p>"),
            ] {
                let frame = frame(vertical, (PAGE.0 / 2., PAGE.0), (0., LINE * 4.));
                let pages = compose(&body, vertical, &[vec![frame]]);
                let clip = pages.pages[0].clip;
                let items = pages.layout.chunks.iter().flat_map(|c| &c.items);
                let images: Vec<_> = items
                    .filter_map(|item| match item {
                        DisplayItem::Image { rect, .. } => Some(*rect),
                        _ => None,
                    })
                    .collect();
                assert_eq!(images.len(), 1);
                let mut rect = images[0];
                let end = if vertical {
                    rect.origin.x += PAGE.1 - clip.right();
                    rect.bottom()
                } else {
                    rect.origin.y -= clip.origin.y;
                    rect.right()
                };
                assert!(!overlaps(&rect, &frame), "{vertical} {width} {rect:?}");
                assert!(end < PAGE.0 + 0.1, "{vertical} {width} {rect:?}");
            }
        }
    }
}

/// 箇条書きの記号は、本文の最初の行と並べる。
#[test]
fn list_markers_stay_with_the_first_line() {
    for vertical in [false, true] {
        for item in [
            "<img src=\"a.png\" alt=\"\" width=\"224\" height=\"28\"/>の印は、夜間も開いている館です。",
            "<ruby>図書館<rt>としょかん</rt></ruby>の夜間開館は、来月から始まります。",
            "夜間開館は、来月から始まります。",
        ] {
            for step in 0..40 {
                let edge = step as f32 * 3.;
                let frame = frame(vertical, (PAGE.0 / 2., PAGE.0), (edge, edge + LINE));
                let body = format!("<p>前の段落。</p><ul><li>{item}</li></ul><p>後の段落。</p>");
                let pages = compose(&body, vertical, &[vec![frame]]);
                let items: Vec<_> = pages.layout.chunks.iter().flat_map(|c| &c.items).collect();
                let at = items
                    .iter()
                    .position(|item| matches!(item, DisplayItem::ListMarker { .. }))
                    .unwrap();
                let middle = |item: &DisplayItem| match item {
                    DisplayItem::ListMarker { rect, .. }
                    | DisplayItem::TextRun { rect, .. }
                    | DisplayItem::Image { rect, .. } => {
                        if vertical {
                            rect.origin.x + rect.size.width / 2.
                        } else {
                            rect.origin.y + rect.size.height / 2.
                        }
                    }
                    other => panic!("{other:?}"),
                };
                let gap = (middle(items[at]) - middle(items[at + 1])).abs();
                assert!(gap < LINE / 2., "{vertical} {edge} {item} {gap}");
            }
        }
    }
}

/// 長い段落の途中に枠があっても、文字数と行数の積に比例する場所は取らない。
#[test]
fn long_paragraphs_flow_around_a_late_frame() {
    let text = "夜間開館は、来月から始まります。「声」を集めて、時間を決めました。".repeat(600);
    let mut frames = vec![vec![]; 61];
    frames[60].push(frame(false, (PAGE.0 / 2., PAGE.0), (0., LINE * 4.)));
    let pages = compose(&format!("<p>{text}</p>"), false, &frames);
    let runs = runs(&pages, false);
    let joined: String = runs
        .iter()
        .flatten()
        .map(|(_, text)| text.as_str())
        .collect();
    assert_eq!(joined, text);
    assert!(runs[60].len() > 4);
    for (rect, text) in &runs[60] {
        // 行末の約物の後ろ半分は空きなので、枠にかかってよい。
        let ink = Rect::new(rect.origin.x, rect.origin.y, rect.size.width - EM / 2., EM);
        assert!(!overlaps(&ink, &frames[60][0]), "{text} {rect:?}");
    }
}

/// 全体をふさいだページは、原文の位置から探すページにしない。
#[test]
fn searching_skips_blank_pages() {
    for vertical in [false, true] {
        let full = frame(vertical, (0., PAGE.0), (0., PAGE.1));
        let body = "<p>夜間開館は、来月から始まります。</p>".repeat(30);
        for blank in [vec![0], vec![1], vec![0, 1]] {
            let mut frames = vec![vec![]; 2];
            for &page in &blank {
                frames[page].push(full);
            }
            let pages = compose(&body, vertical, &frames);
            for (index, page) in pages.pages.iter().enumerate() {
                assert_eq!(page.line_count == 0, blank.contains(&index));
                if page.line_count > 0 {
                    assert_eq!(pages.page_at(page.source.start), Some(index));
                }
            }
        }
    }
}

/// ルビと傍点は、親文字の前の行側に出る。
#[test]
fn readings_and_dots_do_not_touch_the_frame() {
    let body = "<p>前の段落。</p><p><ruby>図書館<rt>としょかん</rt></ruby>の夜間開館は、\
                <span style=\"text-emphasis:sesame\">声</span>から始まりました。</p>"
        .to_owned()
        + &"<p>後の段落。</p>".repeat(6);
    for vertical in [false, true] {
        for step in 0..40 {
            let edge = step as f32 * 3.;
            let frame = frame(vertical, (0., PAGE.0 / 2.), (edge, edge + 10.));
            let pages = compose(&body, vertical, &[vec![frame]]);
            let clip = pages.pages[0].clip;
            let items = pages.layout.chunks.iter().flat_map(|c| &c.items);
            let mut found = 0;
            for item in items {
                let DisplayItem::RubyText { ruby_rect, .. } = item else {
                    continue;
                };
                found += 1;
                let mut rect = *ruby_rect;
                if vertical {
                    rect.origin.x += PAGE.1 - clip.right();
                } else {
                    rect.origin.y -= clip.origin.y;
                }
                assert!(!overlaps(&rect, &frame), "{vertical} {edge} {rect:?}");
            }
            assert_eq!(found, 1);
        }
    }
}
