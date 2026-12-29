use serde::{Deserialize, Serialize};

use crate::action::{Action, ActionId};
use crate::geometry::{Rect, Size};
use crate::layout::ViewportSpec;
use crate::source::{AssetId, ChunkId, DocumentVersion, SectionId, SourceRange};
use crate::style::ResolvedStyle;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayoutResult {
    pub document_version: DocumentVersion,
    pub viewport: ViewportSpec,
    #[serde(default)]
    pub actions: Vec<Action>,
    pub chunks: Vec<ChunkLayout>,
}

impl LayoutResult {
    pub fn new(
        document_version: DocumentVersion,
        viewport: ViewportSpec,
        actions: Vec<Action>,
        chunks: Vec<ChunkLayout>,
    ) -> Self {
        Self {
            document_version,
            viewport,
            actions,
            chunks,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChunkLayout {
    pub chunk_id: ChunkId,
    pub section_id: SectionId,
    pub source: SourceRange,
    pub bounds: Rect,
    pub items: Vec<DisplayItem>,
    pub hit_regions: Vec<HitRegion>,
    pub accessibility_ranges: Vec<AccessibilityRange>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum DisplayItem {
    TextRun {
        source: SourceRange,
        text: String,
        rect: Rect,
        baseline: f32,
        style: ResolvedStyle,
    },
    RubyText {
        source: SourceRange,
        base_rect: Rect,
        ruby_text: String,
        ruby_rect: Rect,
        style: ResolvedStyle,
    },
    TateChuYoko {
        source: SourceRange,
        text: String,
        rect: Rect,
        style: ResolvedStyle,
    },
    NoteRef {
        source: SourceRange,
        note_id: String,
        marker: String,
        rect: Rect,
        style: ResolvedStyle,
    },
    ListMarker {
        source: SourceRange,
        marker: String,
        rect: Rect,
        style: ResolvedStyle,
    },
    Image {
        source: SourceRange,
        asset_id: AssetId,
        rect: Rect,
        intrinsic_size: Size,
    },
    Decoration {
        source: SourceRange,
        rect: Rect,
        kind: DecorationKind,
    },
    Rule {
        source: SourceRange,
        rect: Rect,
    },
}

impl DisplayItem {
    pub fn source(&self) -> SourceRange {
        match self {
            DisplayItem::TextRun { source, .. }
            | DisplayItem::RubyText { source, .. }
            | DisplayItem::TateChuYoko { source, .. }
            | DisplayItem::NoteRef { source, .. }
            | DisplayItem::ListMarker { source, .. }
            | DisplayItem::Image { source, .. }
            | DisplayItem::Decoration { source, .. }
            | DisplayItem::Rule { source, .. } => *source,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DecorationKind {
    EmphasisMark,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HitRegion {
    pub source: SourceRange,
    #[serde(default)]
    pub action_id: Option<ActionId>,
    pub rects: Vec<Rect>,
    pub kind: HitKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HitKind {
    Text,
    Link,
    Note,
    Image,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AccessibilityRange {
    pub source: SourceRange,
    #[serde(default)]
    pub action_id: Option<ActionId>,
    pub role: AccessibilityRole,
    pub label: Option<String>,
    pub rects: Vec<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccessibilityRole {
    Text,
    Link,
    Image,
    Note,
}
