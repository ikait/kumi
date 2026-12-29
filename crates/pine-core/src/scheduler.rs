use serde::{Deserialize, Serialize};

use crate::chunk::Chunk;
use crate::source::{ChunkId, SectionId};

#[derive(Debug, Default, Clone)]
pub struct LayoutScheduler;

impl LayoutScheduler {
    pub fn new() -> Self {
        Self
    }

    pub fn schedule(&self, chunks: &[Chunk], viewport: SchedulerViewport) -> Vec<LayoutTask> {
        let mut tasks = Vec::new();
        self.schedule_into(chunks, viewport, &mut tasks);
        tasks
    }

    pub fn schedule_into(
        &self,
        chunks: &[Chunk],
        viewport: SchedulerViewport,
        output: &mut Vec<LayoutTask>,
    ) {
        output.clear();
        output.extend(chunks.iter().map(|chunk| {
            let distance = chunk_distance(chunk.id, viewport.current_chunk);
            LayoutTask {
                section_id: chunk.section_id,
                chunk_id: chunk.id,
                priority: priority_for_chunk(chunk, viewport, distance),
                distance,
                order: order_for_chunk(chunk, viewport),
            }
        }));

        output.sort_by_key(|task| {
            (
                task.priority,
                task.order,
                task.section_id.0,
                task.chunk_id.0,
            )
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchedulerViewport {
    pub current_section: SectionId,
    pub current_chunk: ChunkId,
    pub near_chunk_radius: u32,
    pub scroll_direction: ScrollDirection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScrollDirection {
    Forward,
    Backward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayoutTask {
    pub section_id: SectionId,
    pub chunk_id: ChunkId,
    pub priority: u8,
    pub distance: u32,
    pub order: u32,
}

fn priority_for_chunk(chunk: &Chunk, viewport: SchedulerViewport, distance: u32) -> u8 {
    if chunk.section_id == viewport.current_section && distance <= viewport.near_chunk_radius {
        1
    } else if chunk.section_id == viewport.current_section
        && is_ahead(chunk.id, viewport.current_chunk, viewport.scroll_direction)
    {
        2
    } else if chunk.section_id == viewport.current_section {
        3
    } else {
        4
    }
}

fn order_for_chunk(chunk: &Chunk, viewport: SchedulerViewport) -> u32 {
    if chunk.section_id != viewport.current_section {
        return chunk.section_id.0.abs_diff(viewport.current_section.0) * 10_000 + chunk.id.0;
    }

    match viewport.scroll_direction {
        ScrollDirection::Forward | ScrollDirection::Backward => {
            chunk_distance(chunk.id, viewport.current_chunk)
        }
    }
}

fn is_ahead(chunk_id: ChunkId, current_chunk: ChunkId, direction: ScrollDirection) -> bool {
    match direction {
        ScrollDirection::Forward => chunk_id.0 > current_chunk.0,
        ScrollDirection::Backward => chunk_id.0 < current_chunk.0,
    }
}

fn chunk_distance(chunk_id: ChunkId, current_chunk: ChunkId) -> u32 {
    chunk_id.0.abs_diff(current_chunk.0)
}
