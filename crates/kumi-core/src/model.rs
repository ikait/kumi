use serde::{Deserialize, Serialize};

use crate::geometry::Size;
use crate::source::{AssetId, SectionId, SourceRange};
use crate::style::ResolvedStyle;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Publication {
    pub metadata: Metadata,
    pub spine: Vec<SectionId>,
    pub sections: Vec<Section>,
    pub assets: Vec<Asset>,
}

impl Publication {
    pub fn new(sections: Vec<Section>) -> Self {
        let spine = sections.iter().map(|section| section.id).collect();
        Self {
            metadata: Metadata::default(),
            spine,
            sections,
            assets: Vec::new(),
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Metadata {
    pub title: Option<String>,
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Section {
    pub id: SectionId,
    pub title: Option<String>,
    pub blocks: Vec<Block>,
    pub style: ResolvedStyle,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Block {
    Paragraph {
        inlines: Vec<Inline>,
        source: SourceRange,
    },
    Heading {
        level: u8,
        inlines: Vec<Inline>,
        source: SourceRange,
    },
    Figure {
        asset_id: AssetId,
        caption: Option<Vec<Inline>>,
        alt_text: Option<String>,
        source: SourceRange,
    },
    BlockQuote {
        blocks: Vec<Block>,
        source: SourceRange,
    },
    List {
        items: Vec<ListItem>,
        source: SourceRange,
    },
    /// 結合セルでつながった、途中で改ページできない行のまとまり。結合がなければ一行になる。
    /// 列の境界を揃えるため、`columns` には表全体の列数を持つ。
    TableRows {
        /// 行、列の順に並ぶ。どの行にも、その行から始まるセルが一つ以上ある。
        cells: Vec<TableCell>,
        rows: usize,
        columns: usize,
        source: SourceRange,
    },
    Separator {
        source: SourceRange,
    },
    NoteBlock {
        inlines: Vec<Inline>,
        source: SourceRange,
    },
}

impl Block {
    pub fn source(&self) -> SourceRange {
        match self {
            Block::Paragraph { source, .. }
            | Block::Heading { source, .. }
            | Block::Figure { source, .. }
            | Block::BlockQuote { source, .. }
            | Block::List { source, .. }
            | Block::TableRows { source, .. }
            | Block::Separator { source }
            | Block::NoteBlock { source, .. } => *source,
        }
    }
}

/// 組版は表の入れ子だけ再帰し、列も一段ごとに狭くなる。いちばん外側の表を 1 と数える。
pub(crate) const MAX_TABLE_DEPTH: usize = 8;

/// 位置は `TableRows` の先頭行と表の先頭列を 0 とする。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TableCell {
    pub row: usize,
    pub row_span: usize,
    pub column: usize,
    pub column_span: usize,
    /// 段落と入れ子の表。原文の順に並ぶ。
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListItem {
    pub blocks: Vec<Block>,
    pub source: SourceRange,
}

/// 文の一部だけに使う書式。指定のないものは外側から引き継ぐ。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct InlineStyle {
    pub font_weight: Option<u16>,
    pub color_rgba: Option<u32>,
    /// 外側の文字の大きさに対する倍率。
    pub font_scale: Option<f32>,
    pub font_family: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Inline {
    Text {
        text: String,
        source: SourceRange,
    },
    Ruby {
        base: String,
        ruby: String,
        source: SourceRange,
    },
    Emphasis {
        inlines: Vec<Inline>,
        source: SourceRange,
    },
    Warichu {
        text: String,
        source: SourceRange,
    },
    TateChuYoko {
        text: String,
        source: SourceRange,
    },
    Link {
        target: String,
        inlines: Vec<Inline>,
        source: SourceRange,
    },
    InlineImage {
        asset_id: AssetId,
        alt_text: Option<String>,
        source: SourceRange,
    },
    Span {
        inlines: Vec<Inline>,
        source: SourceRange,
    },
    NoteRef {
        note_id: String,
        source: SourceRange,
    },
    /// 前後と文字の書式が違う部分。
    Styled {
        style: InlineStyle,
        inlines: Vec<Inline>,
        source: SourceRange,
    },
}

impl Inline {
    pub fn source(&self) -> SourceRange {
        match self {
            Inline::Text { source, .. }
            | Inline::Ruby { source, .. }
            | Inline::Emphasis { source, .. }
            | Inline::Warichu { source, .. }
            | Inline::TateChuYoko { source, .. }
            | Inline::Link { source, .. }
            | Inline::InlineImage { source, .. }
            | Inline::Span { source, .. }
            | Inline::NoteRef { source, .. }
            | Inline::Styled { source, .. } => *source,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Asset {
    pub id: AssetId,
    pub kind: AssetKind,
    pub intrinsic_size: Size,
    pub mime_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AssetKind {
    Image,
    Font,
}
