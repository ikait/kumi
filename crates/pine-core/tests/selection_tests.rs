use pine_core::display_list::{ChunkLayout, DisplayItem, LayoutResult};
use pine_core::geometry::{Rect, Size};
use pine_core::layout::ViewportSpec;
use pine_core::selection::selection_fragments;
use pine_core::source::{AssetId, ChunkId, DocumentVersion, SectionId, SourceRange};
use pine_core::style::{ResolvedStyle, WritingMode};

#[test]
fn selection_fragments_clip_horizontal_text_run_to_source_overlap() {
    let layout = LayoutResult::new(
        DocumentVersion(1),
        test_viewport(),
        Vec::new(),
        vec![ChunkLayout {
            chunk_id: ChunkId(1),
            section_id: SectionId(1),
            source: SourceRange::new(0, 6),
            bounds: Rect::new(0.0, 0.0, 60.0, 24.0),
            items: vec![DisplayItem::TextRun {
                source: SourceRange::new(0, 6),
                text: "abcdef".to_string(),
                rect: Rect::new(0.0, 0.0, 60.0, 24.0),
                baseline: 16.0,
                style: ResolvedStyle::default(),
            }],
            hit_regions: Vec::new(),
            accessibility_ranges: Vec::new(),
        }],
    );

    let fragments = selection_fragments(&layout, SourceRange::new(2, 4));

    assert_eq!(fragments.len(), 1);
    assert_eq!(fragments[0].source, SourceRange::new(2, 4));
    assert_eq!(fragments[0].rect.origin.x, 20.0);
    assert_eq!(fragments[0].rect.origin.y, 0.0);
    assert_eq!(fragments[0].rect.size.width, 20.0);
    assert_eq!(fragments[0].rect.size.height, 24.0);
}

#[test]
fn selection_fragments_clip_vertical_text_run_to_source_overlap() {
    let vertical_style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let layout = LayoutResult::new(
        DocumentVersion(1),
        test_viewport(),
        Vec::new(),
        vec![ChunkLayout {
            chunk_id: ChunkId(1),
            section_id: SectionId(1),
            source: SourceRange::new(0, 4),
            bounds: Rect::new(76.0, 0.0, 24.0, 40.0),
            items: vec![DisplayItem::TextRun {
                source: SourceRange::new(0, 4),
                text: "abcd".to_string(),
                rect: Rect::new(76.0, 0.0, 24.0, 40.0),
                baseline: 16.0,
                style: vertical_style,
            }],
            hit_regions: Vec::new(),
            accessibility_ranges: Vec::new(),
        }],
    );

    let fragments = selection_fragments(&layout, SourceRange::new(1, 3));

    assert_eq!(fragments.len(), 1);
    assert_eq!(fragments[0].source, SourceRange::new(1, 3));
    assert_eq!(fragments[0].rect.origin.x, 76.0);
    assert_eq!(fragments[0].rect.origin.y, 10.0);
    assert_eq!(fragments[0].rect.size.width, 24.0);
    assert_eq!(fragments[0].rect.size.height, 20.0);
}

#[test]
fn selection_fragments_return_full_rects_for_atomic_items() {
    let style = ResolvedStyle {
        writing_mode: WritingMode::VerticalRl,
        ..ResolvedStyle::default()
    };
    let tate_chu_yoko_rect = Rect::new(76.0, 10.0, 24.0, 10.0);
    let image_rect = Rect::new(0.0, 24.0, 48.0, 24.0);
    let layout = LayoutResult::new(
        DocumentVersion(1),
        test_viewport(),
        Vec::new(),
        vec![ChunkLayout {
            chunk_id: ChunkId(1),
            section_id: SectionId(1),
            source: SourceRange::new(2, 7),
            bounds: Rect::new(0.0, 0.0, 100.0, 100.0),
            items: vec![
                DisplayItem::TateChuYoko {
                    source: SourceRange::new(2, 4),
                    text: "12".to_string(),
                    rect: tate_chu_yoko_rect,
                    style,
                },
                DisplayItem::Image {
                    source: SourceRange::new(6, 7),
                    asset_id: AssetId(9),
                    rect: image_rect,
                    intrinsic_size: Size::new(96.0, 48.0),
                },
            ],
            hit_regions: Vec::new(),
            accessibility_ranges: Vec::new(),
        }],
    );

    let fragments = selection_fragments(&layout, SourceRange::new(3, 7));

    assert_eq!(fragments.len(), 2);
    assert_eq!(fragments[0].source, SourceRange::new(3, 4));
    assert_eq!(fragments[0].rect, tate_chu_yoko_rect);
    assert_eq!(fragments[1].source, SourceRange::new(6, 7));
    assert_eq!(fragments[1].rect, image_rect);
}

#[test]
fn selection_fragments_return_full_rect_for_note_reference() {
    let note_rect = Rect::new(10.0, 0.0, 10.0, 24.0);
    let layout = LayoutResult::new(
        DocumentVersion(1),
        test_viewport(),
        Vec::new(),
        vec![ChunkLayout {
            chunk_id: ChunkId(1),
            section_id: SectionId(1),
            source: SourceRange::new(1, 2),
            bounds: Rect::new(0.0, 0.0, 100.0, 24.0),
            items: vec![DisplayItem::NoteRef {
                source: SourceRange::new(1, 2),
                note_id: "1".to_string(),
                marker: "1".to_string(),
                rect: note_rect,
                style: ResolvedStyle::default(),
            }],
            hit_regions: Vec::new(),
            accessibility_ranges: Vec::new(),
        }],
    );

    let fragments = selection_fragments(&layout, SourceRange::new(1, 2));

    assert_eq!(fragments.len(), 1);
    assert_eq!(fragments[0].source, SourceRange::new(1, 2));
    assert_eq!(fragments[0].rect, note_rect);
}

fn test_viewport() -> ViewportSpec {
    ViewportSpec {
        width: 100.0,
        height: 100.0,
    }
}
