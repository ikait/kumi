use kumi_core::error::KumiCoreError;
use kumi_core::geometry::Size;
use kumi_core::import::{DocumentAdapter, MarkdownAdapter, PlainTextAdapter, XhtmlAdapter};
use kumi_core::model::{AssetKind, Block, Inline, ListItem};
use kumi_core::source::{AssetId, SectionId, SourceRange};
use kumi_core::style::WritingMode;

#[test]
fn xhtml_reader_typography_scales_line_pitch_and_rejects_invalid_inputs() {
    for (size, spacing, expected) in [
        ("12", "1.5", (12.0, 18.0)),
        ("20", "1.75", (20.0, 35.0)),
        ("24", "2.0", (24.0, 48.0)),
        ("NaN", "inf", (16.0, 24.0)),
        ("0", "2", (16.0, 32.0)),
        ("20", "-1", (20.0, 30.0)),
    ] {
        let input = format!(
            "<body data-kumi-font-size='{size}' data-kumi-line-spacing='{spacing}'><p>本文</p></body>"
        );
        let book = XhtmlAdapter.import(&input).unwrap();
        let style = &book.sections[0].style;
        assert_eq!((style.font_size, style.line_height), expected);
    }
}

#[test]
fn plain_text_adapter_imports_blank_line_separated_paragraphs() {
    let publication = PlainTextAdapter.import("alpha\n\nbeta").unwrap();

    assert_eq!(publication.spine, vec![SectionId(0)]);
    assert_eq!(publication.sections.len(), 1);
    assert_eq!(publication.sections[0].blocks.len(), 2);

    match &publication.sections[0].blocks[0] {
        Block::Paragraph { inlines, source } => {
            assert_eq!(*source, SourceRange::new(0, 5));
            assert_eq!(
                inlines,
                &vec![Inline::Text {
                    text: "alpha".to_string(),
                    source: SourceRange::new(0, 5),
                }]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }

    match &publication.sections[0].blocks[1] {
        Block::Paragraph { inlines, source } => {
            assert_eq!(*source, SourceRange::new(7, 11));
            assert_eq!(
                inlines,
                &vec![Inline::Text {
                    text: "beta".to_string(),
                    source: SourceRange::new(7, 11),
                }]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn plain_text_adapter_ignores_leading_trailing_blank_lines() {
    let publication = PlainTextAdapter.import("\n\nalpha\n\n").unwrap();

    assert_eq!(publication.sections[0].blocks.len(), 1);
    match &publication.sections[0].blocks[0] {
        Block::Paragraph { source, .. } => {
            assert_eq!(*source, SourceRange::new(2, 7));
        }
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn markdown_adapter_imports_heading_and_paragraph_blocks() {
    let publication = MarkdownAdapter.import("# Title\n\nBody text").unwrap();

    assert_eq!(publication.sections[0].title.as_deref(), Some("Title"));
    assert_eq!(publication.sections[0].blocks.len(), 2);

    match &publication.sections[0].blocks[0] {
        Block::Heading {
            level,
            inlines,
            source,
        } => {
            assert_eq!(*level, 1);
            assert_eq!(*source, SourceRange::new(0, 7));
            assert_eq!(
                inlines,
                &vec![Inline::Text {
                    text: "Title".to_string(),
                    source: SourceRange::new(2, 7),
                }]
            );
        }
        other => panic!("expected heading, got {other:?}"),
    }

    match &publication.sections[0].blocks[1] {
        Block::Paragraph { inlines, source } => {
            assert_eq!(*source, SourceRange::new(9, 18));
            assert_eq!(
                inlines,
                &vec![Inline::Text {
                    text: "Body text".to_string(),
                    source: SourceRange::new(9, 18),
                }]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_imports_heading_paragraph_and_link() {
    let input = r#"<html><body><h1>Title</h1><p>Hello <a href="https://example.com">link</a>.</p></body></html>"#;
    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(publication.sections[0].title.as_deref(), Some("Title"));
    assert_eq!(publication.sections[0].blocks.len(), 2);

    match &publication.sections[0].blocks[0] {
        Block::Heading {
            level,
            inlines,
            source: _,
        } => {
            assert_eq!(*level, 1);
            assert_eq!(
                inlines,
                &vec![Inline::Text {
                    text: "Title".to_string(),
                    source: SourceRange::new(16, 21),
                }]
            );
        }
        other => panic!("expected heading, got {other:?}"),
    }

    match &publication.sections[0].blocks[1] {
        Block::Paragraph { inlines, .. } => {
            assert_eq!(
                inlines,
                &vec![
                    Inline::Text {
                        text: "Hello ".to_string(),
                        source: SourceRange::new(29, 35),
                    },
                    Inline::Link {
                        target: "https://example.com".to_string(),
                        inlines: vec![Inline::Text {
                            text: "link".to_string(),
                            source: SourceRange::new(65, 69),
                        }],
                        source: SourceRange::new(35, 73),
                    },
                    Inline::Text {
                        text: ".".to_string(),
                        source: SourceRange::new(73, 74),
                    },
                ]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_imports_block_image_asset() {
    let input =
        r#"<html><body><img src="cover.png" width="640" height="320" alt="cover"/></body></html>"#;
    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(publication.assets.len(), 1);
    assert_eq!(publication.assets[0].id, AssetId(0));
    assert_eq!(publication.assets[0].kind, AssetKind::Image);
    assert_eq!(
        publication.assets[0].intrinsic_size,
        Size::new(640.0, 320.0)
    );
    assert_eq!(publication.assets[0].mime_type, "image/png");

    assert_eq!(publication.sections[0].blocks.len(), 1);
    match &publication.sections[0].blocks[0] {
        Block::Figure {
            asset_id,
            caption,
            alt_text,
            ..
        } => {
            assert_eq!(*asset_id, AssetId(0));
            assert_eq!(caption, &None);
            assert_eq!(alt_text.as_deref(), Some("cover"));
        }
        other => panic!("expected figure block, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_imports_inline_image_asset() {
    let input = r#"<html><body><p>before <img src="icon.jpg" width="20" height="10" alt="icon"/> after</p></body></html>"#;
    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(publication.assets.len(), 1);
    assert_eq!(publication.assets[0].id, AssetId(0));
    assert_eq!(publication.assets[0].kind, AssetKind::Image);
    assert_eq!(publication.assets[0].intrinsic_size, Size::new(20.0, 10.0));
    assert_eq!(publication.assets[0].mime_type, "image/jpeg");

    match &publication.sections[0].blocks[0] {
        Block::Paragraph { inlines, .. } => {
            assert_eq!(
                inlines,
                &vec![
                    Inline::Text {
                        text: "before ".to_string(),
                        source: SourceRange::new(15, 22),
                    },
                    Inline::InlineImage {
                        asset_id: AssetId(0),
                        alt_text: Some("icon".to_string()),
                        source: SourceRange::new(22, 77),
                    },
                    Inline::Text {
                        text: " after".to_string(),
                        source: SourceRange::new(77, 83),
                    },
                ]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_imports_emphasis_and_separator() {
    let input = r#"<html><body><p>A <em>bold</em></p><hr/></body></html>"#;
    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(publication.sections[0].blocks.len(), 2);
    match &publication.sections[0].blocks[0] {
        Block::Paragraph { inlines, .. } => {
            assert_eq!(
                inlines,
                &vec![
                    Inline::Text {
                        text: "A ".to_string(),
                        source: SourceRange::new(15, 17),
                    },
                    Inline::Emphasis {
                        inlines: vec![Inline::Text {
                            text: "bold".to_string(),
                            source: SourceRange::new(21, 25),
                        }],
                        source: SourceRange::new(17, 30),
                    },
                ]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }

    match &publication.sections[0].blocks[1] {
        Block::Separator { source } => {
            assert_eq!(*source, SourceRange::new(34, 39));
        }
        other => panic!("expected separator, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_imports_inline_atoms_and_list() {
    let input = r##"<html><body><p>H<span data-kumi-tcy="true">12</span><a data-kumi-noteref="n1">*</a></p><ul><li>item</li></ul></body></html>"##;
    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(publication.sections[0].blocks.len(), 2);
    match &publication.sections[0].blocks[0] {
        Block::Paragraph { inlines, .. } => {
            assert_eq!(
                inlines,
                &vec![
                    Inline::Text {
                        text: "H".to_string(),
                        source: SourceRange::new(15, 16),
                    },
                    Inline::TateChuYoko {
                        text: "12".to_string(),
                        source: SourceRange::new(16, 52),
                    },
                    Inline::NoteRef {
                        note_id: "n1".to_string(),
                        source: SourceRange::new(52, 83),
                    },
                ]
            );
        }
        other => panic!("expected paragraph, got {other:?}"),
    }

    match &publication.sections[0].blocks[1] {
        Block::List { items, .. } => {
            assert_eq!(
                items,
                &vec![ListItem {
                    blocks: vec![Block::Paragraph {
                        inlines: vec![Inline::Text {
                            text: "item".to_string(),
                            source: SourceRange::new(95, 99),
                        }],
                        source: SourceRange::new(91, 104),
                    }],
                    source: SourceRange::new(91, 104),
                }]
            );
        }
        other => panic!("expected list, got {other:?}"),
    }
}

#[test]
fn xhtml_adapter_returns_import_error_for_invalid_xml() {
    let error = XhtmlAdapter.import("<html><body><p>broken").unwrap_err();

    assert!(matches!(error, KumiCoreError::Import(_)));
}

fn source_of(input: &str, raw: &str) -> SourceRange {
    let start = input.find(raw).unwrap();
    SourceRange::new(
        input[..start].chars().count() as u32,
        input[..start + raw.len()].chars().count() as u32,
    )
}

#[test]
fn xhtml_text_sources_cover_raw_entities_while_text_is_decoded() {
    for (raw, decoded) in [
        ("日本語 &amp; 日本語テキスト", "日本語 & 日本語テキスト"),
        ("前&#26085;&#x672C;&#x1F600;後", "前日本😀後"),
        ("&lt;&gt;&quot;&apos;&amp;", "<>\"'&"),
        ("前\r\n後&#13;終", "前\n後\r終"),
    ] {
        let input = format!("<html><body><p>{raw}</p></body></html>");
        let publication = XhtmlAdapter.import(&input).unwrap();
        let Block::Paragraph { inlines, .. } = &publication.sections[0].blocks[0] else {
            panic!("expected paragraph");
        };
        assert_eq!(
            inlines,
            &vec![Inline::Text {
                text: decoded.to_string(),
                source: source_of(&input, raw),
            }]
        );
    }
}

#[test]
fn xhtml_repeated_text_and_atoms_keep_their_own_source_positions() {
    let input = r##"<html><body><p title="同じ">同じ<span>同じ &amp; &#x1F600;</span><a href="同じ">同じ &lt; 同じ</a><ruby>漢<rt>かん</rt></ruby><img src="icon.png" alt="同じ"/><a href="#n">同じ</a>同じ</p></body></html>"##;
    let publication = XhtmlAdapter.import(input).unwrap();
    let Block::Paragraph { inlines, .. } = &publication.sections[0].blocks[0] else {
        panic!("expected paragraph");
    };
    let first_start = source_of(input, "同じ<span>").start;
    let last_start = source_of(input, "同じ</p>").start;
    assert_eq!(
        inlines,
        &vec![
            Inline::Text {
                text: "同じ".into(),
                source: SourceRange::new(first_start, first_start + 2)
            },
            Inline::Span {
                inlines: vec![Inline::Text {
                    text: "同じ & 😀".into(),
                    source: source_of(input, "同じ &amp; &#x1F600;")
                }],
                source: source_of(input, "<span>同じ &amp; &#x1F600;</span>"),
            },
            Inline::Link {
                target: "同じ".into(),
                inlines: vec![Inline::Text {
                    text: "同じ < 同じ".into(),
                    source: source_of(input, "同じ &lt; 同じ")
                }],
                source: source_of(input, r#"<a href="同じ">同じ &lt; 同じ</a>"#),
            },
            Inline::Ruby {
                base: "漢".into(),
                ruby: "かん".into(),
                source: source_of(input, "<ruby>漢<rt>かん</rt></ruby>")
            },
            Inline::InlineImage {
                asset_id: AssetId(0),
                alt_text: Some("同じ".into()),
                source: source_of(input, r#"<img src="icon.png" alt="同じ"/>"#)
            },
            Inline::NoteRef {
                note_id: "n".into(),
                source: source_of(input, r##"<a href="#n">同じ</a>"##)
            },
            Inline::Text {
                text: "同じ".into(),
                source: SourceRange::new(last_start, last_start + 2)
            },
        ]
    );
}

#[test]
fn xhtml_empty_paragraph_and_span_remain_in_the_model() {
    let input = "<html><body><p/><p><span/></p></body></html>";
    let publication = XhtmlAdapter.import(input).unwrap();
    assert_eq!(
        publication.sections[0].blocks,
        vec![
            Block::Paragraph {
                inlines: vec![],
                source: source_of(input, "<p/>")
            },
            Block::Paragraph {
                inlines: vec![Inline::Span {
                    inlines: vec![],
                    source: source_of(input, "<span/>")
                }],
                source: source_of(input, "<p><span/></p>")
            },
        ]
    );
}

#[test]
fn xhtml_adapter_resolves_vertical_writing_mode_from_body_style() {
    let input = r#"<html><body style="color: black; writing-mode: vertical-rl"><p>縦書き</p></body></html>"#;

    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(
        publication.sections[0].style.writing_mode,
        WritingMode::VerticalRl
    );
}

#[test]
fn xhtml_adapter_inherits_vertical_writing_mode_from_root() {
    let input = r#"<html style="writing-mode: vertical-rl"><body><p>縦書き</p></body></html>"#;

    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(
        publication.sections[0].style.writing_mode,
        WritingMode::VerticalRl
    );
}

#[test]
fn xhtml_adapter_accepts_explicit_kumi_writing_mode() {
    let input = r#"<html><body data-kumi-writing-mode="vertical-rl"><p>縦書き</p></body></html>"#;

    let publication = XhtmlAdapter.import(input).unwrap();

    assert_eq!(
        publication.sections[0].style.writing_mode,
        WritingMode::VerticalRl
    );
}
