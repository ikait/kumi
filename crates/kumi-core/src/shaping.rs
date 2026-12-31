use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::source::SourceRange;
use crate::style::{ResolvedStyle, WritingMode};

pub trait Shaper {
    fn shape(&self, text: &str, source: SourceRange, style: &ResolvedStyle) -> Result<ShapedRun>;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShapedRun {
    pub text: String,
    pub source: SourceRange,
    pub glyphs: Vec<Glyph>,
    pub ascent: f32,
    pub descent: f32,
    pub leading: f32,
    pub writing_mode: WritingMode,
}

impl ShapedRun {
    pub fn total_advance(&self) -> f32 {
        self.glyphs.iter().map(|glyph| glyph.advance).sum()
    }

    pub fn char_at_glyph(&self, glyph_index: usize) -> Option<char> {
        self.text.chars().nth(glyph_index)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Glyph {
    pub id: u32,
    pub advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub cluster: u32,
    /// 書体の palt / vpal が、字形の枠の前後から除く長さ。advance は除く前の長さのままにする。
    pub trim_start: f32,
    pub trim_end: f32,
}

#[derive(Debug, Clone)]
pub struct MockShaper {
    advance: f32,
}

impl MockShaper {
    pub fn new(advance: f32) -> Self {
        Self { advance }
    }
}

impl Shaper for MockShaper {
    fn shape(&self, text: &str, source: SourceRange, style: &ResolvedStyle) -> Result<ShapedRun> {
        let glyphs = text
            .chars()
            .enumerate()
            .map(|(index, ch)| Glyph {
                id: ch as u32,
                advance: self.advance,
                x_offset: 0.0,
                y_offset: 0.0,
                cluster: source.start + index as u32,
                ..Glyph::default()
            })
            .collect();

        Ok(ShapedRun {
            text: text.to_string(),
            source,
            glyphs,
            ascent: style.font_size * 0.8,
            descent: style.font_size * 0.2,
            leading: (style.line_height - style.font_size).max(0.0),
            writing_mode: style.writing_mode,
        })
    }
}
