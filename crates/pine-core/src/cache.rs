use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

use crate::display_list::ChunkLayout;
use crate::error::{PineCoreError, Result};
use crate::source::{ChunkId, FontVersion, SectionId, StyleVersion};
use crate::style::WritingMode;
use crate::visibility::VisibleChunkKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkLayoutKey {
    pub section_id: SectionId,
    pub chunk_id: ChunkId,
    pub style_version: StyleVersion,
    pub font_version: FontVersion,
    viewport_width_bits: u32,
    viewport_height_bits: u32,
    pub writing_mode: WritingMode,
}

impl ChunkLayoutKey {
    pub fn new(
        section_id: SectionId,
        chunk_id: ChunkId,
        style_version: StyleVersion,
        font_version: FontVersion,
        viewport_width: f32,
        viewport_height: f32,
        writing_mode: WritingMode,
    ) -> Self {
        Self {
            section_id,
            chunk_id,
            style_version,
            font_version,
            viewport_width_bits: viewport_width.to_bits(),
            viewport_height_bits: viewport_height.to_bits(),
            writing_mode,
        }
    }

    pub fn viewport_width(&self) -> f32 {
        f32::from_bits(self.viewport_width_bits)
    }

    pub fn viewport_height(&self) -> f32 {
        f32::from_bits(self.viewport_height_bits)
    }

    pub fn visible_chunk_key(&self) -> VisibleChunkKey {
        VisibleChunkKey {
            section_id: self.section_id,
            chunk_id: self.chunk_id,
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct LayoutCache {
    entries: Vec<CachedChunkLayout>,
    visible_keys: Vec<ChunkLayoutKey>,
}

impl LayoutCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, key: ChunkLayoutKey, layout: ChunkLayout) -> Result<()> {
        if self.visible_keys.iter().any(|visible| {
            visible.section_id == key.section_id
                && visible.chunk_id == key.chunk_id
                && *visible != key
        }) {
            return Err(PineCoreError::Layout("visible chunk layout is immutable"));
        }

        if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
            entry.layout = layout;
        } else {
            self.entries.push(CachedChunkLayout { key, layout });
        }
        Ok(())
    }

    pub fn get(&self, key: ChunkLayoutKey) -> Option<&ChunkLayout> {
        self.entries
            .iter()
            .find(|entry| entry.key == key)
            .map(|entry| &entry.layout)
    }

    pub fn mark_visible(&mut self, key: ChunkLayoutKey) -> Result<()> {
        if self.get(key).is_none() {
            return Err(PineCoreError::Layout("visible chunk is not cached"));
        }
        if !self.visible_keys.contains(&key) {
            self.visible_keys.push(key);
        }
        Ok(())
    }

    pub fn mark_visible_chunk_key(&mut self, key: VisibleChunkKey) -> Result<()> {
        let cached_key = self
            .entries
            .iter()
            .find(|entry| entry.key.visible_chunk_key() == key)
            .map(|entry| entry.key)
            .ok_or(PineCoreError::Layout("visible chunk is not cached"))?;

        self.mark_visible(cached_key)
    }

    /// 表示中の結果は残し、それ以外を挿入順に破棄する。戻り値は残った件数。
    pub fn trim_to(&mut self, max_entries: usize) -> usize {
        let mut remove = self.entries.len().saturating_sub(max_entries);
        self.entries.retain(|entry| {
            if remove == 0 || self.visible_keys.contains(&entry.key) {
                true
            } else {
                remove -= 1;
                false
            }
        });
        self.entries.len()
    }

    pub fn clear_visible(&mut self) {
        self.visible_keys.clear();
    }
}

#[derive(Debug, Clone)]
struct CachedChunkLayout {
    key: ChunkLayoutKey,
    layout: ChunkLayout,
}

#[derive(Debug, Clone, Default)]
pub struct SharedLayoutCache {
    inner: Arc<Mutex<LayoutCache>>,
}

impl SharedLayoutCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, key: ChunkLayoutKey, layout: ChunkLayout) -> Result<()> {
        self.lock()?.insert(key, layout)
    }

    pub fn get(&self, key: ChunkLayoutKey) -> Result<Option<ChunkLayout>> {
        Ok(self.lock()?.get(key).cloned())
    }

    pub fn mark_visible(&self, key: ChunkLayoutKey) -> Result<()> {
        self.lock()?.mark_visible(key)
    }

    pub fn mark_visible_chunk_key(&self, key: VisibleChunkKey) -> Result<()> {
        self.lock()?.mark_visible_chunk_key(key)
    }

    pub fn trim_to(&self, max_entries: usize) -> Result<usize> {
        Ok(self.lock()?.trim_to(max_entries))
    }

    pub fn clear_visible(&self) -> Result<()> {
        self.lock()?.clear_visible();
        Ok(())
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, LayoutCache>> {
        self.inner
            .lock()
            .map_err(|_| PineCoreError::Layout("layout cache lock is poisoned"))
    }
}
