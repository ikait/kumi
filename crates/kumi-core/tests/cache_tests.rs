use kumi_core::cache::{ChunkLayoutKey, LayoutCache, SharedLayoutCache};
use kumi_core::display_list::ChunkLayout;
use kumi_core::geometry::Rect;
use kumi_core::source::{ChunkId, FontVersion, SectionId, SourceRange, StyleVersion};
use kumi_core::style::WritingMode;
use kumi_core::visibility::VisibleChunkKey;

#[test]
fn layout_cache_returns_exact_dependency_match() {
    let mut cache = LayoutCache::new();
    let key = layout_key(1, 320.0, 640.0);
    let layout = chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0));

    cache.insert(key, layout.clone()).unwrap();

    assert_eq!(cache.get(key), Some(&layout));
}

#[test]
fn layout_cache_misses_when_dependencies_change() {
    let mut cache = LayoutCache::new();
    let key = layout_key(1, 320.0, 640.0);
    let changed_viewport = layout_key(1, 321.0, 640.0);
    let layout = chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0));

    cache.insert(key, layout).unwrap();

    assert!(cache.get(changed_viewport).is_none());
}

#[test]
fn layout_cache_keys_include_section_id() {
    let section_one = ChunkLayoutKey::new(
        SectionId(1),
        ChunkId(0),
        StyleVersion(1),
        FontVersion(1),
        320.0,
        640.0,
        WritingMode::HorizontalTb,
    );
    let section_two = ChunkLayoutKey::new(
        SectionId(2),
        ChunkId(0),
        StyleVersion(1),
        FontVersion(1),
        320.0,
        640.0,
        WritingMode::HorizontalTb,
    );

    assert_ne!(section_one, section_two);
}

#[test]
fn layout_cache_rejects_silent_replacement_of_visible_chunk() {
    let mut cache = LayoutCache::new();
    let visible_key = layout_key(1, 320.0, 640.0);
    let changed_key = layout_key(1, 321.0, 640.0);

    cache
        .insert(
            visible_key,
            chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0)),
        )
        .unwrap();
    cache.mark_visible(visible_key).unwrap();

    let result = cache.insert(
        changed_key,
        chunk_layout(1, Rect::new(0.0, 0.0, 321.0, 24.0)),
    );

    assert!(result.is_err());
    assert!(cache.get(changed_key).is_none());
    assert_eq!(
        cache.get(visible_key).unwrap().bounds,
        Rect::new(0.0, 0.0, 320.0, 24.0)
    );
}

#[test]
fn layout_cache_allows_replacement_after_visible_locks_are_cleared() {
    let mut cache = LayoutCache::new();
    let visible_key = layout_key(1, 320.0, 640.0);
    let changed_key = layout_key(1, 321.0, 640.0);
    let changed_layout = chunk_layout(1, Rect::new(0.0, 0.0, 321.0, 24.0));

    cache
        .insert(
            visible_key,
            chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0)),
        )
        .unwrap();
    cache.mark_visible(visible_key).unwrap();
    cache.clear_visible();
    cache.insert(changed_key, changed_layout.clone()).unwrap();

    assert_eq!(cache.get(changed_key), Some(&changed_layout));
}

#[test]
fn visible_chunk_lock_does_not_block_same_chunk_id_in_another_section() {
    let mut cache = LayoutCache::new();
    let section_one = section_layout_key(1, 0, 320.0, 640.0);
    let section_two = section_layout_key(2, 0, 320.0, 640.0);
    let section_two_layout = chunk_layout(0, Rect::new(0.0, 24.0, 320.0, 24.0));

    cache
        .insert(
            section_one,
            chunk_layout(0, Rect::new(0.0, 0.0, 320.0, 24.0)),
        )
        .unwrap();
    cache.mark_visible(section_one).unwrap();
    cache
        .insert(section_two, section_two_layout.clone())
        .unwrap();

    assert_eq!(cache.get(section_two), Some(&section_two_layout));
}

#[test]
fn layout_cache_marks_visible_by_visible_chunk_key() {
    let mut cache = LayoutCache::new();
    let cached_key = section_layout_key(2, 0, 320.0, 640.0);
    let changed_key = section_layout_key(2, 0, 321.0, 640.0);

    cache
        .insert(
            cached_key,
            section_chunk_layout(2, 0, Rect::new(0.0, 0.0, 320.0, 24.0)),
        )
        .unwrap();
    cache
        .mark_visible_chunk_key(VisibleChunkKey {
            section_id: SectionId(2),
            chunk_id: ChunkId(0),
        })
        .unwrap();

    let result = cache.insert(
        changed_key,
        section_chunk_layout(2, 0, Rect::new(0.0, 0.0, 321.0, 24.0)),
    );

    assert!(result.is_err());
    assert!(cache.get(changed_key).is_none());
}

#[test]
fn shared_layout_cache_shares_entries_across_clones() {
    let cache = SharedLayoutCache::new();
    let worker_cache = cache.clone();
    let key = layout_key(1, 320.0, 640.0);
    let layout = chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0));

    worker_cache.insert(key, layout.clone()).unwrap();

    assert_eq!(cache.get(key).unwrap(), Some(layout));
}

#[test]
fn shared_layout_cache_shares_visible_locks_across_clones() {
    let cache = SharedLayoutCache::new();
    let worker_cache = cache.clone();
    let visible_key = layout_key(1, 320.0, 640.0);
    let changed_key = layout_key(1, 321.0, 640.0);

    cache
        .insert(
            visible_key,
            chunk_layout(1, Rect::new(0.0, 0.0, 320.0, 24.0)),
        )
        .unwrap();
    worker_cache.mark_visible(visible_key).unwrap();

    let result = cache.insert(
        changed_key,
        chunk_layout(1, Rect::new(0.0, 0.0, 321.0, 24.0)),
    );

    assert!(result.is_err());
    assert_eq!(cache.get(changed_key).unwrap(), None);
}

fn layout_key(chunk_id: u32, viewport_width: f32, viewport_height: f32) -> ChunkLayoutKey {
    section_layout_key(1, chunk_id, viewport_width, viewport_height)
}

fn section_layout_key(
    section_id: u32,
    chunk_id: u32,
    viewport_width: f32,
    viewport_height: f32,
) -> ChunkLayoutKey {
    ChunkLayoutKey::new(
        SectionId(section_id),
        ChunkId(chunk_id),
        StyleVersion(1),
        FontVersion(1),
        viewport_width,
        viewport_height,
        WritingMode::HorizontalTb,
    )
}

fn chunk_layout(chunk_id: u32, bounds: Rect) -> ChunkLayout {
    section_chunk_layout(1, chunk_id, bounds)
}

fn section_chunk_layout(section_id: u32, chunk_id: u32, bounds: Rect) -> ChunkLayout {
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

#[test]
fn trimming_preserves_visible_layout_even_below_capacity() {
    let mut cache = LayoutCache::new();
    let key = layout_key(1, 320., 640.);
    cache
        .insert(key, chunk_layout(1, Rect::new(0., 0., 320., 24.)))
        .unwrap();
    cache.mark_visible(key).unwrap();
    for n in 2..1000 {
        cache
            .insert(
                layout_key(n, 320., 640.),
                chunk_layout(n, Rect::new(0., 0., 320., 24.)),
            )
            .unwrap();
        assert!(cache.trim_to(8) <= 8);
    }
    assert_eq!(cache.trim_to(0), 1);
    assert!(cache.get(key).is_some());
    cache.clear_visible();
    assert_eq!(cache.trim_to(0), 0);
}
