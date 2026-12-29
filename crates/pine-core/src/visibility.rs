use serde::{Deserialize, Serialize};

use crate::display_list::LayoutResult;
use crate::geometry::Rect;
use crate::source::{ChunkId, SectionId};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkVisibilityIndex {
    chunks: Vec<VisibleChunkBounds>,
}

impl ChunkVisibilityIndex {
    pub fn from_layout(layout: &LayoutResult) -> Self {
        let mut chunks = layout
            .chunks
            .iter()
            .enumerate()
            .map(|(chunk_index, chunk)| VisibleChunkBounds {
                section_id: chunk.section_id,
                chunk_id: chunk.chunk_id,
                chunk_index,
                bounds: chunk.bounds,
            })
            .collect::<Vec<_>>();
        chunks.sort_by(|left, right| {
            left.bounds
                .origin
                .y
                .total_cmp(&right.bounds.origin.y)
                .then_with(|| left.bounds.origin.x.total_cmp(&right.bounds.origin.x))
                .then_with(|| left.section_id.0.cmp(&right.section_id.0))
                .then_with(|| left.chunk_id.0.cmp(&right.chunk_id.0))
        });
        Self { chunks }
    }

    pub fn visible_chunk_ids(&self, viewport: Rect) -> Vec<ChunkId> {
        let mut ids = Vec::new();
        self.visible_chunk_ids_into(viewport, &mut ids);
        ids
    }

    pub fn visible_chunk_ids_into(&self, viewport: Rect, output: &mut Vec<ChunkId>) {
        output.clear();
        output.extend(
            self.visible_chunk_iter(viewport)
                .map(|chunk| chunk.chunk_id),
        );
    }

    pub fn visible_chunk_keys(&self, viewport: Rect) -> Vec<VisibleChunkKey> {
        let mut keys = Vec::new();
        self.visible_chunk_keys_into(viewport, &mut keys);
        keys
    }

    pub fn visible_chunk_keys_into(&self, viewport: Rect, output: &mut Vec<VisibleChunkKey>) {
        output.clear();
        output.extend(
            self.visible_chunk_iter(viewport)
                .map(|chunk| VisibleChunkKey {
                    section_id: chunk.section_id,
                    chunk_id: chunk.chunk_id,
                }),
        );
    }

    pub fn visible_chunks(&self, viewport: Rect) -> Vec<VisibleChunkBounds> {
        let mut chunks = Vec::new();
        self.visible_chunks_into(viewport, &mut chunks);
        chunks
    }

    pub fn visible_chunks_into(&self, viewport: Rect, output: &mut Vec<VisibleChunkBounds>) {
        output.clear();
        output.extend(self.visible_chunk_iter(viewport).copied());
    }

    fn visible_chunk_iter(&self, viewport: Rect) -> impl Iterator<Item = &VisibleChunkBounds> + '_ {
        let first_candidate = self.first_candidate(viewport.origin.y);
        self.chunks[first_candidate..]
            .iter()
            .take_while(move |chunk| chunk.bounds.origin.y < viewport.bottom())
            .filter(move |chunk| chunk.bounds.intersects(viewport))
    }

    fn first_candidate(&self, viewport_top: f32) -> usize {
        self.chunks
            .partition_point(|chunk| chunk.bounds.bottom() <= viewport_top)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VisibleChunkKey {
    pub section_id: SectionId,
    pub chunk_id: ChunkId,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VisibleChunkBounds {
    pub section_id: SectionId,
    pub chunk_id: ChunkId,
    pub chunk_index: usize,
    pub bounds: Rect,
}
