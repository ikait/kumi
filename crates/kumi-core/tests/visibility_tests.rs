use kumi_core::display_list::{ChunkLayout, LayoutResult};
use kumi_core::geometry::Rect;
use kumi_core::layout::ViewportSpec;
use kumi_core::source::{ChunkId, DocumentVersion, SectionId, SourceRange};
use kumi_core::visibility::{ChunkVisibilityIndex, VisibleChunkKey};

#[test]
fn rect_intersects_when_edges_overlap_with_area() {
    let viewport = Rect::new(0.0, 10.0, 100.0, 20.0);

    assert!(viewport.intersects(Rect::new(0.0, 29.0, 100.0, 10.0)));
    assert!(viewport.intersects(Rect::new(50.0, 0.0, 20.0, 20.0)));
    assert!(!viewport.intersects(Rect::new(0.0, 30.0, 100.0, 10.0)));
    assert!(!viewport.intersects(Rect::new(100.0, 10.0, 10.0, 10.0)));
}

#[test]
fn visibility_index_returns_chunks_intersecting_viewport() {
    let layout = layout_result(vec![
        chunk(0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk(1, Rect::new(0.0, 100.0, 320.0, 100.0)),
        chunk(2, Rect::new(0.0, 200.0, 320.0, 100.0)),
        chunk(3, Rect::new(0.0, 300.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);

    assert_eq!(
        index.visible_chunk_ids(Rect::new(0.0, 150.0, 320.0, 120.0)),
        vec![ChunkId(1), ChunkId(2)]
    );
}

#[test]
fn visibility_index_keeps_results_ordered_by_chunk_bounds() {
    let layout = layout_result(vec![
        chunk(2, Rect::new(0.0, 200.0, 320.0, 100.0)),
        chunk(0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk(1, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);

    assert_eq!(
        index.visible_chunk_ids(Rect::new(0.0, 50.0, 320.0, 220.0)),
        vec![ChunkId(0), ChunkId(1), ChunkId(2)]
    );
}

#[test]
fn visibility_index_preserves_section_identity() {
    let layout = layout_result(vec![
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(2, 0, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);

    let visible = index.visible_chunks(Rect::new(0.0, 50.0, 320.0, 120.0));

    assert_eq!(visible.len(), 2);
    assert_eq!(visible[0].section_id, SectionId(1));
    assert_eq!(visible[0].chunk_id, ChunkId(0));
    assert_eq!(visible[1].section_id, SectionId(2));
    assert_eq!(visible[1].chunk_id, ChunkId(0));
}

#[test]
fn visibility_index_preserves_source_chunk_indices() {
    let layout = layout_result(vec![
        chunk_in_section(1, 2, Rect::new(0.0, 200.0, 320.0, 100.0)),
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(1, 1, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);

    let visible = index.visible_chunks(Rect::new(0.0, 0.0, 320.0, 250.0));

    assert_eq!(
        visible
            .iter()
            .map(|chunk| (chunk.chunk_id, chunk.chunk_index))
            .collect::<Vec<_>>(),
        vec![(ChunkId(0), 1), (ChunkId(1), 2), (ChunkId(2), 0)]
    );
}

#[test]
fn visibility_index_returns_section_aware_chunk_keys() {
    let layout = layout_result(vec![
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(2, 0, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);

    assert_eq!(
        index.visible_chunk_keys(Rect::new(0.0, 50.0, 320.0, 120.0)),
        vec![
            VisibleChunkKey {
                section_id: SectionId(1),
                chunk_id: ChunkId(0),
            },
            VisibleChunkKey {
                section_id: SectionId(2),
                chunk_id: ChunkId(0),
            },
        ]
    );
}

#[test]
fn visibility_index_writes_visible_chunks_into_reusable_buffer() {
    let layout = layout_result(vec![
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(2, 0, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);
    let mut visible = index.visible_chunks(Rect::new(0.0, 0.0, 320.0, 250.0));

    index.visible_chunks_into(Rect::new(0.0, 110.0, 320.0, 20.0), &mut visible);

    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].section_id, SectionId(2));
    assert_eq!(visible[0].chunk_id, ChunkId(0));
}

#[test]
fn visibility_index_writes_visible_chunk_keys_into_reusable_buffer() {
    let layout = layout_result(vec![
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(2, 0, Rect::new(0.0, 100.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);
    let mut keys = vec![VisibleChunkKey {
        section_id: SectionId(9),
        chunk_id: ChunkId(9),
    }];

    index.visible_chunk_keys_into(Rect::new(0.0, 50.0, 320.0, 120.0), &mut keys);

    assert_eq!(
        keys,
        vec![
            VisibleChunkKey {
                section_id: SectionId(1),
                chunk_id: ChunkId(0),
            },
            VisibleChunkKey {
                section_id: SectionId(2),
                chunk_id: ChunkId(0),
            },
        ]
    );
}

#[test]
fn visibility_index_writes_visible_chunk_ids_into_reusable_buffer() {
    let layout = layout_result(vec![
        chunk_in_section(1, 0, Rect::new(0.0, 0.0, 320.0, 100.0)),
        chunk_in_section(1, 1, Rect::new(0.0, 100.0, 320.0, 100.0)),
        chunk_in_section(1, 2, Rect::new(0.0, 200.0, 320.0, 100.0)),
    ]);
    let index = ChunkVisibilityIndex::from_layout(&layout);
    let mut ids = vec![ChunkId(99)];

    index.visible_chunk_ids_into(Rect::new(0.0, 50.0, 320.0, 120.0), &mut ids);

    assert_eq!(ids, vec![ChunkId(0), ChunkId(1)]);
}

fn layout_result(chunks: Vec<ChunkLayout>) -> LayoutResult {
    LayoutResult::new(
        DocumentVersion(1),
        ViewportSpec {
            width: 320.0,
            height: 600.0,
        },
        Vec::new(),
        chunks,
    )
}

fn chunk(chunk_id: u32, bounds: Rect) -> ChunkLayout {
    chunk_in_section(1, chunk_id, bounds)
}

fn chunk_in_section(section_id: u32, chunk_id: u32, bounds: Rect) -> ChunkLayout {
    ChunkLayout {
        chunk_id: ChunkId(chunk_id),
        section_id: SectionId(section_id),
        source: SourceRange::new(chunk_id, chunk_id + 1),
        bounds,
        items: Vec::new(),
        hit_regions: Vec::new(),
        accessibility_ranges: Vec::new(),
    }
}
