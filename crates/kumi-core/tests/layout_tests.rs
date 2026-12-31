use kumi_core::action::{Action, ActionId};
use kumi_core::chunk::{ChunkBuilder, ChunkDependencies};
use kumi_core::display_list::{
    AccessibilityRole, DecorationKind, DisplayItem, HitKind, HitRegion, LayoutResult,
};
use kumi_core::error::KumiCoreError;
use kumi_core::geometry::{Rect, Size};
use kumi_core::import::{DocumentAdapter, XhtmlAdapter};
use kumi_core::layout::{LayoutEngine, ViewportSpec};
use kumi_core::model::{Asset, AssetKind, Block, Inline, ListItem, Publication, Section};
use kumi_core::shaping::MockShaper;
use kumi_core::source::{
    AssetId, DocumentVersion, FontVersion, SectionId, SourceRange, StyleVersion,
};
use kumi_core::style::{ResolvedStyle, WritingMode};

fn layout_actions(publication: &Publication, width: f32) -> LayoutResult {
    LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            publication,
            ViewportSpec {
                width,
                height: 600.0,
            },
        )
        .unwrap()
}

#[test]
fn empty_xhtml_paragraphs_and_spans_do_not_move_nonempty_neighbors() {
    for mode in ["horizontal-tb", "vertical-rl"] {
        for empty in ["<p/>", "<p><span/></p>", "<p><span><em/></span></p>"] {
            let input = format!("<html><body data-kumi-writing-mode=\"{mode}\"><p>first</p>{empty}<p>last</p></body></html>");
            let without_empty = input.replace(empty, "");
            let result = layout_actions(&XhtmlAdapter.import(&input).unwrap(), 100.0);
            let expected = layout_actions(&XhtmlAdapter.import(&without_empty).unwrap(), 100.0);
            let text_rects = |layout: &LayoutResult| {
                layout
                    .chunks
                    .iter()
                    .flat_map(|chunk| &chunk.items)
                    .filter_map(|item| {
                        if let DisplayItem::TextRun { text, rect, .. } = item {
                            Some((text.clone(), *rect))
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                text_rects(&result),
                text_rects(&expected),
                "{mode}, {empty}"
            );
            assert_eq!(
                text_rects(&result)
                    .iter()
                    .map(|(text, _)| text.as_str())
                    .collect::<Vec<_>>(),
                vec!["first", "last"]
            );
            assert!(result.actions.is_empty());
        }
    }
}

#[test]
fn entirely_empty_xhtml_paragraphs_produce_no_display_or_action_records() {
    let publication = XhtmlAdapter
        .import("<html><body><p/><p><span/></p></body></html>")
        .unwrap();
    let result = layout_actions(&publication, 100.0);
    assert!(result.actions.is_empty());
    for chunk in &result.chunks {
        assert!(chunk.items.is_empty());
        assert!(chunk.hit_regions.is_empty());
        assert!(chunk.accessibility_ranges.is_empty());
    }
}

#[test]
fn entity_link_text_keeps_decoded_labels_and_raw_action_identity_when_wrapped() {
    let input = r#"<html><body><p title="日本">日本<a href="https://example.com?a=1&amp;b=2">日本 &amp; &#x1F600;</a>後</p></body></html>"#;
    let publication = XhtmlAdapter.import(input).unwrap();
    let start = input[..input.find("<a ").unwrap()].chars().count() as u32;
    let end = input[..input.find("</a>").unwrap() + 4].chars().count() as u32;
    for width in [20.0, 200.0] {
        let result = layout_actions(&publication, width);
        assert_eq!(result.actions.len(), 1);
        assert!(
            matches!(&result.actions[0], Action::Link { source, target, .. }
            if *source == SourceRange::new(start, end) && target == "https://example.com?a=1&b=2")
        );
        let mut label = String::new();
        for record in result
            .chunks
            .iter()
            .flat_map(|chunk| &chunk.accessibility_ranges)
            .filter(|record| record.role == AccessibilityRole::Link)
        {
            assert_eq!(record.source, SourceRange::new(start, end));
            assert_eq!(record.action_id, Some(result.actions[0].id()));
            label.push_str(record.label.as_deref().unwrap());
        }
        assert_eq!(label, "日本 & 😀");
    }
}

fn publication_with_inline_image(inlines: Vec<Inline>, source: SourceRange) -> Publication {
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph { inlines, source }],
        style: ResolvedStyle::default(),
    };
    let mut publication = Publication::new(vec![section]);
    publication.assets.push(Asset {
        id: AssetId(9),
        kind: AssetKind::Image,
        intrinsic_size: Size::new(48.0, 24.0),
        mime_type: "image/png".to_string(),
    });
    publication
}

#[test]
fn layout_result_exposes_an_empty_action_table_for_plain_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "本文".to_string(),
                source: SourceRange::new(0, 2),
            }],
            source: SourceRange::new(0, 2),
        }],
        style: ResolvedStyle::default(),
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 100.0,
            },
        )
        .unwrap();

    assert!(result.actions.is_empty());
    assert_eq!(ActionId(1).0, 1);
    let public_action = Action::Link {
        id: ActionId(1),
        section_id: SectionId(1),
        source: SourceRange::new(0, 2),
        target: "https://example.com".to_string(),
    };
    let public_note = Action::Note {
        id: ActionId(2),
        section_id: SectionId(1),
        source: SourceRange::new(2, 3),
        note_id: "note-1".to_string(),
    };

    assert_eq!(public_action.id(), ActionId(1));
    assert_eq!(public_note.id(), ActionId(2));
    assert!(matches!(
        public_action,
        Action::Link {
            id: ActionId(1),
            section_id: SectionId(1),
            source: SourceRange { start: 0, end: 2 },
            target,
        } if target == "https://example.com"
    ));
}

#[test]
fn action_table_follows_link_then_note_source_traversal_order() {
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Link {
                    target: "https://example.com/article".to_string(),
                    inlines: vec![Inline::Text {
                        text: "abcd".to_string(),
                        source: SourceRange::new(10, 14),
                    }],
                    source: SourceRange::new(10, 14),
                },
                Inline::NoteRef {
                    note_id: "note-1".to_string(),
                    source: SourceRange::new(14, 15),
                },
            ],
            source: SourceRange::new(10, 15),
        }],
        style: ResolvedStyle::default(),
    };

    let result = layout_actions(&Publication::new(vec![section]), 20.0);
    let link_hits = result.chunks[0]
        .hit_regions
        .iter()
        .filter(|record| record.kind == HitKind::Link)
        .collect::<Vec<_>>();
    let link_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .filter(|record| record.role == AccessibilityRole::Link)
        .collect::<Vec<_>>();
    let note_hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|record| record.kind == HitKind::Note)
        .expect("expected note hit region");
    let note_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|record| record.role == AccessibilityRole::Note)
        .expect("expected note accessibility range");

    assert_eq!(result.actions.len(), 2);
    assert!(matches!(
        &result.actions[0],
        Action::Link {
            id: ActionId(1),
            section_id: SectionId(7),
            source: SourceRange { start: 10, end: 14 },
            target,
        } if target == "https://example.com/article"
    ));
    assert!(matches!(
        &result.actions[1],
        Action::Note {
            id: ActionId(2),
            section_id: SectionId(7),
            source: SourceRange { start: 14, end: 15 },
            note_id,
        } if note_id == "note-1"
    ));
    assert_eq!(link_hits.len(), 2);
    assert!(link_hits
        .iter()
        .all(|record| record.action_id == Some(ActionId(1))));
    assert!(link_accessibility
        .iter()
        .all(|record| record.action_id == Some(ActionId(1))));
    assert_eq!(note_hit.action_id, Some(ActionId(2)));
    assert_eq!(note_accessibility.action_id, Some(ActionId(2)));
}

#[test]
fn action_ids_do_not_deduplicate_sibling_links_with_identical_metadata() {
    let shared_source = SourceRange::new(10, 11);
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Link {
                    target: "first".to_string(),
                    inlines: vec![Inline::Text {
                        text: "a".to_string(),
                        source: shared_source,
                    }],
                    source: shared_source,
                },
                Inline::Link {
                    target: "second".to_string(),
                    inlines: vec![Inline::Text {
                        text: "b".to_string(),
                        source: shared_source,
                    }],
                    source: shared_source,
                },
            ],
            source: shared_source,
        }],
        style: ResolvedStyle::default(),
    };

    let result = layout_actions(&Publication::new(vec![section]), 100.0);

    assert_eq!(result.actions.len(), 2);
    assert_eq!(result.actions[0].id(), ActionId(1));
    assert_eq!(result.actions[1].id(), ActionId(2));
    assert!(matches!(
        &result.actions[0],
        Action::Link { target, .. } if target == "first"
    ));
    assert!(matches!(
        &result.actions[1],
        Action::Link { target, .. } if target == "second"
    ));
}

#[test]
fn action_table_metadata_is_stable_across_viewport_widths() {
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Link {
                    target: "https://example.com/long".to_string(),
                    inlines: vec![Inline::Text {
                        text: "abcdefgh".to_string(),
                        source: SourceRange::new(0, 8),
                    }],
                    source: SourceRange::new(0, 8),
                },
                Inline::NoteRef {
                    note_id: "note".to_string(),
                    source: SourceRange::new(8, 9),
                },
            ],
            source: SourceRange::new(0, 9),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);

    let narrow = layout_actions(&publication, 20.0);
    let wide = layout_actions(&publication, 100.0);

    assert_eq!(narrow.actions, wide.actions);
    assert_eq!(
        narrow.actions.iter().map(Action::id).collect::<Vec<_>>(),
        vec![ActionId(1), ActionId(2)]
    );
}

#[test]
fn action_empty_link_preserves_ordinary_child_semantics() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: String::new(),
            inlines: vec![
                Inline::Text {
                    text: "a".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: Some("cover".to_string()),
                    source: SourceRange::new(1, 2),
                },
            ],
            source: SourceRange::new(0, 2),
        }],
        SourceRange::new(0, 2),
    );

    let result = layout_actions(&publication, 100.0);
    let image_item = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image { source, rect, .. } => Some((*source, *rect)),
            _ => None,
        })
        .expect("expected image display item");
    let image_hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|record| record.kind == HitKind::Image)
        .expect("expected image hit region");
    let image_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|record| record.role == AccessibilityRole::Image)
        .expect("expected image accessibility range");

    assert!(result.actions.is_empty());
    assert!(result.chunks[0].hit_regions.iter().any(|record| {
        record.kind == HitKind::Text
            && record.source == SourceRange::new(0, 1)
            && record.action_id.is_none()
    }));
    assert!(result.chunks[0].accessibility_ranges.iter().any(|record| {
        record.role == AccessibilityRole::Text
            && record.label.as_deref() == Some("a")
            && record.action_id.is_none()
    }));
    assert_eq!(image_item.0, SourceRange::new(1, 2));
    assert_eq!(image_hit.source, SourceRange::new(1, 2));
    assert_eq!(image_hit.action_id, None);
    assert_eq!(image_hit.rects, vec![image_item.1]);
    assert_eq!(image_accessibility.source, SourceRange::new(1, 2));
    assert_eq!(image_accessibility.action_id, None);
    assert_eq!(image_accessibility.label.as_deref(), Some("cover"));
    assert_eq!(image_accessibility.rects, vec![image_item.1]);
}

#[test]
fn action_empty_note_keeps_marker_with_text_semantics() {
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::NoteRef {
                note_id: String::new(),
                source: SourceRange::new(0, 0),
            }],
            source: SourceRange::new(0, 0),
        }],
        style: ResolvedStyle::default(),
    };

    let result = layout_actions(&Publication::new(vec![section]), 100.0);
    let marker_rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::NoteRef {
                note_id,
                marker,
                rect,
                ..
            } => Some((note_id.as_str(), marker.as_str(), *rect)),
            _ => None,
        })
        .expect("expected note marker display item");
    let hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|record| record.source == SourceRange::new(0, 0))
        .expect("expected empty note hit region");
    let accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|record| record.source == SourceRange::new(0, 0))
        .expect("expected empty note accessibility range");

    assert!(result.actions.is_empty());
    assert_eq!(marker_rect.0, "");
    assert_eq!(marker_rect.1, "*");
    assert_eq!(hit.kind, HitKind::Text);
    assert_eq!(hit.action_id, None);
    assert_eq!(hit.rects, vec![marker_rect.2]);
    assert_eq!(accessibility.role, AccessibilityRole::Text);
    assert_eq!(accessibility.action_id, None);
    assert_eq!(accessibility.label.as_deref(), Some("*"));
    assert_eq!(accessibility.rects, vec![marker_rect.2]);
}

#[test]
fn action_whitespace_link_and_note_payloads_are_not_empty() {
    let section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Link {
                    target: " ".to_string(),
                    inlines: vec![Inline::Text {
                        text: "a".to_string(),
                        source: SourceRange::new(0, 1),
                    }],
                    source: SourceRange::new(0, 1),
                },
                Inline::NoteRef {
                    note_id: " ".to_string(),
                    source: SourceRange::new(1, 2),
                },
            ],
            source: SourceRange::new(0, 2),
        }],
        style: ResolvedStyle::default(),
    };

    let result = layout_actions(&Publication::new(vec![section]), 100.0);

    assert_eq!(result.actions.len(), 2);
    assert!(matches!(
        &result.actions[0],
        Action::Link { target, .. } if target == " "
    ));
    assert!(matches!(
        &result.actions[1],
        Action::Note { note_id, .. } if note_id == " "
    ));
}

#[test]
fn action_nested_links_are_rejected_even_with_empty_payloads() {
    for (outer_target, inner_target) in [("outer", "inner"), ("", "inner"), ("outer", ""), ("", "")]
    {
        let section = Section {
            id: SectionId(7),
            title: None,
            blocks: vec![Block::Paragraph {
                inlines: vec![Inline::Link {
                    target: outer_target.to_string(),
                    inlines: vec![Inline::Link {
                        target: inner_target.to_string(),
                        inlines: vec![Inline::Text {
                            text: "a".to_string(),
                            source: SourceRange::new(0, 1),
                        }],
                        source: SourceRange::new(0, 1),
                    }],
                    source: SourceRange::new(0, 1),
                }],
                source: SourceRange::new(0, 1),
            }],
            style: ResolvedStyle::default(),
        };

        let result = LayoutEngine::new(MockShaper::new(10.0)).layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        );

        assert_eq!(
            result,
            Err(KumiCoreError::Layout("interactive inline cannot be nested")),
            "outer={outer_target:?}, inner={inner_target:?}"
        );
    }
}

#[test]
fn action_note_inside_link_is_rejected_even_with_empty_payloads() {
    for (target, note_id) in [("outer", "note"), ("", "note"), ("outer", ""), ("", "")] {
        let section = Section {
            id: SectionId(7),
            title: None,
            blocks: vec![Block::Paragraph {
                inlines: vec![Inline::Link {
                    target: target.to_string(),
                    inlines: vec![Inline::NoteRef {
                        note_id: note_id.to_string(),
                        source: SourceRange::new(0, 1),
                    }],
                    source: SourceRange::new(0, 1),
                }],
                source: SourceRange::new(0, 1),
            }],
            style: ResolvedStyle::default(),
        };

        let result = LayoutEngine::new(MockShaper::new(10.0)).layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        );

        assert_eq!(
            result,
            Err(KumiCoreError::Layout("interactive inline cannot be nested")),
            "target={target:?}, note_id={note_id:?}"
        );
    }
}

#[test]
fn action_builder_state_is_isolated_after_nested_interaction_error() {
    let engine = LayoutEngine::new(MockShaper::new(10.0));
    let invalid_section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Link {
                target: "outer".to_string(),
                inlines: vec![Inline::Link {
                    target: "inner".to_string(),
                    inlines: vec![Inline::Text {
                        text: "a".to_string(),
                        source: SourceRange::new(0, 1),
                    }],
                    source: SourceRange::new(0, 1),
                }],
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let invalid_result = engine.layout_publication(
        &Publication::new(vec![invalid_section]),
        ViewportSpec {
            width: 100.0,
            height: 600.0,
        },
    );
    assert_eq!(
        invalid_result,
        Err(KumiCoreError::Layout("interactive inline cannot be nested"))
    );

    let valid_section = Section {
        id: SectionId(7),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Link {
                target: "valid".to_string(),
                inlines: vec![Inline::Text {
                    text: "b".to_string(),
                    source: SourceRange::new(1, 2),
                }],
                source: SourceRange::new(1, 2),
            }],
            source: SourceRange::new(1, 2),
        }],
        style: ResolvedStyle::default(),
    };
    let valid_result = engine
        .layout_publication(
            &Publication::new(vec![valid_section]),
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(valid_result.actions.len(), 1);
    assert_eq!(valid_result.actions[0].id(), ActionId(1));
}

#[test]
fn action_link_owns_descendant_text_and_image_semantics() {
    let link_source = SourceRange::new(0, 3);
    let image_source = SourceRange::new(2, 3);
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "https://example.com/cover".to_string(),
            inlines: vec![
                Inline::Text {
                    text: "ab".to_string(),
                    source: SourceRange::new(0, 2),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: Some("cover".to_string()),
                    source: image_source,
                },
            ],
            source: link_source,
        }],
        link_source,
    );

    let result = layout_actions(&publication, 100.0);
    let image_rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image { source, rect, .. } => Some((*source, *rect)),
            _ => None,
        })
        .expect("expected linked image display item");
    let image_hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|record| record.rects == vec![image_rect.1])
        .expect("expected semantic record for linked image");
    let image_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|record| record.rects == vec![image_rect.1])
        .expect("expected accessibility record for linked image");

    assert_eq!(result.actions.len(), 1);
    assert_eq!(image_rect.0, image_source);
    assert!(result.chunks[0]
        .hit_regions
        .iter()
        .all(|record| record.kind == HitKind::Link));
    assert!(result.chunks[0]
        .accessibility_ranges
        .iter()
        .all(|record| record.role == AccessibilityRole::Link));
    assert!(result.chunks[0]
        .hit_regions
        .iter()
        .all(|record| { record.source == link_source && record.action_id == Some(ActionId(1)) }));
    assert!(result.chunks[0]
        .accessibility_ranges
        .iter()
        .all(|record| { record.source == link_source && record.action_id == Some(ActionId(1)) }));
    assert_eq!(image_hit.kind, HitKind::Link);
    assert_eq!(image_accessibility.role, AccessibilityRole::Link);
    assert_eq!(image_accessibility.label.as_deref(), Some("cover"));
    assert!(!result.chunks[0]
        .hit_regions
        .iter()
        .any(|record| { record.kind == HitKind::Image && record.rects == vec![image_rect.1] }));
    assert!(!result.chunks[0].accessibility_ranges.iter().any(|record| {
        record.role == AccessibilityRole::Image && record.rects == vec![image_rect.1]
    }));
}

#[test]
fn action_link_partitions_text_image_text_semantics_exactly() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "target".to_string(),
            inlines: vec![
                Inline::Text {
                    text: "a".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: None,
                    source: SourceRange::new(1, 2),
                },
                Inline::Text {
                    text: "b".to_string(),
                    source: SourceRange::new(2, 3),
                },
            ],
            source: SourceRange::new(0, 3),
        }],
        SourceRange::new(0, 3),
    );

    let result = layout_actions(&publication, 100.0);

    assert_text_image_text_link_semantics(
        &result,
        [
            Rect::new(0.0, 0.0, 10.0, 24.0),
            Rect::new(10.0, 0.0, 48.0, 24.0),
            Rect::new(58.0, 0.0, 10.0, 24.0),
        ],
        Rect::new(10.0, 0.0, 48.0, 24.0),
        ["a", "ab", "b"],
    );
}

#[test]
fn action_link_partitions_image_at_wrap_boundary_without_placeholder_labels() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "target".to_string(),
            inlines: vec![
                Inline::Text {
                    text: "a".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: None,
                    source: SourceRange::new(1, 2),
                },
                Inline::Text {
                    text: "b".to_string(),
                    source: SourceRange::new(2, 3),
                },
            ],
            source: SourceRange::new(0, 3),
        }],
        SourceRange::new(0, 3),
    );

    let result = layout_actions(&publication, 58.0);

    assert_text_image_text_link_semantics(
        &result,
        [
            Rect::new(0.0, 0.0, 10.0, 24.0),
            Rect::new(10.0, 0.0, 48.0, 24.0),
            Rect::new(0.0, 24.0, 10.0, 24.0),
        ],
        Rect::new(10.0, 0.0, 48.0, 24.0),
        ["a", "ab", "b"],
    );
}

fn assert_text_image_text_link_semantics(
    result: &LayoutResult,
    expected_rects: [Rect; 3],
    image_rect: Rect,
    expected_labels: [&str; 3],
) {
    let chunk = &result.chunks[0];
    let link_hits = chunk
        .hit_regions
        .iter()
        .filter(|record| record.kind == HitKind::Link)
        .collect::<Vec<_>>();
    let link_accessibility = chunk
        .accessibility_ranges
        .iter()
        .filter(|record| record.role == AccessibilityRole::Link)
        .collect::<Vec<_>>();
    let display_image_rect = chunk
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected linked image display item");

    assert_eq!(display_image_rect, image_rect);
    assert_eq!(chunk.hit_regions.len(), 3);
    assert_eq!(chunk.accessibility_ranges.len(), 3);
    assert_eq!(link_hits.len(), 3);
    assert_eq!(link_accessibility.len(), 3);
    for expected_rect in expected_rects {
        assert_eq!(
            link_hits
                .iter()
                .filter(|record| record.rects == vec![expected_rect])
                .count(),
            1,
            "missing or duplicate hit rectangle {expected_rect:?}"
        );
        assert_eq!(
            link_accessibility
                .iter()
                .filter(|record| record.rects == vec![expected_rect])
                .count(),
            1,
            "missing or duplicate accessibility rectangle {expected_rect:?}"
        );
    }
    assert!(link_hits
        .iter()
        .filter(|record| record.rects != vec![image_rect])
        .all(|record| !record.rects[0].intersects(image_rect)));
    assert!(link_accessibility
        .iter()
        .filter(|record| record.rects != vec![image_rect])
        .all(|record| !record.rects[0].intersects(image_rect)));
    assert!(link_hits
        .iter()
        .all(|record| record.action_id == Some(ActionId(1))));
    assert!(link_accessibility
        .iter()
        .all(|record| record.action_id == Some(ActionId(1))));
    assert!(link_accessibility.iter().all(|record| !record
        .label
        .as_deref()
        .unwrap_or_default()
        .contains('\u{fffc}')));
    for expected_label in expected_labels {
        assert_eq!(
            link_accessibility
                .iter()
                .filter(|record| record.label.as_deref() == Some(expected_label))
                .count(),
            1,
            "missing or duplicate accessibility label {expected_label:?}"
        );
    }
}

#[test]
fn action_linked_image_label_prefers_non_empty_alt_text() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "target".to_string(),
            inlines: vec![
                Inline::Text {
                    text: "descendant".to_string(),
                    source: SourceRange::new(0, 10),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: Some("alt".to_string()),
                    source: SourceRange::new(10, 11),
                },
            ],
            source: SourceRange::new(0, 11),
        }],
        SourceRange::new(0, 11),
    );

    assert_eq!(linked_image_accessibility_label(&publication), "alt");
}

#[test]
fn action_linked_image_label_falls_back_to_all_descendant_text() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "target".to_string(),
            inlines: vec![
                Inline::Text {
                    text: "T".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::Ruby {
                    base: "R".to_string(),
                    ruby: "ruby".to_string(),
                    source: SourceRange::new(1, 2),
                },
                Inline::TateChuYoko {
                    text: "12".to_string(),
                    source: SourceRange::new(2, 4),
                },
                Inline::Emphasis {
                    inlines: vec![Inline::Text {
                        text: "E".to_string(),
                        source: SourceRange::new(4, 5),
                    }],
                    source: SourceRange::new(4, 5),
                },
                Inline::Span {
                    inlines: vec![Inline::Text {
                        text: "S".to_string(),
                        source: SourceRange::new(5, 6),
                    }],
                    source: SourceRange::new(5, 6),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: Some(String::new()),
                    source: SourceRange::new(6, 7),
                },
            ],
            source: SourceRange::new(0, 7),
        }],
        SourceRange::new(0, 7),
    );

    assert_eq!(linked_image_accessibility_label(&publication), "TR12ES");
}

#[test]
fn action_linked_image_label_falls_back_to_target() {
    let publication = publication_with_inline_image(
        vec![Inline::Link {
            target: "https://example.com/image".to_string(),
            inlines: vec![Inline::InlineImage {
                asset_id: AssetId(9),
                alt_text: None,
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        SourceRange::new(0, 1),
    );

    assert_eq!(
        linked_image_accessibility_label(&publication),
        "https://example.com/image"
    );
}

fn linked_image_accessibility_label(publication: &Publication) -> String {
    let result = layout_actions(publication, 200.0);
    let image_rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected linked image display item");

    result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|record| record.rects == vec![image_rect])
        .and_then(|record| record.label.clone())
        .expect("expected linked image accessibility label")
}

#[test]
fn layout_result_deserializes_payloads_without_action_fields() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "legacy".to_string(),
                source: SourceRange::new(0, 6),
            }],
            source: SourceRange::new(0, 6),
        }],
        style: ResolvedStyle::default(),
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 100.0,
            },
        )
        .unwrap();
    let mut legacy_payload = serde_json::to_value(result).unwrap();
    let payload = legacy_payload.as_object_mut().unwrap();

    assert!(payload.remove("actions").is_some());
    for chunk in payload.get_mut("chunks").unwrap().as_array_mut().unwrap() {
        let chunk = chunk.as_object_mut().unwrap();
        for records_key in ["hit_regions", "accessibility_ranges"] {
            for record in chunk.get_mut(records_key).unwrap().as_array_mut().unwrap() {
                assert!(record
                    .as_object_mut()
                    .unwrap()
                    .remove("action_id")
                    .is_some());
            }
        }
    }

    let restored: LayoutResult = serde_json::from_value(legacy_payload).unwrap();

    assert!(restored.actions.is_empty());
    assert!(!restored.chunks[0].hit_regions.is_empty());
    assert!(!restored.chunks[0].accessibility_ranges.is_empty());
    assert!(restored
        .chunks
        .iter()
        .flat_map(|chunk| &chunk.hit_regions)
        .all(|record| record.action_id.is_none()));
    assert!(restored
        .chunks
        .iter()
        .flat_map(|chunk| &chunk.accessibility_ranges)
        .all(|record| record.action_id.is_none()));
}

#[test]
fn text_display_item_keeps_source_and_baseline() {
    let item = DisplayItem::TextRun {
        source: SourceRange::new(0, 4),
        text: "test".to_string(),
        rect: Rect::new(0.0, 0.0, 32.0, 24.0),
        baseline: 16.0,
        style: ResolvedStyle::default(),
    };

    assert_eq!(item.source(), SourceRange::new(0, 4));
}

#[test]
fn hit_region_can_identify_link_geometry() {
    let region = HitRegion {
        source: SourceRange::new(10, 20),
        action_id: None,
        rects: vec![Rect::new(0.0, 0.0, 80.0, 24.0)],
        kind: HitKind::Link,
    };

    assert_eq!(region.kind, HitKind::Link);
}

#[test]
fn chunk_builder_groups_blocks_by_limit() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![
            Block::Paragraph {
                inlines: vec![],
                source: SourceRange::new(0, 10),
            },
            Block::Paragraph {
                inlines: vec![],
                source: SourceRange::new(10, 20),
            },
            Block::Paragraph {
                inlines: vec![],
                source: SourceRange::new(20, 30),
            },
        ],
        style: ResolvedStyle::default(),
    };

    let chunks = ChunkBuilder::new(2).build_for_section(
        &section,
        ChunkDependencies {
            style_version: StyleVersion(1),
            font_version: FontVersion(1),
            viewport_width: 320.0,
            writing_mode: section.style.writing_mode,
        },
    );

    assert_eq!(chunks.len(), 2);
    assert_eq!(chunks[0].block_range, 0..2);
    assert_eq!(chunks[1].block_range, 2..3);
}

#[test]
fn layout_engine_turns_paragraph_into_text_runs() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "abcdef".to_string(),
                source: SourceRange::new(0, 6),
            }],
            source: SourceRange::new(0, 6),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let engine = LayoutEngine::new(MockShaper::new(10.0));

    let result = engine
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 25.0,
                height: 600.0,
            },
        )
        .unwrap();

    let first_chunk = &result.chunks[0];
    assert_eq!(first_chunk.items.len(), 3);
    assert_eq!(first_chunk.items[0].source(), SourceRange::new(0, 2));
}

#[test]
fn layout_engine_result_records_document_version_and_viewport() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "metadata".to_string(),
                source: SourceRange::new(0, 8),
            }],
            source: SourceRange::new(0, 8),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let viewport = ViewportSpec {
        width: 123.0,
        height: 456.0,
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(&publication, viewport)
        .unwrap();

    assert_eq!(result.document_version, DocumentVersion(1));
    assert_eq!(result.viewport, viewport);
}

#[test]
fn layout_engine_places_block_figures_without_decoding_images() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Figure {
            asset_id: AssetId(7),
            caption: None,
            alt_text: Some("diagram".to_string()),
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let mut publication = Publication::new(vec![section]);
    publication.assets.push(Asset {
        id: AssetId(7),
        kind: AssetKind::Image,
        intrinsic_size: Size::new(640.0, 320.0),
        mime_type: "image/png".to_string(),
    });

    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 320.0,
                height: 600.0,
            },
        )
        .unwrap();

    match &result.chunks[0].items[0] {
        DisplayItem::Image {
            rect,
            intrinsic_size,
            ..
        } => {
            assert_eq!(*intrinsic_size, Size::new(640.0, 320.0));
            assert_eq!(rect.size.width, 320.0);
            assert_eq!(rect.size.height, 160.0);
        }
        other => panic!("expected image item, got {other:?}"),
    }
}

#[test]
fn layout_engine_emits_rule_item_for_separator_block() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Separator {
            source: SourceRange::new(0, 3),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 320.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].bounds.size.height, 24.0);
    assert!(result.chunks[0].hit_regions.is_empty());
    assert!(result.chunks[0].accessibility_ranges.is_empty());
    match &result.chunks[0].items[0] {
        DisplayItem::Rule { source, rect } => {
            assert_eq!(*source, SourceRange::new(0, 3));
            assert_eq!(rect.origin.x, 0.0);
            assert_eq!(rect.origin.y, 12.0);
            assert_eq!(rect.size.width, 320.0);
            assert_eq!(rect.size.height, 1.0);
        }
        other => panic!("expected rule item, got {other:?}"),
    }
}

#[test]
fn layout_engine_lays_out_blockquote_paragraph_with_indent() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::BlockQuote {
            blocks: vec![Block::Paragraph {
                inlines: vec![Inline::Text {
                    text: "quote".to_string(),
                    source: SourceRange::new(1, 6),
                }],
                source: SourceRange::new(1, 6),
            }],
            source: SourceRange::new(0, 7),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].items.len(), 1);
    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(1, 6));
            assert_eq!(text, "quote");
            assert_eq!(rect.origin.x, 16.0);
            assert_eq!(rect.origin.y, 0.0);
            assert_eq!(rect.size.width, 50.0);
            assert_eq!(rect.size.height, 24.0);
        }
        other => panic!("expected text run item, got {other:?}"),
    }
}

#[test]
fn layout_engine_lays_out_list_item_with_marker() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::List {
            items: vec![ListItem {
                blocks: vec![Block::Paragraph {
                    inlines: vec![Inline::Text {
                        text: "item".to_string(),
                        source: SourceRange::new(2, 6),
                    }],
                    source: SourceRange::new(2, 6),
                }],
                source: SourceRange::new(0, 6),
            }],
            source: SourceRange::new(0, 6),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].items.len(), 2);
    match &result.chunks[0].items[0] {
        DisplayItem::ListMarker {
            source,
            marker,
            rect,
            ..
        } => {
            assert_eq!(*source, SourceRange::new(0, 6));
            assert_eq!(marker, "-");
            assert_eq!(rect.origin.x, 0.0);
            assert_eq!(rect.origin.y, 0.0);
            assert_eq!(rect.size.width, 16.0);
            assert_eq!(rect.size.height, 24.0);
        }
        other => panic!("expected list marker item, got {other:?}"),
    }
    match &result.chunks[0].items[1] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(2, 6));
            assert_eq!(text, "item");
            assert_eq!(rect.origin.x, 24.0);
            assert_eq!(rect.origin.y, 0.0);
            assert_eq!(rect.size.width, 40.0);
            assert_eq!(rect.size.height, 24.0);
        }
        other => panic!("expected text run item, got {other:?}"),
    }
}

#[test]
fn layout_engine_lays_out_note_block_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::NoteBlock {
            inlines: vec![Inline::Text {
                text: "note".to_string(),
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].items.len(), 1);
    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(0, 4));
            assert_eq!(text, "note");
            assert_eq!(rect.origin.x, 0.0);
            assert_eq!(rect.origin.y, 0.0);
            assert_eq!(rect.size.width, 40.0);
            assert_eq!(rect.size.height, 24.0);
        }
        other => panic!("expected text run item, got {other:?}"),
    }
}

#[test]
fn layout_engine_offsets_blockquote_link_regions() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::BlockQuote {
            blocks: vec![Block::Paragraph {
                inlines: vec![Inline::Link {
                    target: "https://example.com".to_string(),
                    inlines: vec![Inline::Text {
                        text: "go".to_string(),
                        source: SourceRange::new(1, 3),
                    }],
                    source: SourceRange::new(1, 3),
                }],
                source: SourceRange::new(1, 3),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].hit_regions.len(), 1);
    let link_region = result.chunks[0]
        .hit_regions
        .iter()
        .find(|region| region.kind == HitKind::Link)
        .unwrap();
    assert_eq!(link_region.source, SourceRange::new(1, 3));
    assert_eq!(link_region.action_id, Some(ActionId(1)));
    assert_eq!(link_region.rects, vec![Rect::new(16.0, 0.0, 20.0, 24.0)]);

    let link_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.role == AccessibilityRole::Link)
        .unwrap();
    assert_eq!(link_accessibility.action_id, Some(ActionId(1)));
    assert_eq!(
        link_accessibility.rects,
        vec![Rect::new(16.0, 0.0, 20.0, 24.0)]
    );
}

#[test]
fn layout_engine_offsets_chunks_by_prior_block_height() {
    let blocks = (0..9)
        .map(|index| {
            let start = index * 4;
            Block::Paragraph {
                inlines: vec![Inline::Text {
                    text: "line".to_string(),
                    source: SourceRange::new(start, start + 4),
                }],
                source: SourceRange::new(start, start + 4),
            }
        })
        .collect();
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks,
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks.len(), 2);
    assert_eq!(result.chunks[0].bounds.origin.y, 0.0);
    assert_eq!(result.chunks[0].bounds.size.height, 192.0);
    assert_eq!(result.chunks[1].bounds.origin.y, 192.0);
    assert_eq!(result.chunks[1].bounds.size.height, 24.0);
    match &result.chunks[1].items[0] {
        DisplayItem::TextRun { rect, .. } => {
            assert_eq!(rect.origin.y, 192.0);
            assert_eq!(rect.size.height, 24.0);
        }
        other => panic!("expected text run item, got {other:?}"),
    }
}

#[test]
fn simple_publication_layout_matches_snapshot() {
    let section = Section {
        id: SectionId(1),
        title: Some("Start".to_string()),
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "abcdef".to_string(),
                source: SourceRange::new(0, 6),
            }],
            source: SourceRange::new(0, 6),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 25.0,
                height: 600.0,
            },
        )
        .unwrap();

    insta::assert_json_snapshot!(result);
}

#[test]
fn layout_engine_moves_the_previous_character_with_a_comma_to_avoid_overflow() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "あい、う".to_string(),
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 20.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].items[0].source(), SourceRange::new(0, 1));
    assert_eq!(result.chunks[0].items[1].source(), SourceRange::new(1, 3));
    assert_eq!(result.chunks[0].items[2].source(), SourceRange::new(3, 4));
}

#[test]
fn layout_engine_emits_ruby_display_item() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Ruby {
                base: "猫".to_string(),
                ruby: "ねこ".to_string(),
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let ruby_item = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::RubyText {
                source,
                base_rect,
                ruby_text,
                ruby_rect,
                ..
            } => Some((*source, *base_rect, ruby_text.as_str(), *ruby_rect)),
            _ => None,
        })
        .expect("expected RubyText item");

    assert_eq!(ruby_item.0, SourceRange::new(0, 1));
    assert_eq!(ruby_item.1.origin.x, 0.0);
    assert_eq!(ruby_item.1.size.width, 10.0);
    assert_eq!(ruby_item.2, "ねこ");
    assert!(ruby_item.3.origin.y < ruby_item.1.origin.y);
    assert!(ruby_item.3.origin.y >= 0.0);
}

#[test]
fn layout_engine_positions_ruby_after_preceding_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "吾輩は".to_string(),
                    source: SourceRange::new(0, 3),
                },
                Inline::Ruby {
                    base: "猫".to_string(),
                    ruby: "ねこ".to_string(),
                    source: SourceRange::new(3, 4),
                },
            ],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let base_rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::RubyText { base_rect, .. } => Some(*base_rect),
            _ => None,
        })
        .expect("expected RubyText item");

    assert_eq!(base_rect.origin.x, 30.0);
    assert_eq!(base_rect.size.width, 10.0);
}

#[test]
fn layout_engine_places_vertical_ruby_to_the_right_of_its_base() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Ruby {
                base: "猫".to_string(),
                ruby: "ねこ".to_string(),
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style,
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 100.0,
            },
        )
        .unwrap();

    let (base_rect, ruby_rect) = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::RubyText {
                base_rect,
                ruby_rect,
                ..
            } => Some((*base_rect, *ruby_rect)),
            _ => None,
        })
        .expect("expected vertical ruby item");

    assert_eq!(base_rect, Rect::new(76.0, 0.0, 16.0, 10.0));
    assert!(!base_rect.intersects(ruby_rect));
    assert_eq!(result.chunks[0].bounds.origin.x, base_rect.origin.x);
    assert_eq!(ruby_rect, Rect::new(92.0, 0.0, 7.0, 10.0));
}

#[test]
fn layout_engine_emits_link_hit_region() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Link {
                target: "https://example.com".to_string(),
                inlines: vec![Inline::Text {
                    text: "link".to_string(),
                    source: SourceRange::new(0, 4),
                }],
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let link_region = result.chunks[0]
        .hit_regions
        .iter()
        .find(|region| region.kind == HitKind::Link)
        .expect("expected link hit region");

    assert_eq!(link_region.source, SourceRange::new(0, 4));
    assert_eq!(link_region.rects[0].origin.x, 0.0);
    assert_eq!(link_region.rects[0].size.width, 40.0);
}

#[test]
fn layout_engine_positions_link_after_preceding_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "see ".to_string(),
                    source: SourceRange::new(0, 4),
                },
                Inline::Link {
                    target: "https://example.com".to_string(),
                    inlines: vec![Inline::Text {
                        text: "link".to_string(),
                        source: SourceRange::new(4, 8),
                    }],
                    source: SourceRange::new(4, 8),
                },
            ],
            source: SourceRange::new(0, 8),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let link_region = result.chunks[0]
        .hit_regions
        .iter()
        .find(|region| region.kind == HitKind::Link)
        .expect("expected link hit region");

    assert_eq!(link_region.source, SourceRange::new(4, 8));
    assert_eq!(link_region.rects[0].origin.x, 40.0);
    assert_eq!(link_region.rects[0].size.width, 40.0);
}

#[test]
fn layout_engine_emits_text_accessibility_ranges() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "abcd".to_string(),
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 25.0,
                height: 600.0,
            },
        )
        .unwrap();

    let ranges = &result.chunks[0].accessibility_ranges;
    assert_eq!(ranges.len(), 2);
    assert_eq!(ranges[0].role, AccessibilityRole::Text);
    assert_eq!(ranges[0].source, SourceRange::new(0, 2));
    assert_eq!(ranges[0].label.as_deref(), Some("ab"));
    assert_eq!(ranges[1].source, SourceRange::new(2, 4));
    assert_eq!(ranges[1].label.as_deref(), Some("cd"));
}

#[test]
fn layout_engine_emits_link_accessibility_range() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Link {
                target: "https://example.com".to_string(),
                inlines: vec![Inline::Text {
                    text: "link".to_string(),
                    source: SourceRange::new(0, 4),
                }],
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let range = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.role == AccessibilityRole::Link)
        .expect("expected link accessibility range");

    assert_eq!(range.source, SourceRange::new(0, 4));
    assert_eq!(range.label.as_deref(), Some("link"));
    assert_eq!(range.rects[0].size.width, 40.0);
    assert!(!result.chunks[0]
        .accessibility_ranges
        .iter()
        .any(|range| range.role == AccessibilityRole::Text));
}

#[test]
fn layout_engine_emits_image_accessibility_range_with_alt_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Figure {
            asset_id: AssetId(7),
            caption: None,
            alt_text: Some("diagram".to_string()),
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let mut publication = Publication::new(vec![section]);
    publication.assets.push(Asset {
        id: AssetId(7),
        kind: AssetKind::Image,
        intrinsic_size: Size::new(640.0, 320.0),
        mime_type: "image/png".to_string(),
    });

    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 320.0,
                height: 600.0,
            },
        )
        .unwrap();

    let range = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.role == AccessibilityRole::Image)
        .expect("expected image accessibility range");

    assert_eq!(range.source, SourceRange::new(0, 1));
    assert_eq!(range.label.as_deref(), Some("diagram"));
    assert_eq!(range.rects[0].size.width, 320.0);
}

#[test]
fn layout_engine_emits_inline_image_item() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::InlineImage {
                asset_id: AssetId(9),
                alt_text: Some("icon".to_string()),
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let mut publication = Publication::new(vec![section]);
    publication.assets.push(Asset {
        id: AssetId(9),
        kind: AssetKind::Image,
        intrinsic_size: Size::new(48.0, 24.0),
        mime_type: "image/png".to_string(),
    });

    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let image = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image {
                source,
                asset_id,
                rect,
                ..
            } => Some((*source, *asset_id, *rect)),
            _ => None,
        })
        .expect("expected inline image item");

    assert_eq!(image.0, SourceRange::new(0, 1));
    assert_eq!(image.1, AssetId(9));
    assert_eq!(image.2.origin.x, 0.0);
    assert_eq!(image.2.size.height, 24.0);
    assert_eq!(image.2.size.width, 48.0);
    assert!(!result.chunks[0]
        .items
        .iter()
        .any(|item| matches!(item, DisplayItem::TextRun { .. })));
}

#[test]
fn layout_engine_positions_inline_image_after_preceding_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "ab".to_string(),
                    source: SourceRange::new(0, 2),
                },
                Inline::InlineImage {
                    asset_id: AssetId(9),
                    alt_text: Some("icon".to_string()),
                    source: SourceRange::new(2, 3),
                },
            ],
            source: SourceRange::new(0, 3),
        }],
        style: ResolvedStyle::default(),
    };
    let mut publication = Publication::new(vec![section]);
    publication.assets.push(Asset {
        id: AssetId(9),
        kind: AssetKind::Image,
        intrinsic_size: Size::new(48.0, 24.0),
        mime_type: "image/png".to_string(),
    });

    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let image_rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Image { rect, .. } => Some(*rect),
            _ => None,
        })
        .expect("expected inline image item");
    let image_hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|region| region.kind == HitKind::Image)
        .expect("expected inline image hit region");
    let image_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.role == AccessibilityRole::Image)
        .expect("expected inline image accessibility range");

    assert_eq!(image_rect.origin.x, 20.0);
    assert_eq!(image_hit.rects[0], image_rect);
    assert_eq!(image_accessibility.rects[0], image_rect);
    assert_eq!(image_accessibility.label.as_deref(), Some("icon"));
}

#[test]
fn layout_engine_places_vertical_text_as_right_to_left_columns() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };

    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "abcd".to_string(),
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style,
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 25.0,
            },
        )
        .unwrap();

    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(0, 2));
            assert_eq!(text, "ab");
            assert_eq!(rect.origin.x, 76.0);
            assert_eq!(rect.origin.y, 0.0);
            assert_eq!(rect.size.width, 24.0);
            assert_eq!(rect.size.height, 20.0);
        }
        other => panic!("expected text run, got {other:?}"),
    }

    match &result.chunks[0].items[1] {
        DisplayItem::TextRun { source, rect, .. } => {
            assert_eq!(*source, SourceRange::new(2, 4));
            assert_eq!(rect.origin.x, 52.0);
            assert_eq!(rect.origin.y, 0.0);
        }
        other => panic!("expected text run, got {other:?}"),
    }

    assert_eq!(
        result.chunks[0].hit_regions[0].rects[0],
        match &result.chunks[0].items[0] {
            DisplayItem::TextRun { rect, .. } => *rect,
            other => panic!("expected text run, got {other:?}"),
        }
    );
    assert_eq!(
        result.chunks[0].accessibility_ranges[0].rects[0],
        result.chunks[0].hit_regions[0].rects[0]
    );
}

#[test]
fn layout_engine_emits_emphasis_mark_decoration() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Emphasis {
                inlines: vec![Inline::Text {
                    text: "猫".to_string(),
                    source: SourceRange::new(0, 1),
                }],
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let decoration = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Decoration { source, rect, kind } => Some((*source, *rect, *kind)),
            _ => None,
        })
        .expect("expected emphasis decoration");

    assert_eq!(decoration.0, SourceRange::new(0, 1));
    assert_eq!(decoration.1.origin.x, 0.0);
    assert!(decoration.1.origin.y >= 0.0);
    assert_eq!(decoration.1.size.width, 10.0);
    assert_eq!(decoration.2, DecorationKind::EmphasisMark);
}

#[test]
fn layout_engine_positions_emphasis_after_preceding_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "ab".to_string(),
                    source: SourceRange::new(0, 2),
                },
                Inline::Emphasis {
                    inlines: vec![Inline::Text {
                        text: "cd".to_string(),
                        source: SourceRange::new(2, 4),
                    }],
                    source: SourceRange::new(2, 4),
                },
            ],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let decoration = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Decoration { source, rect, kind } => Some((*source, *rect, *kind)),
            _ => None,
        })
        .expect("expected emphasis decoration");

    assert_eq!(decoration.0, SourceRange::new(2, 4));
    assert_eq!(decoration.1.origin.x, 20.0);
    assert_eq!(decoration.1.size.width, 20.0);
    assert_eq!(decoration.2, DecorationKind::EmphasisMark);
}

#[test]
fn layout_engine_keeps_emphasis_marks_when_the_range_wraps() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Emphasis {
                inlines: vec![Inline::Text {
                    text: "abcd".to_string(),
                    source: SourceRange::new(0, 4),
                }],
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 20.0,
                height: 100.0,
            },
        )
        .unwrap();

    let decorations = result.chunks[0]
        .items
        .iter()
        .filter_map(|item| match item {
            DisplayItem::Decoration { source, rect, kind } => Some((*source, *rect, *kind)),
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(
        decorations,
        vec![
            (
                SourceRange::new(0, 4),
                Rect::new(0.0, 0.0, 20.0, 4.0),
                DecorationKind::EmphasisMark,
            ),
            (
                SourceRange::new(0, 4),
                Rect::new(0.0, 28.0, 20.0, 4.0),
                DecorationKind::EmphasisMark,
            ),
        ]
    );
}

#[test]
fn layout_engine_places_vertical_emphasis_marks_to_the_right_of_text() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Emphasis {
                inlines: vec![Inline::Text {
                    text: "猫".to_string(),
                    source: SourceRange::new(0, 1),
                }],
                source: SourceRange::new(0, 1),
            }],
            source: SourceRange::new(0, 1),
        }],
        style,
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 100.0,
            },
        )
        .unwrap();

    let rect = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::Decoration {
                rect,
                kind: DecorationKind::EmphasisMark,
                ..
            } => Some(*rect),
            _ => None,
        })
        .expect("expected vertical emphasis decoration");

    assert_eq!(rect, Rect::new(96.0, 0.0, 4.0, 10.0));
}

#[test]
fn layout_engine_keeps_link_regions_when_the_range_wraps() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Link {
                target: "https://example.com".to_string(),
                inlines: vec![Inline::Text {
                    text: "abcd".to_string(),
                    source: SourceRange::new(0, 4),
                }],
                source: SourceRange::new(0, 4),
            }],
            source: SourceRange::new(0, 4),
        }],
        style: ResolvedStyle::default(),
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 20.0,
                height: 100.0,
            },
        )
        .unwrap();

    let link_regions = result.chunks[0]
        .hit_regions
        .iter()
        .filter(|region| region.kind == HitKind::Link)
        .collect::<Vec<_>>();
    let link_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .filter(|range| range.role == AccessibilityRole::Link)
        .collect::<Vec<_>>();

    assert_eq!(link_regions.len(), 2);
    assert_eq!(link_regions[0].source, SourceRange::new(0, 4));
    assert_eq!(link_regions[0].rects, vec![Rect::new(0.0, 0.0, 20.0, 24.0)]);
    assert_eq!(link_regions[1].source, SourceRange::new(0, 4));
    assert_eq!(
        link_regions[1].rects,
        vec![Rect::new(0.0, 24.0, 20.0, 24.0)]
    );
    assert_eq!(link_accessibility.len(), 2);
    assert_eq!(link_accessibility[0].source, SourceRange::new(0, 4));
    assert_eq!(link_accessibility[0].label.as_deref(), Some("ab"));
    assert_eq!(link_accessibility[0].rects, link_regions[0].rects);
    assert_eq!(link_accessibility[1].source, SourceRange::new(0, 4));
    assert_eq!(link_accessibility[1].label.as_deref(), Some("cd"));
    assert_eq!(link_accessibility[1].rects, link_regions[1].rects);
}

#[test]
fn layout_engine_emits_tate_chu_yoko_display_item() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::TateChuYoko {
                text: "12".to_string(),
                source: SourceRange::new(0, 2),
            }],
            source: SourceRange::new(0, 2),
        }],
        style,
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let tate_chu_yoko = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::TateChuYoko {
                source, text, rect, ..
            } => Some((*source, text.as_str(), *rect)),
            _ => None,
        })
        .expect("expected tate chu yoko display item");

    assert_eq!(tate_chu_yoko.0, SourceRange::new(0, 2));
    assert_eq!(tate_chu_yoko.1, "12");
    assert_eq!(tate_chu_yoko.2.origin.x, 76.0);
    assert_eq!(tate_chu_yoko.2.origin.y, 0.0);
    assert_eq!(tate_chu_yoko.2.size.width, 24.0);
    assert_eq!(tate_chu_yoko.2.size.height, 16.0);
    let accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.source == SourceRange::new(0, 2))
        .expect("expected tate chu yoko accessibility range");
    assert_eq!(accessibility.role, AccessibilityRole::Text);
    assert_eq!(accessibility.label.as_deref(), Some("12"));
    assert_eq!(accessibility.rects, vec![tate_chu_yoko.2]);
}

#[test]
fn vertical_tate_chu_yoko_moves_to_the_next_column_when_one_em_does_not_fit() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "年".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::TateChuYoko {
                    text: "12".to_string(),
                    source: SourceRange::new(1, 3),
                },
            ],
            source: SourceRange::new(0, 3),
        }],
        style,
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 25.0,
            },
        )
        .unwrap();

    let text_run = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::TextRun {
                source, text, rect, ..
            } => Some((*source, text.as_str(), *rect)),
            _ => None,
        })
        .expect("expected text run");
    let tate_chu_yoko = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::TateChuYoko { source, rect, .. } => Some((*source, *rect)),
            _ => None,
        })
        .expect("expected tate chu yoko display item");

    assert_eq!(text_run.0, SourceRange::new(0, 1));
    assert_eq!(text_run.1, "年");
    assert_eq!(text_run.2.origin.x, 76.0);
    assert_eq!(text_run.2.size.height, 10.0);
    assert_eq!(tate_chu_yoko.0, SourceRange::new(1, 3));
    assert_eq!(tate_chu_yoko.1.origin.x, 52.0);
    assert_eq!(tate_chu_yoko.1.origin.y, 0.0);
    assert_eq!(tate_chu_yoko.1.size.width, 24.0);
    assert_eq!(tate_chu_yoko.1.size.height, 16.0);
}

#[test]
fn layout_engine_emits_note_reference_item_hit_region_and_accessibility() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::Text {
                    text: "a".to_string(),
                    source: SourceRange::new(0, 1),
                },
                Inline::NoteRef {
                    note_id: "1".to_string(),
                    source: SourceRange::new(1, 2),
                },
            ],
            source: SourceRange::new(0, 2),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let note_item = result.chunks[0]
        .items
        .iter()
        .find_map(|item| match item {
            DisplayItem::NoteRef {
                source,
                note_id,
                marker,
                rect,
                ..
            } => Some((*source, note_id.as_str(), marker.as_str(), *rect)),
            _ => None,
        })
        .expect("expected note reference item");
    let note_hit = result.chunks[0]
        .hit_regions
        .iter()
        .find(|region| region.kind == HitKind::Note)
        .expect("expected note hit region");
    let note_accessibility = result.chunks[0]
        .accessibility_ranges
        .iter()
        .find(|range| range.role == AccessibilityRole::Note)
        .expect("expected note accessibility range");

    assert_eq!(note_item.0, SourceRange::new(1, 2));
    assert_eq!(note_item.1, "1");
    assert_eq!(note_item.2, "1");
    assert_eq!(note_item.3.origin.x, 10.0);
    assert_eq!(note_item.3.size.width, 10.0);
    assert_eq!(note_hit.source, SourceRange::new(1, 2));
    assert_eq!(note_hit.rects[0], note_item.3);
    assert_eq!(note_accessibility.source, SourceRange::new(1, 2));
    assert_eq!(note_accessibility.label.as_deref(), Some("1"));
    assert_eq!(note_accessibility.rects[0], note_item.3);
    let text = result.chunks[0]
        .items
        .iter()
        .filter_map(|item| match item {
            DisplayItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect::<String>();
    assert_eq!(text, "a");
}

#[test]
fn layout_engine_keeps_tate_chu_yoko_uncompressed_in_horizontal_text() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![
                Inline::TateChuYoko {
                    text: "12".to_string(),
                    source: SourceRange::new(0, 2),
                },
                Inline::NoteRef {
                    note_id: "*".to_string(),
                    source: SourceRange::new(2, 3),
                },
            ],
            source: SourceRange::new(0, 3),
        }],
        style: ResolvedStyle::default(),
    };
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &Publication::new(vec![section]),
            ViewportSpec {
                width: 100.0,
                height: 600.0,
            },
        )
        .unwrap();

    let mut atoms = result.chunks[0].items.iter().filter_map(|item| match item {
        DisplayItem::TateChuYoko { rect, .. } | DisplayItem::NoteRef { rect, .. } => Some(*rect),
        _ => None,
    });
    let tate_chu_yoko = atoms.next().expect("expected tate chu yoko item");
    let note = atoms.next().expect("expected note item");

    assert_eq!(tate_chu_yoko.size.width, 20.0);
    assert_eq!(note.origin.x, 20.0);
}

#[test]
fn layout_engine_keeps_the_space_after_a_single_punctuation_mark() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Text {
                text: "あ、い".to_string(),
                source: SourceRange::new(0, 3),
            }],
            source: SourceRange::new(0, 3),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 30.0,
                height: 600.0,
            },
        )
        .unwrap();

    assert_eq!(result.chunks[0].items.len(), 1);
    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(0, 3));
            assert_eq!(text, "あ、い");
            assert_eq!(rect.size.width, 30.0);
        }
        other => panic!("expected text run, got {other:?}"),
    }
}

#[test]
fn layout_engine_flattens_span_inline_children() {
    let section = Section {
        id: SectionId(1),
        title: None,
        blocks: vec![Block::Paragraph {
            inlines: vec![Inline::Span {
                inlines: vec![Inline::Text {
                    text: "span text".to_string(),
                    source: SourceRange::new(0, 9),
                }],
                source: SourceRange::new(0, 9),
            }],
            source: SourceRange::new(0, 9),
        }],
        style: ResolvedStyle::default(),
    };
    let publication = Publication::new(vec![section]);
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        )
        .unwrap();

    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(0, 9));
            assert_eq!(text, "span text");
            assert_eq!(rect.size.width, 90.0);
        }
        other => panic!("expected text run, got {other:?}"),
    }
}

#[test]
fn ruby_stays_with_the_whole_base_on_wrapped_lines_and_across_chunks() {
    for mode in ["horizontal-tb", "vertical-rl"] {
        let input = format!(
            "<html><body data-kumi-writing-mode='{mode}'>{}</body></html>",
            "<p>駅の<ruby>待合<rt>まちあい</rt></ruby>室</p>".repeat(9)
        );
        let publication = XhtmlAdapter.import(&input).unwrap();
        let viewport = match mode {
            "horizontal-tb" => ViewportSpec {
                width: 48.0,
                height: 640.0,
            },
            _ => ViewportSpec {
                width: 640.0,
                height: 48.0,
            },
        };
        let result = LayoutEngine::new(MockShaper::new(16.0))
            .layout_publication(&publication, viewport)
            .unwrap();
        assert!(result.chunks.len() > 1);
        let mut bases = vec![];
        let mut annotations = vec![];
        for chunk in result.chunks {
            for item in chunk.items {
                match item {
                    DisplayItem::RubyText {
                        base_rect,
                        ruby_rect,
                        ruby_text,
                        ..
                    } => {
                        assert_eq!(ruby_text, "まちあい");
                        assert!(
                            ruby_rect.bottom() <= base_rect.origin.y + 0.001
                                || ruby_rect.origin.x >= base_rect.right() - 0.001
                        );
                        assert!(ruby_rect.origin.x >= chunk.bounds.origin.x - 0.001);
                        assert!(ruby_rect.origin.y >= chunk.bounds.origin.y - 0.001);
                        assert!(ruby_rect.right() <= chunk.bounds.right() + 0.001);
                        assert!(ruby_rect.bottom() <= chunk.bounds.bottom() + 0.001);
                        annotations.push(ruby_rect);
                    }
                    DisplayItem::TextRun { rect, text, .. } => {
                        assert!(text == "駅の" || text == "待合室");
                        bases.push(rect);
                    }
                    _ => {}
                }
            }
        }
        assert_eq!(annotations.len(), 9);
        assert_eq!(bases.len(), 18);
        for ruby in annotations {
            // 小数の列幅を加減したときの丸め誤差を許容する。
            assert!(
                bases.iter().all(|r| {
                    let dx = r.right().min(ruby.right()) - r.origin.x.max(ruby.origin.x);
                    let dy = r.bottom().min(ruby.bottom()) - r.origin.y.max(ruby.origin.y);
                    dx.min(dy) < 0.001
                }),
                "{ruby:?}"
            );
        }
    }
}

#[test]
fn tate_chu_yoko_has_one_em_between_the_previous_and_next_character() {
    let input = "<html><body data-kumi-writing-mode='vertical-rl'><p>今<span data-kumi-tcy='true'>12</span>日</p></body></html>";
    let layout = layout_actions(&XhtmlAdapter.import(input).unwrap(), 100.0);
    let mut runs = layout.chunks[0].items.iter().filter_map(|item| match item {
        DisplayItem::TextRun { rect, .. } => Some(*rect),
        _ => None,
    });
    let before = runs.next().unwrap();
    let after = runs.next().unwrap();
    assert_eq!(after.origin.y - before.bottom(), 16.0);
    assert!(layout.chunks[0].items.iter().any(|item| matches!(
        item, DisplayItem::TateChuYoko { rect, .. }
        if rect.origin.y == before.bottom() && rect.bottom() == after.origin.y
    )));
}

#[test]
fn ruby_keeps_a_uniform_pitch_across_paragraphs_and_chunks() {
    let input = format!(
        "<html><body>{}<p><span><ruby>澪<rt>みお</rt></ruby></span></p><p>駅</p></body></html>",
        "<p>傘</p>".repeat(8)
    );
    let mut book = XhtmlAdapter.import(&input).unwrap();
    for mode in [WritingMode::HorizontalTb, WritingMode::VerticalRl] {
        for (font, line_height, pitch) in
            [(16.0, 24.0, 24.0), (16.0, 40.0, 40.0), (20.0, 22.0, 30.0)]
        {
            let style = &mut book.sections[0].style;
            style.font_size = font;
            style.line_height = line_height;
            style.writing_mode = mode;
            let layout = LayoutEngine::new(MockShaper::new(font))
                .layout_publication(
                    &book,
                    ViewportSpec {
                        width: 600.0,
                        height: 600.0,
                    },
                )
                .unwrap();
            assert_eq!(layout.chunks.len(), 2);
            let mut positions = Vec::new();
            let mut readings = 0;
            for item in layout.chunks.iter().flat_map(|chunk| &chunk.items) {
                match item {
                    DisplayItem::TextRun { rect, .. } => positions.push(match mode {
                        WritingMode::HorizontalTb => rect.origin.y,
                        WritingMode::VerticalRl => -rect.origin.x,
                    }),
                    DisplayItem::RubyText {
                        base_rect,
                        ruby_rect,
                        ..
                    } => {
                        readings += 1;
                        let (body, thickness, gap) = match mode {
                            WritingMode::HorizontalTb => (
                                base_rect.size.height,
                                ruby_rect.size.height,
                                base_rect.origin.y - ruby_rect.bottom(),
                            ),
                            WritingMode::VerticalRl => (
                                base_rect.size.width,
                                ruby_rect.size.width,
                                ruby_rect.origin.x - base_rect.right(),
                            ),
                        };
                        assert_eq!(body, font);
                        assert!((0.4 * font..=0.5 * font).contains(&thickness));
                        assert!((0.0..=font / 16.0).contains(&gap));
                        assert!(pitch - body - thickness - gap >= font / 16.0);
                    }
                    _ => {}
                }
            }
            assert_eq!(readings, 1);
            assert_eq!(positions.len(), 10);
            for pair in positions.windows(2) {
                assert_eq!(pair[1] - pair[0], pitch);
            }
        }
    }
}
