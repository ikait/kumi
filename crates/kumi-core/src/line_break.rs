use serde::{Deserialize, Serialize};

use unicode_segmentation::UnicodeSegmentation;

use crate::composition::{inseparable, splits_word, strands_hyphen, Spacing};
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

/// 同じくらい読みやすければ、行数の少ない組み方を選ぶための重み。
const LINE_COST: f32 = 0.02;
const CONTRAST_COST: f32 = 0.3;
const OVERFLOW_COST: f32 = 100.;

#[derive(Debug, Default, Clone)]
pub struct LineBreaker;

/// ある位置までの組み方のうち、最も見やすいもの。
#[derive(Clone, Copy, Default)]
struct Choice {
    /// 見た目の悪さ。
    cost: f32,
    /// 最後の行の先頭と番号、粗密。
    start: usize,
    line: usize,
    density: f32,
}

/// 行によって長さが違う段落で、一つの位置に残す組み方の数。
const MOST_CHOICES: usize = 16;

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
            |_, _, _| (0., constraints.max_inline_size),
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
        let starts = character_starts(&run.text, chars.len());
        let is_boundary = |index: usize, split_ruby: bool| {
            let glyph = &run.glyphs[index];
            let offset = glyph.cluster.saturating_sub(run.source.start) as usize;
            let next = chars.get(offset).copied();
            let prev = offset.checked_sub(1).and_then(|i| chars.get(i)).copied();
            glyph.cluster != run.glyphs[index - 1].cluster
                && starts
                    .as_ref()
                    .is_none_or(|starts| starts.get(offset) == Some(&true))
                && can_break_at(offset, split_ruby)
                && !next.is_some_and(|c| rules.prohibits_line_start(c))
                && !prev.is_some_and(|c| rules.prohibits_line_end(c))
                && !strands_hyphen(&chars, offset)
                && !prev.zip(next).is_some_and(|(a, b)| inseparable(a, b))
        };
        // 語の途中と親文字の途中は、ほかに改行できる位置がないときだけ使う。
        let is_preferred = |i: usize| {
            if spacing.keep_words() {
                let at = run.glyphs[i].cluster.saturating_sub(run.source.start) as usize;
                if splits_word(&chars, at) {
                    return false;
                }
            }
            is_boundary(i, false)
        };
        let choose = |start: usize, end: usize| {
            // 行末の句読点を画面外に押し出さず、ルビの親文字や縦中横の手前まで戻す。
            // それでも収まらないときだけ親文字内の改行を許す。縦中横や字形の途中では切らない。
            (start + 1..=end)
                .rev()
                .find(|&i| is_preferred(i))
                .or_else(|| (start + 1..=end).rev().find(|&i| is_boundary(i, true)))
                .or_else(|| (end + 1..run.glyphs.len()).find(|&i| is_boundary(i, true)))
                .unwrap_or(run.glyphs.len())
        };
        if spacing.evens() {
            return self.even(run, spacing, is_preferred, choose);
        }
        self.wrap(run, |line, start, i| spacing.step(line, start, i), choose)
    }

    /// 段落のすべての行を合わせて、字間の伸び縮みと最後の行の短さが最も目立たない改行を選ぶ。
    fn even(
        &self,
        run: &ShapedRun,
        spacing: &Spacing<'_>,
        is_preferred: impl Fn(usize) -> bool,
        choose: impl Fn(usize, usize) -> usize,
    ) -> Vec<LineLayout> {
        let count = run.glyphs.len();
        let totals = spacing.totals();
        // 行によって長さが違う段落では、同じ位置でも何行目かによって続きが変わる。
        // 長さが同じになった後の行は、番号を区別しない。
        let kinds = spacing.kinds();
        // その位置までを組んだときの最も見やすい組み方を、次の行の番号ごとに持つ。
        // 長い段落でも場所を取りすぎないよう、組めた番号だけを残す。
        let mut best: Vec<Vec<(usize, Choice)>> = vec![vec![]; count + 1];
        let improve = |choices: &mut Vec<(usize, Choice)>, choice: Choice| {
            let next = (choice.line + 1).min(kinds - 1);
            match choices.iter_mut().find(|(line, _)| *line == next) {
                Some((_, least)) if choice.cost < least.cost => *least = choice,
                Some(_) => {}
                None => choices.push((next, choice)),
            }
        };
        let mut allowed: Vec<Option<bool>> = vec![None; count];
        best[0].push((0, Choice::default()));
        let mut reaches = vec![0; kinds];
        for start in 0..count {
            // ここより前からの組み方はすべて調べたので、見やすいものだけを残す。
            if best[start].len() > MOST_CHOICES {
                best[start].sort_by(|a, b| a.1.cost.total_cmp(&b.1.cost));
                best[start].truncate(MOST_CHOICES);
                best[start].shrink_to_fit();
            }
            for index in 0..best[start].len() {
                let (line, before) = best[start][index];
                // 入らなくなる位置は、行の先頭より前には戻らない。
                let reach = &mut reaches[line];
                *reach = (*reach).max(start + 1);
                while *reach <= count && spacing.cost(&totals, line, start, *reach).is_some() {
                    *reach += 1;
                }
                // 行末の約物は空きを除けるので、一つ先が入らなくても、その次なら入ることがある。
                let far = (*reach + 2).min(count);
                let mut found = false;
                for end in (start + 1..=far).rev() {
                    let Some(fit) = spacing.cost(&totals, line, start, end) else {
                        continue;
                    };
                    if found && fit.spare > spacing.slack() {
                        break;
                    }
                    if end < count && !*allowed[end].get_or_insert_with(|| is_preferred(end)) {
                        continue;
                    }
                    found = true;
                    // 詰めた行と広げた行が隣り合うと、字間の差が目立つ。
                    let contrast = if start == 0 || end == count {
                        0.
                    } else {
                        (fit.density - before.density).powi(2) * CONTRAST_COST
                    };
                    let cost = before.cost + fit.cost + contrast + LINE_COST;
                    improve(
                        &mut best[end],
                        Choice {
                            cost,
                            start,
                            line,
                            density: fit.density,
                        },
                    );
                }
                if !found {
                    // 一行に収まらない語やルビは、行ごとに決めるときと同じ位置で分ける。
                    let mut end = start + 1;
                    while end < count && spacing.cost(&totals, line, start, end + 1).is_some() {
                        end += 1;
                    }
                    let end = if end == count {
                        count
                    } else {
                        choose(start, end)
                    };
                    let cost = before.cost + OVERFLOW_COST;
                    improve(
                        &mut best[end],
                        Choice {
                            cost,
                            start,
                            line,
                            density: 0.,
                        },
                    );
                }
            }
        }
        let mut lines = Vec::new();
        let last = best[count]
            .iter()
            .min_by(|a, b| a.1.cost.total_cmp(&b.1.cost));
        let (mut end, mut line) = (count, last.map_or(0, |last| last.0));
        while end > 0 {
            let found = best[end].iter().find(|(number, _)| *number == line);
            let Some((_, choice)) = found else {
                break;
            };
            let start = choice.start;
            lines.push(LineLayout {
                source: source_for_glyph_range(run, start, end),
                advance: advance_for_range(run, start, end),
                glyph_start: start,
                glyph_end: end,
            });
            (end, line) = (start, choice.line);
        }
        lines.reverse();
        lines
    }

    fn wrap(
        &self,
        run: &ShapedRun,
        step: impl Fn(usize, usize, usize) -> (f32, f32),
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
            let (extra, limit) = step(lines.len(), glyph_start, index);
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

/// 濁点や異体字の指定が付いた字の途中を除いた、文字の始まり。
/// 分かれる字を含みえない文章では、調べる手間を省いて None を返す。
fn character_starts(text: &str, count: usize) -> Option<Vec<bool>> {
    let simple = |c: char| matches!(c, ' '..='~' | '‐'..='…' | '\u{3000}'..='\u{3029}' | '\u{3030}'..='\u{3098}' | '\u{309b}'..='\u{9fff}' | '\u{ff00}'..='\u{ff9d}');
    if text.chars().all(simple) {
        return None;
    }
    let mut starts = vec![false; count];
    let mut offset = 0;
    for character in text.graphemes(true) {
        starts[offset] = true;
        offset += character.chars().count();
    }
    Some(starts)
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
