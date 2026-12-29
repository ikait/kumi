use std::ops::Range;

use serde::{Deserialize, Serialize};

use crate::model::{Block, Section};
use crate::source::{ChunkId, FontVersion, SectionId, SourceRange, StyleVersion};
use crate::style::WritingMode;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Chunk {
    pub id: ChunkId,
    pub section_id: SectionId,
    pub block_range: Range<usize>,
    pub source: SourceRange,
    pub dependencies: ChunkDependencies,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChunkDependencies {
    pub style_version: StyleVersion,
    pub font_version: FontVersion,
    pub viewport_width: f32,
    pub writing_mode: WritingMode,
}

#[derive(Debug, Clone)]
pub struct ChunkBuilder {
    max_blocks_per_chunk: usize,
}

impl ChunkBuilder {
    pub fn new(max_blocks_per_chunk: usize) -> Self {
        Self {
            max_blocks_per_chunk: max_blocks_per_chunk.max(1),
        }
    }

    pub fn build_for_section(
        &self,
        section: &Section,
        dependencies: ChunkDependencies,
    ) -> Vec<Chunk> {
        section
            .blocks
            .chunks(self.max_blocks_per_chunk)
            .enumerate()
            .map(|(chunk_index, blocks)| {
                let start = chunk_index * self.max_blocks_per_chunk;
                let end = start + blocks.len();
                let source = blocks
                    .iter()
                    .map(block_source)
                    .reduce(SourceRange::join)
                    .unwrap_or(SourceRange::new(0, 0));

                Chunk {
                    id: ChunkId(chunk_index as u32),
                    section_id: section.id,
                    block_range: start..end,
                    source,
                    dependencies,
                }
            })
            .collect()
    }
}

fn block_source(block: &Block) -> SourceRange {
    block.source()
}
