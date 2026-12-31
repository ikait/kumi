use kumi_core::{
    display_list::{DisplayItem, HitKind, LayoutResult},
    error::Result,
    geometry::Rect,
    import::{DocumentAdapter, PlainTextAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::{MockShaper, ShapedRun, Shaper},
    source::SourceRange,
    style::{Kinsoku, ResolvedStyle, TextAlign},
};

// ネイティブと同様に一括描画し、測定した字幅をそのまま使う。
struct Uniform;
impl Shaper for Uniform {
    fn shape(&self, text: &str, source: SourceRange, s: &ResolvedStyle) -> Result<ShapedRun> {
        MockShaper::new(s.font_size).shape(text, source, s)
    }
}

fn layout(text: &str, css: &str, vertical: bool, length: f32) -> LayoutResult {
    let mode = if vertical {
        "vertical-rl"
    } else {
        "horizontal-tb"
    };
    let html = format!("<body style='writing-mode:{mode};{css}'>{text}</body>");
    let doc = XhtmlAdapter.import(&html).unwrap();
    let view = if vertical {
        ViewportSpec {
            width: 240.,
            height: length,
        }
    } else {
        ViewportSpec {
            width: length,
            height: 240.,
        }
    };
    LayoutEngine::new(Uniform)
        .layout_publication(&doc, view)
        .unwrap()
}

fn runs(l: &LayoutResult) -> Vec<(&str, Rect)> {
    l.chunks
        .iter()
        .flat_map(|c| &c.items)
        .filter_map(|i| match i {
            DisplayItem::TextRun { text, rect, .. } => Some((text.as_str(), *rect)),
            _ => None,
        })
        .collect()
}

fn start(r: Rect, v: bool) -> f32 {
    if v {
        r.origin.y
    } else {
        r.origin.x
    }
}
fn end(r: Rect, v: bool) -> f32 {
    if v {
        r.bottom()
    } else {
        r.right()
    }
}

#[test]
fn justify_after_kinsoku_keeps_the_last_line_ragged() {
    for v in [false, true] {
        let l = layout("<p>一二三四、五</p>", "text-align:justify", v, 64.);
        let r = runs(&l);
        assert_eq!(
            r.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            ["一", "二", "三", "四、五"]
        );
        assert_eq!(start(r[1].1, v), 24.);
        assert_eq!(end(r[2].1, v), 64.);
        assert_eq!(end(r[3].1, v), 48.);
        let text = &l.chunks[0].accessibility_ranges;
        assert_eq!(text[0].label.as_deref(), Some("一二三"));
        assert_eq!(end(text[0].rects[0], v), 64.);
        assert_eq!(text[1].label.as_deref(), Some("四、五"));
    }
}

#[test]
fn hanging_uses_reserved_margin_and_strictness_is_selectable() {
    for v in [false, true] {
        let l = layout(
            "<p>一二三四、五六七八九</p>",
            "hanging-punctuation:allow-end",
            v,
            80.,
        );
        assert_eq!(runs(&l)[0].0, "一二三四、");
        assert_eq!(runs(&l)[1].0, "五六七八");
        assert_eq!(
            runs(&layout("<p>一二三四っ五</p>", "line-break:loose", v, 64.))[0].0,
            "一二三四"
        );
        assert_eq!(
            runs(&layout("<p>一二三四っ五</p>", "line-break:normal", v, 64.))[0].0,
            "一二三"
        );
        assert_eq!(
            runs(&layout("<p>一二三￥五</p>", "line-break:strict", v, 64.))[0].0,
            "一二三"
        );
    }
}

#[test]
fn brackets_have_separate_paragraph_and_wrap_rules() {
    for v in [false, true] {
        let l = layout(
            "<p>「春の日「夏の日</p>",
            "text-indent:1em;--kumi-first-bracket:half-width;--kumi-wrap-bracket:flush",
            v,
            64.,
        );
        let r = runs(&l);
        assert_eq!(r.len(), 4);
        assert_eq!(start(r[1].1, v), 16.);
        assert_eq!(start(r[3].1, v), 8.);
        let l = layout(
            "<p>冬」「春</p>",
            "--kumi-punctuation:compress-adjacent",
            v,
            56.,
        );
        assert_eq!(end(runs(&l).last().unwrap().1, v), 56.);
        assert_eq!(l.chunks[0].accessibility_ranges.len(), 1);
    }
}

#[test]
fn spacing_stays_with_graphemes_and_links() {
    for v in [false, true] {
        let l = layout(
            "<p>あ<a href='test'>Aが</a>き</p>",
            "letter-spacing:0.125em;--kumi-mixed-spacing:0.25",
            v,
            150.,
        );
        let r = runs(&l);
        assert_eq!(
            r.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
            ["あ", "A", "が", "き"]
        );
        assert_eq!(start(r[1].1, v), 22.);
        assert_eq!(start(r[2].1, v), 44.);
        let link = l.chunks[0]
            .hit_regions
            .iter()
            .find(|h| h.action_id.is_some())
            .unwrap();
        assert_eq!(start(link.rects[0], v), start(r[1].1, v));
        let l = layout(
            "<p>春</p><p>秋</p>",
            "text-align:end;--kumi-paragraph-spacing:0.5",
            v,
            64.,
        );
        let r = runs(&l);
        assert_eq!(start(r[0].1, v), 48.);
        assert_eq!(
            if v {
                r[0].1.origin.x - r[1].1.origin.x
            } else {
                r[1].1.origin.y - r[0].1.origin.y
            },
            32.
        );
        assert_eq!(
            start(
                runs(&layout("<p>春</p>", "text-align:center", v, 64.))[0].1,
                v
            ),
            24.
        );
    }
}

#[test]
fn ruby_size_and_gap_keep_the_same_pitch_across_the_section() {
    for v in [false, true] {
        let l = layout(
            "<p>前</p><p><ruby>海<rt>うみ</rt></ruby></p><p>後</p>",
            "--kumi-ruby-scale:0.625;--kumi-ruby-gap:0.125",
            v,
            160.,
        );
        let r = runs(&l);
        let cross = |a: Rect| if v { -a.origin.x } else { a.origin.y };
        assert_eq!(cross(r[1].1) - cross(r[0].1), 29.);
        assert_eq!(cross(r[2].1) - cross(r[1].1), 29.);
        let DisplayItem::RubyText {
            base_rect: b,
            ruby_rect: a,
            ..
        } = l.chunks[0].items[2]
        else {
            panic!()
        };
        assert_eq!(if v { a.size.width } else { a.size.height }, 10.);
        assert_eq!(
            if v {
                a.origin.x - b.right()
            } else {
                b.origin.y - a.bottom()
            },
            2.
        );
    }
}

#[test]
fn style_resolution_preserves_raw_source_offsets() {
    let book=XhtmlAdapter.import(r#"<html><head><style>/* test */ .ignored{font-weight:100} body{ font-family:Mincho; font-size:18px; line-height:2; text-align:center; line-break:strict;color:#153658; font-weight:700 }</style></head><body style="font-size:20px;letter-spacing:NaN" data-kumi-font-size="22"><p>本文</p></body></html>"#).unwrap();
    let s = &book.sections[0].style;
    assert_eq!(
        (s.font_size, s.line_height, s.font_weight, s.color_rgba),
        (22., 44., 700, 0x153658ff)
    );
    assert_eq!(s.font_family, "Mincho");
    assert_eq!(s.text_align, TextAlign::Center);
    assert_eq!(s.typography.kinsoku, Kinsoku::Strict);
    assert_eq!(s.typography.letter_spacing, 0.);
    let book=XhtmlAdapter.import(r#"<kumi-source format="text" sheet="body{font-size:20px}" style="font-size:23"/>春<夏&秋"#).unwrap();
    assert_eq!(
        book.sections[0].blocks,
        PlainTextAdapter.import("春<夏&秋").unwrap().sections[0].blocks
    );
    assert_eq!(book.sections[0].style.font_size, 23.);
}

#[test]
fn paged_layout_obeys_widows_and_moves_hit_targets_with_the_text() {
    for v in [false, true] {
        let l = layout(
            "<p><a href='book'>一二三四五六七八九十</a></p>",
            "--kumi-page-extent:100;widows:3;orphans:2",
            v,
            32.,
        );
        let r = runs(&l);
        assert_eq!(r.len(), 5);
        let pos = |r: Rect| if v { 240. - r.right() } else { r.origin.y };
        assert_eq!(pos(r[2].1), 100.);
        assert_eq!(pos(l.chunks[0].hit_regions[2].rects[0]), 100.);
        assert_eq!(pos(l.chunks[0].accessibility_ranges[2].rects[0]), 100.);
        let b = l.chunks[0].bounds;
        assert_eq!(if v { b.size.width } else { b.size.height }, 200.);
    }
}

#[test]
fn ruby_and_link_end_before_extra_space() {
    for v in [false, true] {
        let l = layout(
            "<p>あ<a href='word'><ruby>花<rt>は</rt></ruby></a>い</p>",
            "letter-spacing:0.5em",
            v,
            144.,
        );
        let r = runs(&l);
        let link = l.chunks[0]
            .hit_regions
            .iter()
            .find(|h| h.action_id.is_some())
            .unwrap();
        let (base, ruby) = l.chunks[0]
            .items
            .iter()
            .find_map(|i| match i {
                DisplayItem::RubyText {
                    base_rect,
                    ruby_rect,
                    ..
                } => Some((*base_rect, *ruby_rect)),
                _ => None,
            })
            .unwrap();
        assert_eq!(start(base, v), 24.);
        assert_eq!(end(base, v), end(r[1].1, v));
        assert_eq!(end(link.rects[0], v), 40.);
        assert_eq!(end(ruby, v), 40.);
        assert_eq!(start(r[2].1, v), 48.);
    }
}

#[test]
fn compact_opening_glyph_keeps_its_full_ink() {
    struct Compact;
    impl Shaper for Compact {
        fn shape(&self, text: &str, source: SourceRange, s: &ResolvedStyle) -> Result<ShapedRun> {
            let mut r = Uniform.shape(text, source, s)?;
            r.glyphs[0].advance *= 0.5;
            Ok(r)
        }
    }
    let doc = XhtmlAdapter
        .import("<body style='text-spacing-trim:trim-start'><p>「朝</p></body>")
        .unwrap();
    let l = LayoutEngine::new(Compact)
        .layout_publication(
            &doc,
            ViewportSpec {
                width: 100.,
                height: 60.,
            },
        )
        .unwrap();
    let r = runs(&l);
    assert_eq!(r[0].1.origin.x, 0.);
    assert_eq!(r.last().unwrap().1.right(), 24.);
}

#[test]
fn styled_text_never_goes_through_xml_decoding() {
    use kumi_core::import::MarkdownAdapter;
    for raw in [
        "一\u{c}二",
        "x\u{0}\u{1}\u{b}\u{ffff}y",
        "\r\n春 &lt;夏/>秋 <冬>",
        "a/>b\n\nc",
    ] {
        for (format, adapter) in [
            ("text", &PlainTextAdapter as &dyn DocumentAdapter),
            ("markdown", &MarkdownAdapter),
        ] {
            let styled = format!("<kumi-source format='{format}' style='font-size:20'/>{raw}");
            let actual = XhtmlAdapter.import(&styled).unwrap();
            assert_eq!(
                actual.sections[0].blocks,
                adapter.import(raw).unwrap().sections[0].blocks
            );
            assert_eq!(actual.sections[0].style.font_size, 20.);
        }
    }
}

#[test]
fn keep_words_preserves_letter_spacing_without_justifying_inside_words() {
    for vertical in [false, true] {
        let result = layout(
            "<p>ABCD山川</p>",
            "word-break:keep-all;letter-spacing:0.25em;text-align:justify",
            vertical,
            84.,
        );
        let lines = runs(&result);
        assert_eq!(
            lines
                .iter()
                .find(|(text, _)| text.ends_with('D'))
                .map(|(_, rect)| end(*rect, vertical)),
            Some(76.),
            "{lines:?}"
        );
    }
}

/// 最後の文字の描画位置。単位は文字の大きさ。
fn last_pen(l: &LayoutResult, vertical: bool) -> f32 {
    let (text, rect) = *runs(l).last().unwrap();
    start(rect, vertical) / 16. + text.chars().count() as f32 - 1.
}

#[test]
fn adjacent_marks_share_half_an_em() {
    // 約物の字形は半字、空きは片側に半字（中黒は両側に四分の一字）。続くと空きを共有する。
    for (text, pen) in [
        ("春、夏", 2.),
        ("春「夏", 2.),
        ("春」「夏", 2.5),
        ("春。「夏", 2.5),
        ("春」、夏", 2.5),
        ("春。」夏", 2.5),
        ("春「『夏", 2.5),
        ("春」』。夏", 3.),
        ("春」）」（「夏", 4.),
        ("春〟〝夏", 2.5),
        ("春・夏", 2.),
        ("春、・夏", 2.5),
        ("春：「夏", 2.5),
        ("春」・「夏", 3.),
        ("春。\u{3000}夏", 2.5),
        ("春\u{3000}「夏", 2.5),
        ("春！「夏", 3.),
        ("春！」夏", 3.),
        ("春(「夏", 2.5),
    ] {
        for v in [false, true] {
            let html = format!("<p>{text}</p>");
            assert_eq!(last_pen(&layout(&html, "", v, 160.), v), pen, "{text}");
            let full = layout(&html, "--kumi-punctuation:full-width", v, 160.);
            let count = text.chars().count() as f32;
            assert_eq!(last_pen(&full, v), count - 1., "{text}");
        }
    }
}

#[test]
fn closing_marks_drop_their_trailing_space_only_to_stay_on_the_line() {
    let html = "<p>一二三。四五</p>";
    let first = |css: &str, v, length| {
        let l = layout(html, css, v, length);
        let region = l.chunks[0].accessibility_ranges[0].clone();
        (region.label.unwrap(), end(region.rects[0], v), l)
    };
    for v in [false, true] {
        // 4字分あれば空きを残し、3.5字分なら空きだけを行の外に出す。
        assert_eq!(first("", v, 64.).0, "一二三。");
        assert_eq!(first("", v, 64.).1, 64.);
        let (text, right, l) = first("", v, 56.);
        assert_eq!((text.as_str(), right), ("一二三。", 56.));
        // 描画枠は字形の全角のままにする。縮めると端末が字形を枠の中央に寄せてしまう。
        assert_eq!(end(runs(&l)[0].1, v), 64.);
        assert_eq!(first("", v, 55.).0, "一二");
        assert_eq!(first("--kumi-punctuation:full-width", v, 56.).0, "一二");
        // 行末を常に詰める指定では、空いた分を両端揃えで配分する。
        let css = "text-spacing-trim:trim-both;text-align:justify";
        let (text, right, l) = first(css, v, 64.);
        assert_eq!((text.as_str(), right), ("一二三。", 64.));
        assert_eq!(end(runs(&l)[2].1, v), 72.);
    }
}

#[test]
fn hanging_mark_leaves_the_text_aligned_to_the_edge() {
    for v in [false, true] {
        // 行の長さは、ぶら下げる1字分を除いて4.25字分。余りは本文に配り、読点だけを外に出す。
        let l = layout(
            "<p>一二三四、五六七八九</p>",
            "hanging-punctuation:allow-end;text-align:justify",
            v,
            84.,
        );
        let r = runs(&l);
        let mark = r.iter().find(|(t, _)| t.ends_with('、')).unwrap();
        assert_eq!(end(mark.1, v), 84., "{r:?}");
        // 空きを除けば行に収まる句点は、行の外に出さない。
        let l = layout(
            "<p>一二」「三。四五六七</p>",
            "hanging-punctuation:allow-end",
            v,
            96.,
        );
        let a = &l.chunks[0].accessibility_ranges[0];
        assert_eq!(a.label.as_deref(), Some("一二」「三。"));
        assert_eq!(end(a.rects[0], v), 80.);
    }
}

#[test]
fn justification_keeps_marks_attached_and_never_splits_dashes() {
    for v in [false, true] {
        let l = layout("<p>一二、三四五六</p>", "text-align:justify", v, 84.);
        let r = runs(&l);
        // 余りは漢字の間と読点の後ろだけに入り、読点は前の字から離れない。
        let gap = |a: usize| start(r[a + 1].1, v) - end(r[a].1, v);
        assert_eq!(r[1].0, "二、", "{r:?}");
        assert!(gap(0) > 0. && (gap(0) - gap(1)).abs() < 0.01, "{r:?}");
        assert!((end(r[3].1, v) - 84.).abs() < 0.01, "{r:?}");
        let l = layout("<p>一二三――四</p>", "", v, 64.);
        assert_eq!(runs(&l)[0].0, "一二三", "{:?}", runs(&l));
    }
}

fn lines(l: &LayoutResult) -> Vec<String> {
    let ranges = l.chunks.iter().flat_map(|c| &c.accessibility_ranges);
    ranges.filter_map(|r| r.label.clone()).collect()
}

#[test]
fn justified_lines_pull_in_a_character_by_tightening_marks() {
    let html = "<p>一二、三（四五）六七八九十百千万</p>";
    for v in [false, true] {
        // 9.5字分に10字を入れるには、読点と括弧の空きを合わせて半字分詰める。
        let l = layout(html, "text-align:justify", v, 152.);
        assert_eq!(lines(&l)[0], "一二、三（四五）六七");
        let right = end(l.chunks[0].accessibility_ranges[0].rects[0], v);
        assert!((right - 152.).abs() < 0.01, "{right}");
        // 行末をそろえない段落では、字間を変えずに次の行へ送る。
        let l = layout(html, "", v, 152.);
        assert_eq!(lines(&l)[0], "一二、三（四五）六");
        // 句点の後ろは文の切れ目なので詰めない。
        let l = layout(
            "<p>一二。三四五六七八九十百千万</p>",
            "text-align:justify",
            v,
            152.,
        );
        assert_eq!(lines(&l)[0], "一二。三四五六七八");
    }
}

#[test]
fn justified_paragraphs_do_not_leave_one_character_on_the_last_line() {
    let text = "一二三四五六七八九十".repeat(3) + "百。";
    for v in [false, true] {
        let html = format!("<p>{text}</p>");
        let even = lines(&layout(&html, "text-align:justify", v, 160.));
        assert_eq!(even.concat(), text);
        assert!(even.last().unwrap().chars().count() >= 3, "{even:?}");
        let ragged = lines(&layout(&html, "", v, 160.));
        assert_eq!(ragged.last().unwrap(), "百。");
    }
}

#[test]
fn even_lines_keep_ruby_words_and_long_words_whole_where_possible() {
    for v in [false, true] {
        for length in [48., 80., 112., 150.] {
            let html = "<p>朝の<ruby>停車場<rt>ていしゃじょう</rt></ruby>でKumiという、「とても長いinternationalizationの語」を読む。</p>";
            let css = "text-align:justify;word-break:keep-all";
            let l = layout(html, css, v, length);
            assert_eq!(
                lines(&l).concat(),
                "朝の停車場でKumiという、「とても長いinternationalizationの語」を読む。"
            );
            for line in lines(&l) {
                assert!(
                    !line.starts_with(['、', '。', '」']) && !line.ends_with('「'),
                    "{line}"
                );
                // 3字分の行には Kumi が入らないので、分けるしかない。
                assert!(
                    length < 64. || !line.ends_with("Pin") && !line.starts_with("ine"),
                    "{line}"
                );
            }
            for r in l.chunks.iter().flat_map(|c| &c.accessibility_ranges) {
                assert!(end(r.rects[0], v) <= length + 0.01, "{length} {r:?}");
            }
        }
    }
}

#[test]
fn western_words_stay_solid_and_break_after_hyphens() {
    for v in [false, true] {
        let html = "<p>一二text-spacing三四五六七八九</p>";
        for css in [
            "word-break:keep-all",
            "word-break:keep-all;text-align:justify",
        ] {
            for length in [128., 136., 144., 200., 240.] {
                let all = lines(&layout(html, css, v, length));
                assert!(
                    all.iter()
                        .all(|l| !l.starts_with('-') && !l.ends_with("tex")),
                    "{length} {all:?}"
                );
            }
        }
        // 語を分けてよい設定でも、ハイフンだけは行頭に送らない。
        let all = lines(&layout(html, "", v, 96.));
        assert!(all.iter().all(|l| !l.starts_with('-')), "{all:?}");
        // 余りは和字の間にだけ配り、ハイフンの前後を広げない。
        let l = layout(html, "text-align:justify;word-break:keep-all", v, 120.);
        let r = runs(&l);
        assert!(r.iter().any(|(t, _)| *t == "text-"), "{r:?}");
    }
}

#[test]
fn upright_digits_in_vertical_text_count_as_one_ideograph() {
    let html = "<p>年<span data-kumi-tcy='true'>12</span>月</p>";
    let gap = |v| last_pen(&layout(html, "text-autospace:normal", v, 160.), v);
    // 縦書きの縦中横は全角一字なので空けない。横書きでは普通の数字として前後を八分空ける。
    assert_eq!(gap(true), 2.);
    assert_eq!(gap(false), 3.25);
}

#[test]
fn justification_widens_mixed_gaps_before_ideographs() {
    for v in [false, true] {
        let l = layout(
            "<p>一二A三四五六七八</p>",
            "text-align:justify;text-autospace:normal",
            v,
            110.,
        );
        let r = runs(&l);
        // 6字と八分二つで 100。余り 10 のうち 4 で和欧間を四分まで広げ、残りを均等に配る。
        assert_eq!(r[0].0, "一", "{r:?}");
        let gap = |a: usize| start(r[a + 1].1, v) - end(r[a].1, v);
        assert!((gap(1) - gap(0) - 4.).abs() < 0.01, "{r:?}");
    }
}

#[test]
fn mixed_spacing_applies_only_next_to_japanese_text() {
    let pen = |text: &str| {
        let html = format!("<p>{text}</p>");
        last_pen(&layout(&html, "text-autospace:normal", false, 160.), false)
    };
    assert_eq!(pen("A漢B"), 2.25);
    assert_eq!(pen("A\u{f900}B"), 2.25);
    assert_eq!(pen("A\u{ac00}B"), 2.);
}

/// どの字にも、前から 0.1em、後ろから 0.2em を除く情報を持つ書体。
struct Proportional;
impl Shaper for Proportional {
    fn shape(&self, text: &str, source: SourceRange, s: &ResolvedStyle) -> Result<ShapedRun> {
        let mut run = Uniform.shape(text, source, s)?;
        for g in &mut run.glyphs {
            g.trim_start = s.font_size * 0.1;
            g.trim_end = s.font_size * 0.2;
        }
        Ok(run)
    }
}

fn proportional(text: &str, css: &str, vertical: bool, length: f32) -> LayoutResult {
    let mode = if vertical {
        "vertical-rl"
    } else {
        "horizontal-tb"
    };
    let html = format!("<body style='font-size:20px;writing-mode:{mode};{css}'>{text}</body>");
    let doc = XhtmlAdapter.import(&html).unwrap();
    let view = ViewportSpec {
        width: length,
        height: length,
    };
    LayoutEngine::new(Proportional)
        .layout_publication(&doc, view)
        .unwrap()
}

#[test]
fn proportional_kana_moves_cells_without_resizing_them() {
    for (vertical, feature) in [(false, "palt"), (true, "vpal")] {
        let css = format!("font-feature-settings: \"{feature}\"");
        let l = proportional("<p>かなで。「かな」</p>", &css, vertical, 400.);
        let cells: Vec<_> = runs(&l)
            .into_iter()
            .map(|(t, r)| {
                let length = if vertical {
                    r.size.height
                } else {
                    r.size.width
                };
                (t.to_owned(), start(r, vertical).round(), length.round())
            })
            .collect();
        // かなの送りは 14。約物は約物どうしの規則だけで詰まり、全角の枠を保つ。
        let expected = [
            ("か", -2., 20.),
            ("な", 12., 20.),
            ("で", 26., 20.),
            ("。", 42., 20.),
            ("「", 52., 20.),
            ("か", 70., 20.),
            ("な", 84., 20.),
            ("」", 100., 20.),
        ];
        assert_eq!(cells.len(), expected.len(), "{cells:?}");
        for (cell, (text, at, length)) in cells.iter().zip(expected) {
            assert_eq!((cell.0.as_str(), cell.1, cell.2), (text, at, length));
        }
    }
}

#[test]
fn proportional_metrics_need_the_feature_of_the_writing_mode() {
    let count = |css: &str, vertical| runs(&proportional("<p>かな</p>", css, vertical, 400.)).len();
    for (css, horizontal, vertical) in [
        ("", 1, 1),
        ("font-feature-settings: \"palt\"", 2, 1),
        ("font-feature-settings: \"vpal\" on, \"palt\" 0", 1, 2),
        (
            "font-feature-settings: \"palt\" 1, \"kern\", \"vpal\"",
            2,
            2,
        ),
        ("font-feature-settings: palt", 1, 1),
        (
            "font-feature-settings: \"palt\"; font-feature-settings: normal",
            1,
            1,
        ),
        (
            "font-feature-settings: \"palt\"; font-feature-settings: \"é",
            2,
            1,
        ),
    ] {
        assert_eq!(count(css, false), horizontal, "{css}");
        assert_eq!(count(css, true), vertical, "{css}");
    }
}

#[test]
fn proportional_metrics_leave_words_marks_and_squares_alone() {
    let l = proportional(
        "<p>Web……か\u{309a}<span data-kumi-tcy='true'>12</span></p>",
        "font-feature-settings: \"vpal\"",
        true,
        400.,
    );
    assert_eq!(runs(&l).len(), 1);
}

#[test]
fn lines_never_start_with_a_combining_mark() {
    for align in ["start", "justify"] {
        let l = layout(
            "<p>あいうか\u{309a}きくけ</p>",
            &format!("font-size:20px;text-align:{align}"),
            false,
            80.,
        );
        assert!(runs(&l).iter().all(|(t, _)| !t.starts_with('\u{309a}')));
    }
}

/// 太い文字を広く測る。
struct Weighted;
impl Shaper for Weighted {
    fn shape(&self, text: &str, source: SourceRange, s: &ResolvedStyle) -> Result<ShapedRun> {
        let width = if s.font_weight >= 600 { 1.5 } else { 1. };
        MockShaper::new(s.font_size * width).shape(text, source, s)
    }
}

#[test]
fn spans_change_weight_and_color_without_moving_the_text_around() {
    let text = "<p>前<span data-kumi-style='font-weight:bold'>太<ruby>字<rt>じ</rt></ruby>\
        <span data-kumi-style='color:#cc0000;font-weight:900'>赤</span>太</span>後\
        <span data-kumi-style='color:#0000cc'>青<span data-kumi-tcy='true'>12</span></span>\
        <span data-kumi-style='font-size:30px;font-style:italic'>同</span></p>";
    for mode in ["vertical-rl", "horizontal-tb"] {
        for align in ["start", "justify"] {
            let html = format!(
                "<body style='writing-mode:{mode};text-align:{align};font-size:20px'>{text}</body>"
            );
            let doc = XhtmlAdapter.import(&html).unwrap();
            // 行の途中でも、書式の途中でも折り返す。
            for length in [60., 100., 400.] {
                let view = ViewportSpec {
                    width: length,
                    height: length,
                };
                let layout = LayoutEngine::new(Weighted)
                    .layout_publication(&doc, view)
                    .unwrap();
                let items: Vec<_> = layout.chunks.iter().flat_map(|c| &c.items).collect();
                let mut found = String::new();
                for item in &items {
                    let (text, style) = match item {
                        DisplayItem::TextRun { text, style, .. }
                        | DisplayItem::TateChuYoko { text, style, .. } => (text, style),
                        DisplayItem::RubyText { style, .. } => {
                            assert_eq!(style.font_weight, 700);
                            continue;
                        }
                        _ => continue,
                    };
                    for c in text.chars() {
                        let expected = match c {
                            '太' | '字' => (700, 0x000000ff),
                            '赤' => (900, 0xcc0000ff),
                            '青' | '1' | '2' => (400, 0x0000ccff),
                            _ => (400, 0x000000ff),
                        };
                        assert_eq!((style.font_weight, style.color_rgba), expected, "{c}");
                        assert_eq!(style.font_size, 20.);
                    }
                    found.push_str(text);
                }
                let mut found: Vec<_> = found.split_whitespace().flat_map(str::chars).collect();
                let mut all: Vec<_> = "前太字赤太後青12同".chars().collect();
                found.sort_unstable();
                all.sort_unstable();
                assert_eq!(found, all);
            }
        }
    }
}

#[test]
fn styled_text_follows_the_measured_width() {
    let html = "<body style='font-size:20px'>\
        <p>前<span data-kumi-style='font-weight:bold'>太字</span>後</p></body>";
    let doc = XhtmlAdapter.import(html).unwrap();
    let view = ViewportSpec {
        width: 400.,
        height: 100.,
    };
    let layout = LayoutEngine::new(Weighted)
        .layout_publication(&doc, view)
        .unwrap();
    let rects: Vec<_> = runs(&layout)
        .iter()
        .map(|(text, rect)| (*text, rect.origin.x, rect.size.width))
        .collect();
    assert_eq!(
        rects,
        [("前", 0., 20.), ("太字", 20., 60.), ("後", 80., 20.)]
    );
}

#[test]
fn paragraphs_can_start_away_from_the_edge() {
    for vertical in [true, false] {
        let text = "<p style='margin-inline-start:2em'>あいうえおかきくけこ</p><p>さ</p>";
        let layout = layout(text, "font-size:20px", vertical, 160.);
        let starts: Vec<_> = runs(&layout)
            .iter()
            .map(|(text, rect)| (text.chars().count(), start(*rect, vertical)))
            .collect();
        assert_eq!(starts, [(6, 40.), (4, 40.), (1, 0.)]);
    }
}

/// 書式の違う部分がある段落の、文字、書体、大きさ、位置を並べる。
fn sized(html: &str, mode: &str, length: f32) -> (LayoutResult, Vec<(String, f32, String, Rect)>) {
    let html =
        format!("<body style='writing-mode:{mode};font-size:20px;line-height:1.5'>{html}</body>");
    let doc = XhtmlAdapter.import(&html).unwrap();
    let layout = LayoutEngine::new(Weighted)
        .layout_publication(
            &doc,
            ViewportSpec {
                width: length,
                height: length,
            },
        )
        .unwrap();
    let items = layout.chunks.iter().flat_map(|c| &c.items);
    let found = items
        .filter_map(|item| match item {
            DisplayItem::TextRun {
                text, rect, style, ..
            }
            | DisplayItem::TateChuYoko {
                text, rect, style, ..
            }
            | DisplayItem::RubyText {
                ruby_text: text,
                ruby_rect: rect,
                style,
                ..
            } => Some((
                text.clone(),
                style.font_size,
                style.font_family.clone(),
                *rect,
            )),
            _ => None,
        })
        .collect();
    (layout, found)
}

#[test]
fn larger_text_keeps_the_baseline_and_the_gap_between_lines() {
    let text = "<p>前の行</p><p>小<span data-kumi-style='font-size:200%;font-family:Gothic'>大\
        <span data-kumi-style='font-size:50%'>同</span></span></p><p>次の行</p>";
    let (_, found) = sized(text, "horizontal-tb", 400.);
    let find = |name: &str| found.iter().find(|(text, ..)| text == name).unwrap();
    // 枠は行の高さで、文字はその中央に描く。
    let line = |name: &str| {
        let (_, size, _, rect) = find(name);
        rect.origin.y + rect.size.height * 0.5 + size * 0.38
    };
    assert_eq!((find("大").1, find("大").2.as_str()), (40., "Gothic"));
    assert_eq!((find("同").1, find("同").2.as_str()), (20., "Gothic"));
    assert_eq!(find("小").2, find("次の行").2);
    assert_eq!(find("大").3.size.width, 40.);
    assert!((line("小") - line("大")).abs() < 0.01 && (line("小") - line("同")).abs() < 0.01);
    // 大きな文字の上と下にも、ほかの行と同じ空きを残す。
    let top = |name: &str| line(name) - find(name).1 * 0.88;
    let bottom = |name: &str| line(name) + find(name).1 * 0.12;
    assert!((top("大") - bottom("前の行") - 10.).abs() < 0.01);
    assert!((top("次の行") - bottom("大") - 10.).abs() < 0.01);

    let (_, found) = sized(text, "vertical-rl", 400.);
    let middle = |name: &str| {
        let rect = found.iter().find(|(text, ..)| text == name).unwrap().3;
        rect.origin.x + rect.size.width * 0.5
    };
    assert_eq!((middle("小"), middle("同")), (middle("大"), middle("大")));
    assert_eq!(middle("前の行") - middle("大"), 40.);
    assert_eq!(middle("大") - middle("次の行"), 40.);
}

#[test]
fn smaller_text_does_not_move_the_lines() {
    let small = "<span data-kumi-style='font-size:0.5em'>小さな</span>";
    for mode in ["horizontal-tb", "vertical-rl"] {
        let (_, found) = sized(&format!("<p>前{small}後</p><p>次</p>"), mode, 400.);
        let (_, plain) = sized("<p>前</p><p>次</p>", mode, 400.);
        assert_eq!(found[0].3, plain[0].3);
        assert_eq!(found.last().unwrap().3, plain[1].3);
        assert_eq!(found[1].1, 10.);
        let along = |r: Rect| {
            if mode == "vertical-rl" {
                r.origin.y
            } else {
                r.origin.x
            }
        };
        assert_eq!((along(found[1].3), along(found[2].3)), (20., 50.));
    }
}

#[test]
fn readings_and_links_follow_larger_text() {
    let text = "<p>あ</p><p>小<a href='https://example.com/'>\
        <span data-kumi-style='font-size:200%'><ruby>大<rt>だい</rt></ruby></span></a></p>";
    for mode in ["horizontal-tb", "vertical-rl"] {
        let (layout, found) = sized(text, mode, 400.);
        let find = |name: &str| found.iter().find(|(text, ..)| text == name).unwrap().3;
        let (base, ruby, before) = (find("大"), find("だい"), find("あ"));
        let links: Vec<_> = layout
            .chunks
            .iter()
            .flat_map(|chunk| &chunk.hit_regions)
            .filter(|region| region.kind == HitKind::Link)
            .collect();
        let link = links[0].rects[0];
        if mode == "vertical-rl" {
            assert!(ruby.origin.x >= base.right() && ruby.right() <= before.origin.x);
            assert_eq!(ruby.size.width, 17.5);
            assert!(link.origin.x <= base.origin.x && link.right() >= base.right());
        } else {
            assert!(ruby.bottom() <= base.origin.y && ruby.origin.y >= before.bottom());
            assert_eq!(ruby.size.height, 17.5);
            assert!(link.origin.y <= base.origin.y && link.bottom() >= base.bottom());
        }
    }
}

#[test]
fn unusable_sizes_and_families_are_ignored() {
    for style in [
        "font-size:20px",
        "font-size:900%",
        "font-size:NaN%",
        "font-family:",
    ] {
        let html = format!("<p>前<span data-kumi-style='{style}'>後</span></p>");
        let (_, found) = sized(&html, "horizontal-tb", 400.);
        assert_eq!(found.len(), 1, "{style}");
        assert_eq!(found[0].1, 20.);
    }
}
