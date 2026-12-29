use serde::{Deserialize, Serialize};

use crate::composition::Spacing;
use crate::shaping::ShapedRun;
use crate::source::SourceRange;
use crate::style::Kinsoku;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LineConstraints {
    pub max_inline_size: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineLayout {
    pub source: SourceRange,
    pub advance: f32,
    pub glyph_start: usize,
    pub glyph_end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineBreakRules {
    prohibited_line_start: Vec<char>,
    prohibited_line_end: Vec<char>,
}

impl LineBreakRules {
    pub fn none() -> Self {
        Self {
            prohibited_line_start: Vec::new(),
            prohibited_line_end: Vec::new(),
        }
    }

    pub fn japanese_normal() -> Self {
        Self {
            prohibited_line_start: vec![
                '、', '。', '，', '．', '）', '］', '｝', '〉', '》', '」', '』', '】', '〕', '〗',
                '〙', '〛', 'ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ', 'っ', 'ゃ', 'ゅ', 'ょ', 'ゎ', 'ァ', 'ィ',
                'ゥ', 'ェ', 'ォ', 'ッ', 'ャ', 'ュ', 'ョ', 'ヮ', 'ー', '…', '‥', '！', '？', '：',
                '；', '・', '々', 'ゝ', 'ゞ', 'ヽ', 'ヾ', '’', '”', '‼', '⁉', '⁈', '⁇', 'ヵ', 'ヶ',
                'ゕ', 'ゖ', '〻', '〟', '〞', '»', '›', '°', '％',
            ],
            prohibited_line_end: vec![
                '（', '［', '｛', '〈', '《', '「', '『', '【', '〔', '〖', '〘', '〚', '‘', '“',
                '〝', '«', '‹',
            ],
        }
    }

    pub(crate) fn japanese(mode: Kinsoku) -> Self {
        let mut rules = Self::japanese_normal();
        match mode {
            Kinsoku::Normal => {}
            Kinsoku::Loose => rules
                .prohibited_line_start
                .retain(|c| !"ぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶゕゖー".contains(*c)),
            Kinsoku::Strict => {
                rules
                    .prohibited_line_start
                    .extend("‐゠〜～ㇰㇱㇲㇳㇴㇵㇶㇷㇸㇹㇺㇻㇼㇽㇾㇿ℃‰".chars());
                rules.prohibited_line_end.extend("￥＄£¥$".chars());
            }
        }
        rules
    }

    fn prohibits_line_start(&self, ch: char) -> bool {
        self.prohibited_line_start.contains(&ch)
    }

    fn prohibits_line_end(&self, ch: char) -> bool {
        self.prohibited_line_end.contains(&ch)
    }
}

#[derive(Debug, Default, Clone)]
pub struct LineBreaker;

impl LineBreaker {
    pub fn break_run(&self, run: &ShapedRun, constraints: LineConstraints) -> Vec<LineLayout> {
        self.break_run_with_rules(run, constraints, &LineBreakRules::none())
    }

    pub fn break_run_with_rules(
        &self,
        run: &ShapedRun,
        constraints: LineConstraints,
        rules: &LineBreakRules,
    ) -> Vec<LineLayout> {
        self.wrap(
            run,
            |_, _| (0., constraints.max_inline_size),
            |start, end| adjust_break_index(run, start, end, rules),
        )
    }

    pub(crate) fn break_paragraph(
        &self,
        run: &ShapedRun,
        spacing: &Spacing<'_>,
        rules: &LineBreakRules,
        can_break_at: impl Fn(usize, bool) -> bool,
    ) -> Vec<LineLayout> {
        let chars: Vec<_> = run.text.chars().collect();
        let is_boundary = |index: usize, split_ruby: bool| {
            let glyph = &run.glyphs[index];
            let offset = glyph.cluster.saturating_sub(run.source.start) as usize;
            glyph.cluster != run.glyphs[index - 1].cluster
                && can_break_at(offset, split_ruby)
                && !chars
                    .get(offset)
                    .is_some_and(|&c| rules.prohibits_line_start(c))
                && !offset
                    .checked_sub(1)
                    .and_then(|i| chars.get(i))
                    .is_some_and(|&c| rules.prohibits_line_end(c))
        };
        self.wrap(
            run,
            |start, i| spacing.step(start, i),
            |start, end| {
                // 行末の句読点を画面外に押し出さず、ルビの親文字や縦中横の手前まで戻す。
                // それでも収まらないときだけ親文字内の改行を許す。縦中横や字形の途中では切らない。
                (start + 1..=end)
                    .rev()
                    .find(|&i| {
                        if spacing.keep_words() {
                            let at =
                                run.glyphs[i].cluster.saturating_sub(run.source.start) as usize;
                            if at > 0
                                && chars.get(at).is_some_and(char::is_ascii_alphanumeric)
                                && chars[at - 1].is_ascii_alphanumeric()
                            {
                                return false;
                            }
                        }
                        is_boundary(i, false)
                    })
                    .or_else(|| (start + 1..=end).rev().find(|&i| is_boundary(i, true)))
                    .or_else(|| (end + 1..run.glyphs.len()).find(|&i| is_boundary(i, true)))
                    .unwrap_or(run.glyphs.len())
            },
        )
    }

    fn wrap(
        &self,
        run: &ShapedRun,
        step: impl Fn(usize, usize) -> (f32, f32),
        choose_break: impl Fn(usize, usize) -> usize,
    ) -> Vec<LineLayout> {
        if run.glyphs.is_empty() {
            return Vec::new();
        }

        let mut lines = Vec::new();
        let mut glyph_start = 0;
        let mut advance = 0.0;
        let mut index = 0;

        while index < run.glyphs.len() {
            let glyph = &run.glyphs[index];
            let (extra, limit) = step(glyph_start, index);
            let would_exceed = advance > 0. && advance + glyph.advance + extra > limit;
            if would_exceed {
                let break_index = choose_break(glyph_start, index);
                lines.push(LineLayout {
                    source: source_for_glyph_range(run, glyph_start, break_index),
                    advance: advance_for_range(run, glyph_start, break_index),
                    glyph_start,
                    glyph_end: break_index,
                });
                glyph_start = break_index;
                advance = 0.0;
                index = break_index;
                continue;
            }

            advance += glyph.advance + extra;
            index += 1;
        }

        if glyph_start < run.glyphs.len() {
            lines.push(LineLayout {
                source: source_for_glyph_range(run, glyph_start, run.glyphs.len()),
                advance: advance_for_range(run, glyph_start, run.glyphs.len()),
                glyph_start,
                glyph_end: run.glyphs.len(),
            });
        }

        lines
    }
}

fn adjust_break_index(
    run: &ShapedRun,
    glyph_start: usize,
    proposed_break: usize,
    rules: &LineBreakRules,
) -> usize {
    if proposed_break >= run.glyphs.len() {
        return proposed_break;
    }

    if let Some(next_char) = run.char_at_glyph(proposed_break) {
        if rules.prohibits_line_start(next_char) {
            return (proposed_break + 1).min(run.glyphs.len());
        }
    }

    if proposed_break > glyph_start {
        if let Some(previous_char) = run.char_at_glyph(proposed_break - 1) {
            if rules.prohibits_line_end(previous_char) && proposed_break - 1 > glyph_start {
                return proposed_break - 1;
            }
        }
    }

    proposed_break
}

fn advance_for_range(run: &ShapedRun, start: usize, end: usize) -> f32 {
    run.glyphs[start..end]
        .iter()
        .map(|glyph| glyph.advance)
        .sum()
}

fn source_for_glyph_range(run: &ShapedRun, start: usize, end: usize) -> SourceRange {
    let source_start = run.glyphs[start].cluster;
    let source_end = run
        .glyphs
        .get(end)
        .map(|glyph| glyph.cluster)
        .unwrap_or(run.source.end);
    SourceRange::new(source_start, source_end)
}
