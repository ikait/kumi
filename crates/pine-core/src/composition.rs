use crate::shaping::ShapedRun;

pub fn apply_japanese_punctuation_compression(run: &mut ShapedRun) {
    let chars = run.text.chars().collect::<Vec<_>>();
    for (index, glyph) in run.glyphs.iter_mut().enumerate() {
        if chars
            .get(index)
            .is_some_and(|ch| is_compressible_japanese_punctuation(*ch))
        {
            glyph.advance *= 0.5;
        }
    }
}

fn is_compressible_japanese_punctuation(ch: char) -> bool {
    matches!(
        ch,
        '、' | '。'
            | '，'
            | '．'
            | '）'
            | '］'
            | '｝'
            | '〉'
            | '》'
            | '」'
            | '』'
            | '】'
            | '〕'
            | '〗'
            | '〙'
            | '〛'
            | '・'
            | '：'
            | '；'
            | '？'
            | '！'
    )
}

use crate::line_break::LineLayout;
use crate::style::{OpeningBracket, ResolvedStyle, TextAlign};
use unicode_segmentation::UnicodeSegmentation;

fn opening(c: char) -> bool {
    "（［｛〈《「『【〔〖〘〚".contains(c)
}
fn closing(c: char) -> bool {
    "）］｝〉》」』】〕〗〙〛、。，．".contains(c)
}
fn japanese(c: char) -> bool {
    matches!(c,'ぁ'..='ヿ'|'㐀'..='鿿'|'豈'..='﫿'|'\u{20000}'..='\u{323af}')
}

#[derive(Clone, Copy)]
struct Gap {
    advance: f32,
    expandable: bool,
}

/// 改行候補ごとに、行をまたぐ字間を除外する。字形クラスタ内と縦中横は分割しない。
pub(crate) struct Spacing<'a> {
    style: &'a ResolvedStyle,
    width: f32,
    gaps: Vec<Option<Gap>>,
    signs: Vec<char>,
    pub natural: Vec<f32>,
}

impl<'a> Spacing<'a> {
    pub fn new(
        run: &ShapedRun,
        style: &'a ResolvedStyle,
        width: f32,
        can_split: impl Fn(usize) -> bool,
    ) -> Self {
        let t = &style.typography;
        let needs_gaps = t.letter_spacing != 0.
            || t.mixed_spacing != 0.
            || t.compress_adjacent
            || style.text_align == TextAlign::Justify;
        let active = needs_gaps
            || t.hanging
            || t.first_bracket != OpeningBracket::FullWidth
            || t.wrapped_bracket != OpeningBracket::FullWidth;
        let mut out = Self {
            style,
            width,
            gaps: vec![],
            signs: vec![],
            natural: vec![],
        };
        if !active || !run.glyphs.windows(2).all(|w| w[0].cluster <= w[1].cluster) {
            return out;
        }
        let chars: Vec<char> = run.text.chars().collect();
        let mut breaks = vec![false; chars.len()];
        let mut offset = 0;
        for g in run.text.graphemes(true) {
            breaks[offset] = true;
            offset += g.chars().count();
        }
        for (i, g) in run.glyphs.iter().enumerate() {
            let index = g.cluster.saturating_sub(run.source.start) as usize;
            let c = chars.get(index).copied().unwrap_or_default();
            out.signs.push(c);
            out.natural.push(g.advance);
            let mut gap = None;
            if needs_gaps
                && i > 0
                && index > 0
                && breaks.get(index) == Some(&true)
                && g.cluster != run.glyphs[i - 1].cluster
                && can_split(index)
            {
                let prev = chars[index - 1];
                let mixed = (japanese(prev) && c.is_ascii_alphanumeric())
                    || (prev.is_ascii_alphanumeric() && japanese(c));
                let inside_word = c.is_ascii_alphanumeric() && prev.is_ascii_alphanumeric();
                let mut value = t.letter_spacing + if mixed { t.mixed_spacing } else { 0. };
                // 全角の括弧が隣接した場合だけ、両者の間の空白を半角分詰める。
                if t.compress_adjacent
                    && ((closing(prev) && (closing(c) || opening(c)))
                        || (opening(prev) && opening(c)))
                {
                    let advance = if opening(c) {
                        g.advance
                    } else {
                        run.glyphs[i - 1].advance
                    };
                    value = (value - (advance / style.font_size - 0.5).clamp(0., 0.5)).max(-0.5);
                }
                if value != 0. || !inside_word {
                    // 単語内の指定字間は計測と描画に残し、両端揃えの余りだけを除外する。
                    gap = Some(Gap {
                        advance: (style.font_size * value).max(-run.glyphs[i - 1].advance * 0.75),
                        expandable: value >= 0. && !(t.keep_words && inside_word),
                    });
                }
            }
            out.gaps.push(gap);
        }
        out
    }

    fn head(&self, start: usize) -> (f32, f32) {
        let em = self.style.font_size;
        let indent = if start == 0 {
            (self.style.text_indent * em).min((self.width - em).max(0.))
        } else {
            0.
        };
        let Some(&c) = self.signs.get(start) else {
            return (indent, 0.);
        };
        if !opening(c) {
            return (indent, 0.);
        }
        let mode = if start == 0 {
            self.style.typography.first_bracket
        } else {
            self.style.typography.wrapped_bracket
        };
        // すでに半角で返された字形は詰めない。さらに半分にすると括弧の線が枠外に出る。
        let trim = (self.natural[start] - em * 0.5).clamp(0., em * 0.5);
        match mode {
            OpeningBracket::FullWidth => (indent, 0.),
            OpeningBracket::Flush => (indent, trim),
            OpeningBracket::HalfWidth => (em * 0.5, trim),
        }
    }

    fn measure(&self) -> f32 {
        // ぶら下げ領域を表示枠内に取り、スクロールビューが句読点を切り落とすのを防ぐ。
        if self.style.typography.hanging && self.width >= self.style.font_size * 3. {
            self.width - self.style.font_size
        } else {
            self.width
        }
    }

    pub fn keep_words(&self) -> bool {
        self.style.typography.keep_words
    }

    pub fn step(&self, start: usize, index: usize) -> (f32, f32) {
        let extra = if start == index {
            let (indent, trim) = self.head(start);
            indent - trim
        } else {
            self.gaps
                .get(index)
                .copied()
                .flatten()
                .map_or(0., |g| g.advance)
        };
        let limit = if self.style.typography.hanging
            && self
                .signs
                .get(index)
                .is_some_and(|c| "、。，．".contains(*c))
        {
            self.width
        } else {
            self.measure()
        };
        (extra, limit)
    }

    pub fn fit_reserved(
        &self,
        run: &mut ShapedRun,
        line: &mut LineLayout,
        reserved: f32,
    ) -> (f32, f32) {
        let start = line.glyph_start;
        let end = line.glyph_end;
        if start == end {
            return (0., 0.);
        }
        let (indent, trim) = self.head(start);
        let mut width = line.advance - trim;
        let mut count = 0;
        if !self.gaps.is_empty() {
            run.glyphs[start].advance -= trim;
            for i in start + 1..end {
                if let Some(gap) = self.gaps[i] {
                    width += gap.advance;
                    run.glyphs[i - 1].advance += gap.advance;
                    if gap.expandable {
                        count += 1;
                    }
                }
            }
        }
        let spare = (self.measure() - indent - width - reserved).max(0.);
        let shift = match self.style.text_align {
            TextAlign::Center => spare * 0.5,
            TextAlign::End => spare,
            TextAlign::Justify
                if reserved == 0. && end < run.glyphs.len() && count > 0 && spare > 0. =>
            {
                let extra = spare / count as f32;
                for i in start + 1..end {
                    if self.gaps[i].is_some_and(|g| g.expandable) {
                        run.glyphs[i - 1].advance += extra;
                    }
                }
                width += spare;
                0.
            }
            _ => 0.,
        };
        line.advance = width;
        (indent + shift, trim)
    }
}
