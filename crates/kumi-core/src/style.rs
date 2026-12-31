use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WritingMode {
    HorizontalTb,
    VerticalRl,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineBreakMode {
    Fast,
    Balanced,
    HighQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextAlign {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStyle {
    pub writing_mode: WritingMode,
    pub font_family: String,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    /// 段落の字下げ。単位は em。
    pub text_indent: f32,
    pub text_align: TextAlign,
    pub color_rgba: u32,
    #[serde(default, skip_serializing_if = "Typography::is_default")]
    pub typography: Typography,
    pub line_break_mode: LineBreakMode,
}

impl Default for ResolvedStyle {
    fn default() -> Self {
        Self {
            writing_mode: WritingMode::HorizontalTb,
            font_family: "system".to_string(),
            font_size: 16.0,
            font_weight: 400,
            line_height: 24.0,
            text_indent: 0.0,
            text_align: TextAlign::Start,
            color_rgba: 0x000000ff,
            typography: Typography::default(),
            line_break_mode: LineBreakMode::Balanced,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OpeningBracket {
    #[default]
    FullWidth,
    Flush,
    HalfWidth,
}

/// 行末にある終わり括弧と句読点の、後ろの空き。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LineEnd {
    FullWidth,
    /// 空きを除けば行に収まる場合だけ除く。
    #[default]
    TrimToFit,
    Trim,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kinsoku {
    Loose,
    #[default]
    Normal,
    Strict,
}

/// 長さは文字サイズに対する倍率。段落の先頭と自動折り返しは別々に指定できる。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Typography {
    /// 端末の文字サイズ設定による倍率。CSS の値は掛ける前の大きさのまま保持し、組版時に一度だけ掛ける。
    pub text_scale: f32,
    pub letter_spacing: f32,
    pub mixed_spacing: f32,
    pub paragraph_spacing: f32,
    pub first_bracket: OpeningBracket,
    pub wrapped_bracket: OpeningBracket,
    /// 続いた約物の間の空きを、合わせて半字分にする。
    pub compress_adjacent: bool,
    pub line_end: LineEnd,
    pub hanging: bool,
    /// 書体が持つ字幅の情報で、かなの間を詰める。palt は横書き、vpal は縦書きに効く。
    pub palt: bool,
    pub vpal: bool,
    pub kinsoku: Kinsoku,
    pub ruby_scale: Option<f32>,
    pub ruby_overhang: f32,
    pub keep_words: bool,
    pub columns: usize,
    pub column_gap: f32,
    pub ruby_gap: f32,
    pub page_extent: Option<f32>,
    /// 表が紙面に収まらないとき、エラーにせずセルを順に並べた段落で組む。
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub stack_tables: bool,
    /// 0 は制限なし。見出しと段落を通算する。
    pub max_lines: usize,
    pub ellipsis: bool,
    pub widows: usize,
    pub orphans: usize,
    /// 見出しのレベル別に、本文スタイルの確定後に適用する宣言を保持する。
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub block_rules: std::collections::BTreeMap<u32, Vec<String>>,
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub heading_rules: std::collections::BTreeMap<u8, String>,
}

impl Default for Typography {
    fn default() -> Self {
        Self {
            text_scale: 1.,
            letter_spacing: 0.,
            mixed_spacing: 0.,
            paragraph_spacing: 0.,
            first_bracket: OpeningBracket::FullWidth,
            wrapped_bracket: OpeningBracket::FullWidth,
            compress_adjacent: true,
            line_end: LineEnd::TrimToFit,
            hanging: false,
            palt: false,
            vpal: false,
            kinsoku: Kinsoku::Normal,
            ruby_scale: None,
            ruby_gap: 0.,
            ruby_overhang: 0.5,
            keep_words: false,
            columns: 1,
            column_gap: 1.,
            page_extent: None,
            stack_tables: false,
            max_lines: 0,
            ellipsis: true,
            widows: 2,
            orphans: 2,
            block_rules: Default::default(),
            heading_rules: Default::default(),
        }
    }
}

impl ResolvedStyle {
    /// 送りを一度に求められる、同じ書体の文字か。
    pub(crate) fn same_font(&self, other: &Self) -> bool {
        self.font_weight == other.font_weight
            && self.font_size == other.font_size
            && self.font_family == other.font_family
    }

    /// ホストに palt / vpal の字幅を求めるか。
    pub fn proportional(&self) -> bool {
        match self.writing_mode {
            WritingMode::HorizontalTb => self.typography.palt,
            WritingMode::VerticalRl => self.typography.vpal,
        }
    }

    /// 描画命令に渡す書式。文字サイズは倍率を掛けた後の値になる。
    pub(crate) fn scaled(mut self) -> Self {
        self.font_size *= self.typography.text_scale;
        self.line_height *= self.typography.text_scale;
        // 再度渡されても二重に拡大しないよう、適用済みの倍率を残さない。
        self.typography.text_scale = 1.;
        self
    }
}

impl Typography {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }
}
