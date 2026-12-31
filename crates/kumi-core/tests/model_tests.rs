use kumi_core::geometry::{Point, Rect, Size};
use kumi_core::model::{Block, Inline, Publication, Section};
use kumi_core::source::SectionId;
use kumi_core::source::SourceRange;
use kumi_core::style::{LineBreakMode, ResolvedStyle, WritingMode};

#[test]
fn rect_reports_edges_and_contains_points() {
    let rect = Rect::new(10.0, 20.0, 30.0, 40.0);

    assert_eq!(rect.right(), 40.0);
    assert_eq!(rect.bottom(), 60.0);
    assert!(rect.contains(Point::new(10.0, 20.0)));
    assert!(rect.contains(Point::new(39.9, 59.9)));
    assert!(!rect.contains(Point::new(40.0, 60.0)));
}

#[test]
fn size_rejects_negative_values() {
    assert!(Size::try_new(100.0, 20.0).is_ok());
    assert!(Size::try_new(-1.0, 20.0).is_err());
}

#[test]
fn source_ranges_can_be_joined() {
    let left = SourceRange::new(4, 8);
    let right = SourceRange::new(8, 12);

    assert_eq!(left.join(right), SourceRange::new(4, 12));
}

#[test]
fn default_style_is_horizontal_balanced() {
    let style = ResolvedStyle::default();

    assert_eq!(style.writing_mode, WritingMode::HorizontalTb);
    assert_eq!(style.line_break_mode, LineBreakMode::Balanced);
    assert_eq!(style.font_size, 16.0);
}

#[test]
fn publication_preserves_spine_and_inline_structure() {
    let section = Section {
        id: SectionId(1),
        title: Some("Chapter 1".to_string()),
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "吾輩は".to_string(),
                    source: SourceRange::new(0, 9),
                },
                Inline::Ruby {
                    base: "猫".to_string(),
                    ruby: "ねこ".to_string(),
                    source: SourceRange::new(9, 12),
                },
            ],
            source: SourceRange::new(0, 12),
        }],
        style: ResolvedStyle::default(),
    };

    let publication = Publication::new(vec![section]);

    assert_eq!(publication.spine, vec![SectionId(1)]);
    assert_eq!(publication.sections.len(), 1);
}

#[test]
fn publication_preserves_rich_canonical_block_and_inline_structure() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![
            Block::BlockQuote {
                blocks: vec![Block::Paragraph {
                    inlines: vec![Inline::Span {
                        inlines: vec![Inline::Text {
                            text: "quoted".to_string(),
                            source: SourceRange::new(1, 7),
                        }],
                        source: SourceRange::new(1, 7),
                    }],
                    source: SourceRange::new(1, 7),
                }],
                source: SourceRange::new(0, 8),
            },
            Block::List {
                items: vec![kumi_core::model::ListItem {
                    blocks: vec![Block::Paragraph {
                        inlines: vec![Inline::Text {
                            text: "item".to_string(),
                            source: SourceRange::new(10, 14),
                        }],
                        source: SourceRange::new(10, 14),
                    }],
                    source: SourceRange::new(8, 14),
                }],
                source: SourceRange::new(8, 14),
            },
            Block::Separator {
                source: SourceRange::new(14, 17),
            },
        ],
        style: ResolvedStyle::default(),
    };

    let publication = Publication::new(vec![section]);

    assert_eq!(publication.sections[0].blocks.len(), 3);
    assert_eq!(
        publication.sections[0].blocks[0].source(),
        SourceRange::new(0, 8)
    );
    assert_eq!(
        publication.sections[0].blocks[1].source(),
        SourceRange::new(8, 14)
    );
    assert_eq!(
        publication.sections[0].blocks[2].source(),
        SourceRange::new(14, 17)
    );
}
