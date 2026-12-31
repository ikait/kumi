use std::ops::Range;

use crate::line_break::LineLayout;
use crate::shaping::ShapedRun;
use crate::style::{LineBreakMode, LineEnd, OpeningBracket, ResolvedStyle, TextAlign};
use unicode_segmentation::UnicodeSegmentation;

/// 約物の空きを決めるための文字の種類。全角の枠の中で、墨が寄っている側によって分ける。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    /// 始め括弧。前に半字分の空きを持つ。
    Opening,
    /// 終わり括弧と句読点。後ろに半字分の空きを持つ。
    Closing,
    /// 中黒など。前後に四分の一字分の空きを持つ。
    Middle,
    /// 全角の空白。
    Space,
    Other,
}

fn class(c: char) -> Class {
    // 本文の大半を占めるかなと漢字は、約物の一覧と照合しない。
    if matches!(c, 'ぁ'..='ヺ' | '\u{3400}'..='\u{9fff}') {
        return Class::Other;
    }
    match c {
        '（' | '［' | '｛' | '〈' | '《' | '「' | '『' | '【' | '〔' | '〖' | '〘' | '〚'
        | '｟' | '〝' | '‘' | '“' | '«' | '(' | '[' | '{' => Class::Opening,
        '）' | '］' | '｝' | '〉' | '》' | '」' | '』' | '】' | '〕' | '〗' | '〙' | '〛'
        | '｠' | '〞' | '〟' | '’' | '”' | '»' | ')' | ']' | '}' | '、' | '。' | '，' | '．' => {
            Class::Closing
        }
        '・' | '：' | '；' => Class::Middle,
        '\u{3000}' => Class::Space,
        _ => Class::Other,
    }
}

fn opening(c: char) -> bool {
    class(c) == Class::Opening
}

/// 行末の外側に置ける句読点。
fn hangable(c: char) -> bool {
    matches!(c, '、' | '。' | '，' | '．')
}

fn japanese(c: char) -> bool {
    // 互換漢字は統合漢字と見分けられず、編集で置き換わりやすいので、番号で書く。
    matches!(c,'ぁ'..='ヿ'|'\u{3400}'..='\u{9fff}'|'\u{f900}'..='\u{faff}'|'\u{20000}'..='\u{323af}')
}

/// 欧文の語をつくる文字。語の中では、改行も字間の調整もしない。
fn western(c: char) -> bool {
    matches!(c, '!'..='~' | '\u{c0}'..='\u{24f}' | '\u{370}'..='\u{52f}' | '\u{1e00}'..='\u{1fff}' | '‐' | '–' | '’')
}

fn hyphen(c: char) -> bool {
    matches!(c, '-' | '‐' | '–')
}

/// 欧文の語の途中か。at は後ろの文字の番号。
fn inside_word(chars: &[char], at: usize) -> bool {
    at > 0 && at < chars.len() && western(chars[at - 1]) && western(chars[at])
}

/// 改行すると語を分けてしまう位置か。複合語は、ハイフンと斜線の後ろでだけ分けられる。
pub(crate) fn splits_word(chars: &[char], at: usize) -> bool {
    inside_word(chars, at)
        && !(at > 1
            && (hyphen(chars[at - 1]) || chars[at - 1] == '/')
            && chars[at - 2].is_alphanumeric()
            && chars[at].is_alphanumeric())
}

/// ハイフンだけが次の行へ送られる位置か。語を分けてよい設定でも避ける。
pub(crate) fn strands_hyphen(chars: &[char], at: usize) -> bool {
    inside_word(chars, at) && hyphen(chars[at])
}

/// 全角の約物から除ける空き。プロポーショナルな字形や半角の字形では、除ける分だけにする。
fn blank(advance: f32, em: f32) -> f32 {
    (advance - em * 0.5).clamp(0., em * 0.5)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Trim {
    None,
    /// 前の文字の後ろの空きを除く。
    Before,
    /// 後の文字の前の空きを除く。
    After,
}

/// 続いた約物の間の空きを、合わせて半字分にする。
/// CSS Text 4 の text-spacing-trim で隣り合う約物に適用する規則と同じ組み合わせにしている。
fn adjacent(prev: Class, next: Class) -> Trim {
    use Class::*;
    match (prev, next) {
        (Opening | Closing | Middle | Space, Opening) => Trim::After,
        (Closing, Closing | Middle | Space) => Trim::Before,
        _ => Trim::None,
    }
}

/// 分けたり間を広げたりすると、一つの記号に見えなくなる組み合わせ。
pub(crate) fn inseparable(prev: char, next: char) -> bool {
    prev == next && matches!(prev, '—' | '―' | '─' | '…' | '‥')
}

/// 両端揃えで広げてよい字間か。約物は隣の文字に付いて見えるように、既定の空き以上に離さない。
fn stretchable(prev: char, next: char) -> bool {
    !matches!(class(prev), Class::Opening | Class::Middle | Class::Space)
        && !matches!(class(next), Class::Closing | Class::Middle | Class::Space)
        // 欧文の語間は、空白の後ろで一度だけ広げる。
        && next != ' '
        && !inseparable(prev, next)
}

/// 書体の palt / vpal による詰めを、かなや漢字の送りに反映する。
/// 約物の空きは、行の中の位置によって残したり除いたりするので、書体の値では詰めない。
/// 欧文の語、つながって見える記号、excluded（縦中横や画像など）もそのまま組む。
pub(crate) fn tighten(
    run: &mut ShapedRun,
    style: &ResolvedStyle,
    excluded: impl Iterator<Item = Range<usize>>,
) {
    let mut tight = vec![];
    if style.proportional() {
        // 結合文字の付く字は、分けて描くと印が離れるので、一字でできた文字だけを詰める。
        for g in run.text.graphemes(true) {
            let mut chars = g.chars();
            let c = chars.next().unwrap_or_default();
            let single = chars.next().is_none();
            tight.push(
                single && class(c) == Class::Other && !western(c) && c != ' ' && !inseparable(c, c),
            );
            tight.extend(chars.map(|_| false).chain((!single).then_some(false)));
        }
        for range in excluded {
            tight[range].fill(false);
        }
    }
    for g in &mut run.glyphs {
        let index = g.cluster.saturating_sub(run.source.start) as usize;
        let total = g.trim_start + g.trim_end;
        // 字の大半を失う値や数でない値は、書体かホストの誤りとみなす。
        let valid = total.abs() <= g.advance * 0.75 && g.trim_start.abs() <= g.advance * 0.75;
        if valid && tight.get(index) == Some(&true) {
            g.advance -= total;
        } else {
            g.trim_start = 0.;
            g.trim_end = 0.;
        }
    }
}

#[derive(Clone, Copy)]
struct Gap {
    advance: f32,
    expandable: bool,
    /// 和字の間より先に広げる量。
    first: f32,
    /// 追い込みで詰めてよい量。
    shrink: f32,
}

/// 追い込みで字間から除いてよい空き。文字の大きさに対する倍率で返す。
/// 括弧と読点は半字から四分の一字まで、中黒は片側を八分の一字まで詰める。文の切れ目を示す句点の後は詰めない。
fn shrinkable((prev, before): (char, f32), (next, after): (char, f32)) -> f32 {
    use Class::*;
    let middle = |c, advance: f32| {
        if class(c) == Middle {
            blank(advance, 1.) * 0.25
        } else {
            0.
        }
    };
    match (class(prev), class(next)) {
        _ if matches!(prev, '。' | '．') => 0.,
        (Closing, Opening | Other) => blank(before, 1.) * 0.5,
        (Other, Opening) => blank(after, 1.) * 0.5,
        // 欧文の語間は、語の切れ目が分かる五分の一字を残す。
        _ if prev == ' ' => (before - 0.2).clamp(0., 0.1),
        _ => middle(prev, before) + middle(next, after),
    }
}

/// 行末にある約物の扱い。
#[derive(Clone, Copy, Debug, Default)]
struct Ending {
    /// 行の外に出した句読点の長さ。
    hung: f32,
    /// 除いた空き。
    tail: f32,
}

#[derive(Clone, Copy, Debug, Default)]
struct Sum {
    // 長い段落でも行の長さの誤差が増えないように、累計だけ倍精度で持つ。
    advance: f64,
    gap: f64,
    shrink: f64,
    first: f64,
    expandable: usize,
    letters: usize,
}

pub(crate) struct Totals(Vec<Sum>);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Fitness {
    /// 行末までの余り。詰める必要があれば負になる。
    pub spare: f32,
    pub cost: f32,
    /// 字間を十分の一字ずつ広げた状態を 1、詰めた行を負で表した粗密。
    pub density: f32,
}

/// 行の位置と、両端の約物から除いた空き。
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LineEdges {
    pub shift: f32,
    pub head: f32,
    pub tail: f32,
    /// 計測した送りのまま描ける行なら false。
    pub adjusted: bool,
}

// 送りの足し算で生じる誤差を、行からのはみ出しとみなさない。
const EPSILON: f32 = 0.01;

/// 和欧間に空きを指定したとき、両端揃えで先に広げる上限（四分）と、詰める下限（八分）。
const MIXED_FULL: f32 = 0.25;
const MIXED_LEAST: f32 = 0.125;

/// 改行候補ごとに、行をまたぐ字間を除外する。字形クラスタ内と縦中横は分割しない。
pub(crate) struct Spacing<'a> {
    style: &'a ResolvedStyle,
    /// 行ごとの長さ。最後の値は、それより後ろのすべての行に使う。
    widths: Vec<f32>,
    gaps: Vec<Option<Gap>>,
    signs: Vec<char>,
    /// 字形ごとの文字の大きさ。段落の中で同じなら空にする。
    sizes: Vec<f32>,
    pub natural: Vec<f32>,
}

impl<'a> Spacing<'a> {
    pub fn new(
        run: &ShapedRun,
        style: &'a ResolvedStyle,
        widths: Vec<f32>,
        sizes: Vec<f32>,
        squares: impl Iterator<Item = Range<usize>>,
        can_split: impl Fn(usize) -> bool,
    ) -> Self {
        let t = &style.typography;
        // 約物の詰めだけなら、約物が続く位置のほかに調べる字間はない。
        let every_gap = t.letter_spacing != 0.
            || t.mixed_spacing != 0.
            || style.text_align == TextAlign::Justify;
        let needs_gaps = every_gap || t.compress_adjacent;
        let active = needs_gaps
            || t.hanging
            || t.first_bracket != OpeningBracket::FullWidth
            || t.wrapped_bracket != OpeningBracket::FullWidth
            || t.line_end != LineEnd::FullWidth
            || style.proportional();
        let mut out = Self {
            style,
            widths,
            gaps: vec![],
            signs: vec![],
            sizes,
            natural: vec![],
        };
        if !active || !run.glyphs.windows(2).all(|w| w[0].cluster <= w[1].cluster) {
            return out;
        }
        let mut chars: Vec<char> = run.text.chars().collect();
        // 縦中横は数字や英字を含んでいても、全角一字の和字として扱う。
        for range in squares {
            chars[range].fill('□');
        }
        // 約物どうしの間は必ず文字の境目になるので、すべての字間を調べるときだけ境目を求める。
        let mut breaks = vec![!every_gap; chars.len()];
        if every_gap {
            let mut offset = 0;
            for g in run.text.graphemes(true) {
                breaks[offset] = true;
                offset += g.chars().count();
            }
        }
        out.signs.reserve(run.glyphs.len());
        out.natural.reserve(run.glyphs.len());
        out.gaps.reserve(run.glyphs.len());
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
                && (every_gap || adjacent(class(chars[index - 1]), class(c)) != Trim::None)
                && can_split(index)
            {
                let prev = chars[index - 1];
                let mixed = (japanese(prev) && c.is_ascii_alphanumeric())
                    || (prev.is_ascii_alphanumeric() && japanese(c));
                let inside_word = inside_word(&chars, index);
                let mut value = t.letter_spacing + if mixed { t.mixed_spacing } else { 0. };
                let trim = adjacent(class(prev), class(c));
                // 大きさの違う文字の間は、小さいほうに合わせて空ける。
                let (before, after) = (out.size(i - 1), out.size(i));
                let em = before.min(after);
                if t.compress_adjacent {
                    let (advance, size) = match trim {
                        Trim::None => (0., em),
                        Trim::Before => (run.glyphs[i - 1].advance, before),
                        Trim::After => (g.advance, after),
                    };
                    let blank = blank(advance, size) / em;
                    if blank > 0. {
                        value = (value - blank).max(-0.5 * size / em);
                    }
                }
                if value != 0. || !inside_word {
                    // 単語内の指定字間は計測と描画に残し、両端揃えの余りだけを除外する。
                    gap = Some(Gap {
                        advance: (em * value).max(-run.glyphs[i - 1].advance * 0.75),
                        expandable: value >= 0. && !inside_word && stretchable(prev, c),
                        first: if mixed && t.mixed_spacing > 0. {
                            em * (MIXED_FULL - t.mixed_spacing).max(0.)
                        } else {
                            0.
                        },
                        shrink: if inside_word {
                            0.
                        } else {
                            // 和欧間は八分より詰めると、和字に付いて見える。
                            let spare = if mixed {
                                (t.mixed_spacing - MIXED_LEAST).max(0.)
                            } else {
                                0.
                            };
                            em * (spare
                                + shrinkable(
                                    (prev, run.glyphs[i - 1].advance / before),
                                    (c, g.advance / after),
                                ))
                        },
                    });
                }
            }
            out.gaps.push(gap);
        }
        out
    }

    fn size(&self, index: usize) -> f32 {
        *self.sizes.get(index).unwrap_or(&self.style.font_size)
    }

    /// 行の長さの違いを、行の番号で区別する必要がある行の数。
    pub fn kinds(&self) -> usize {
        self.widths.len()
    }

    pub fn width(&self, line: usize) -> f32 {
        let last = self.widths.len() - 1;
        self.widths[line.min(last)]
    }

    fn head(&self, line: usize, start: usize) -> (f32, f32) {
        let em = self.style.font_size;
        let indent = if start == 0 {
            (self.style.text_indent * em).min((self.width(line) - em).max(0.))
        } else {
            0.
        };
        let Some(&c) = self.signs.get(start) else {
            return (indent, 0.);
        };
        let trim = blank(self.natural[start], self.size(start));
        // 欧文の括弧には前の空きがないので、全角の字形で返された場合だけ対象にする。
        if !opening(c) || (trim == 0. && !matches!(c, '\u{3000}'..='\u{ffef}')) {
            return (indent, 0.);
        }
        let mode = if start == 0 {
            self.style.typography.first_bracket
        } else {
            self.style.typography.wrapped_bracket
        };
        match mode {
            OpeningBracket::FullWidth => (indent, 0.),
            OpeningBracket::Flush => (indent, trim),
            OpeningBracket::HalfWidth => (self.size(start) * 0.5, trim),
        }
    }

    fn measure(&self, line: usize) -> f32 {
        let width = self.width(line);
        // ぶら下げ領域を表示枠内に取り、スクロールビューが句読点を切り落とすのを防ぐ。
        if self.style.typography.hanging && width >= self.style.font_size * 3. {
            width - self.style.font_size
        } else {
            width
        }
    }

    pub fn keep_words(&self) -> bool {
        self.style.typography.keep_words
    }

    /// 改行の候補として調べる余りの上限。これより空く行は、ほかに候補がないときだけ使う。
    pub fn slack(&self) -> f32 {
        self.style.font_size * 3.
    }

    pub fn step(&self, line: usize, start: usize, index: usize) -> (f32, f32) {
        let extra = if start == index {
            let (indent, trim) = self.head(line, start);
            indent - trim
        } else {
            self.gaps
                .get(index)
                .copied()
                .flatten()
                .map_or(0., |g| g.advance)
        };
        // 行末の空きは紙面の外に出せるので、墨が収まる限り次の行へ送らない。
        let limit = self.measure(line) + self.tail(index);
        if self.hangs(index) {
            (extra, limit.max(self.width(line)))
        } else {
            (extra, limit)
        }
    }

    fn hangs(&self, index: usize) -> bool {
        self.style.typography.hanging && self.signs.get(index).is_some_and(|&c| hangable(c))
    }

    /// 行末に来たときに除ける、終わり括弧と句読点の後ろの空き。
    fn tail(&self, index: usize) -> f32 {
        if self.style.typography.line_end == LineEnd::FullWidth
            || self
                .signs
                .get(index)
                .is_none_or(|&c| class(c) != Class::Closing)
        {
            return 0.;
        }
        blank(self.natural[index], self.size(index))
    }

    /// 行末の約物を、そのまま置くか、空きを除くか、行の外へ出すかを決める。
    fn ending(&self, start: usize, end: usize, width: f32, room: f32) -> Ending {
        let last = end - 1;
        let blank = self.tail(last);
        if self.hangs(last) && last > start && width - blank > room + EPSILON {
            // ぶら下げた句読点は行の長さに含めず、その手前の文字を行末にそろえる。
            return Ending {
                hung: self.natural[last],
                tail: 0.,
            };
        }
        let trim = width > room + EPSILON || self.style.typography.line_end == LineEnd::Trim;
        Ending {
            hung: 0.,
            tail: if trim { blank } else { 0. },
        }
    }

    /// 段落全体を見て改行を選ぶか。行末をそろえない段落では、行ごとに入るだけ入れる。
    pub fn evens(&self) -> bool {
        self.style.text_align == TextAlign::Justify
            && self.style.line_break_mode != LineBreakMode::Fast
            && !self.gaps.is_empty()
    }

    /// 行の候補の長さと調整量を、文字数によらず一定の時間で求めるための累計。
    pub fn totals(&self) -> Totals {
        let mut sums = vec![Sum::default()];
        for (i, &natural) in self.natural.iter().enumerate() {
            let mut sum = *sums.last().unwrap();
            sum.advance += f64::from(natural);
            sum.letters += usize::from(natural > 0. && class(self.signs[i]) == Class::Other);
            if let Some(gap) = self.gaps[i] {
                sum.gap += f64::from(gap.advance);
                sum.shrink += f64::from(gap.shrink);
                sum.first += f64::from(gap.first);
                sum.expandable += usize::from(gap.expandable);
            }
            sums.push(sum);
        }
        Totals(sums)
    }

    /// 文字を start から end まで一行に置いたときの、見た目の悪さ。詰めても入らなければ None。
    pub fn cost(&self, totals: &Totals, line: usize, start: usize, end: usize) -> Option<Fitness> {
        let em = self.style.font_size;
        let (indent, trim) = self.head(line, start);
        let room = self.measure(line) - indent;
        let (from, to) = (&totals.0[start], &totals.0[end]);
        let inner = &totals.0[start + 1];
        let width = (to.advance - from.advance + to.gap - inner.gap) as f32 - trim;
        let Ending { hung, tail } = self.ending(start, end, width, room);
        let to = &totals.0[if hung > 0. { end - 1 } else { end }];
        let spare = room - (width - hung - tail);
        let mut cost = 0.;
        let mut density = 0.;
        if end == self.natural.len() {
            let letters = to.letters - from.letters;
            let ink = width - self.tail(end - 1);
            // 「る。」のような短い行を避ける。「（三）。」のように約物で長さがある行は許す。
            let short = match letters {
                _ if start == 0 => 0.,
                0 | 1 if ink < em * 2.25 => 4.,
                0..=2 => 0.3,
                _ => 0.,
            };
            if spare >= -EPSILON {
                return Some(Fitness {
                    spare,
                    cost: short,
                    density,
                });
            }
            cost = short;
        }
        cost += if spare >= -EPSILON {
            // 字間を十分の一字ずつ広げた状態を 1 とする。
            let count = (to.expandable - inner.expandable.min(to.expandable)).max(1);
            let first = (to.first - inner.first).max(0.) as f32;
            density = (spare - first).max(0.) / em / count as f32 * 10.;
            density.powi(2)
        } else {
            // 詰められる空きをすべて使っても、行全体を少し広げた状態より見やすい。
            let most = (to.shrink - inner.shrink) as f32;
            if -spare > most + EPSILON {
                return None;
            }
            let ratio = -spare / most.max(EPSILON);
            density = -ratio * 0.5;
            ratio.powi(2) * 0.3
        };
        Some(Fitness {
            spare,
            cost,
            density,
        })
    }

    pub fn fit_reserved(
        &self,
        run: &mut ShapedRun,
        number: usize,
        line: &mut LineLayout,
        reserved: f32,
    ) -> LineEdges {
        let start = line.glyph_start;
        let end = line.glyph_end;
        if start == end {
            return LineEdges::default();
        }
        let (indent, trim) = self.head(number, start);
        let mut width = line.advance - trim;
        let mut adjusted = trim > 0.
            || run.glyphs[start..end]
                .iter()
                .any(|g| g.trim_start != 0. || g.trim_end != 0.);
        if !self.gaps.is_empty() {
            run.glyphs[start].advance -= trim;
            for i in start + 1..end {
                if let Some(gap) = self.gaps[i] {
                    adjusted |= gap.advance != 0.;
                    width += gap.advance;
                    run.glyphs[i - 1].advance += gap.advance;
                }
            }
        }
        let room = self.measure(number) - indent;
        let Ending { hung, tail } = if reserved == 0. {
            self.ending(start, end, width, room)
        } else {
            Ending::default()
        };
        run.glyphs[end - 1].advance -= tail;
        width -= tail;
        adjusted |= tail > 0.;
        let stop = if hung > 0. { end - 1 } else { end };
        let gaps = |i: usize| self.gaps.get(i).copied().flatten();
        let over = width - hung - room;
        if self.evens() && reserved == 0. && over > EPSILON {
            let most: f32 = (start + 1..stop).filter_map(gaps).map(|g| g.shrink).sum();
            if most > 0. {
                let ratio = (over / most).min(1.);
                for i in start + 1..stop {
                    if let Some(gap) = gaps(i) {
                        run.glyphs[i - 1].advance -= gap.shrink * ratio;
                    }
                }
                width -= most * ratio;
                adjusted = true;
            }
        }
        let spare = (room - (width - hung) - reserved).max(0.);
        let shift = match self.style.text_align {
            TextAlign::Center => spare * 0.5,
            TextAlign::End => spare,
            TextAlign::Justify if reserved == 0. && end < run.glyphs.len() && spare > 0. => {
                let expandable =
                    || (start + 1..stop).filter(|&i| gaps(i).is_some_and(|gap| gap.expandable));
                let count = expandable().count();
                if count > 0 {
                    let first: f32 = expandable().filter_map(gaps).map(|gap| gap.first).sum();
                    let ratio = if first > 0. {
                        (spare / first).min(1.)
                    } else {
                        0.
                    };
                    let extra = (spare - first * ratio) / count as f32;
                    for i in expandable() {
                        let first = gaps(i).map_or(0., |gap| gap.first);
                        run.glyphs[i - 1].advance += first * ratio + extra;
                    }
                    width += spare;
                    adjusted = true;
                }
                0.
            }
            _ => 0.,
        };
        line.advance = width;
        LineEdges {
            shift: indent + shift,
            head: trim,
            tail,
            adjusted,
        }
    }
}
