//! 表紙、目次、柱、ページ番号のように、本文の外に置くもの。

use std::collections::BTreeSet;

use kumi_core::display_list::DisplayItem;
use kumi_core::import::{DocumentAdapter, XhtmlAdapter};
use kumi_core::layout::LayoutEngine;
use kumi_core::pagination::PaginatedChapter;

use crate::block::{across, viewport, WIDE};
use crate::chart::Trouble;
use crate::compose::{
    cell_stylesheet, hex, label_length, page_number_size, Landmark, Options, Page, Paper, Placed,
    RunningHead, Sheet, BASELINE, BODY, POINTS_PER_MM,
};
use crate::frame::{overlap, Ready};
use crate::markup::{self, Align, Framed};
use crate::text::{Family, Fonts, Role};

/// 柱、副題、目次の点線の色。
const QUIET: [u8; 3] = [0x55; 3];
/// 目次のページ番号のために空ける幅と、段階ごとの字下げ。文字の大きさに対する倍率。
const NUMBER_ROOM: f32 = 3.;
const INDENT: f32 = 1.2;
/// 目次の文字の一行の高さと、章の前の空き。文字の大きさに対する倍率。
const LINE: f32 = 1.5;
const CHAPTER_GAP: f32 = 0.6;
/// 「目次」という見出しの、本文に対する大きさと、後の空き。
const CONTENTS_TITLE: f32 = 1.7;
const CONTENTS_TITLE_GAP: f32 = 1.5;

/// 短い文章を組んだもの。
struct Piece {
    chapter: PaginatedChapter,
    /// 行の進む向きの長さ。組版の座標で表す。
    across: f32,
}

/// 文章の見た目。
#[derive(Clone, Copy)]
struct Look {
    heading: bool,
    align: Align,
}

fn piece(
    html: &str,
    look: Look,
    along: f32,
    options: &Options,
    fonts: &Fonts,
) -> Result<Piece, String> {
    let role = Role {
        family: match look.heading {
            true => Family::Heading,
            false => Family::Body,
        },
        bold: look.heading,
    };
    let html = cell_stylesheet(options, role, options.text_ink(), look.align, html);
    let chapter = XhtmlAdapter
        .import(&html)
        .and_then(|publication| {
            LayoutEngine::new(fonts)
                .layout_chapter(&publication, viewport(options.vertical, along, WIDE))
        })
        .map_err(|error| format!("表紙か目次を組めませんでした（{error}）。"))?;
    let across = across(&chapter, options.vertical);
    Ok(Piece { chapter, across })
}

fn colored(html: &str, color: [u8; 3]) -> String {
    let open = format!("<span data-kumi-style=\"color:{}\">", hex(color));
    // 段落をまたぐ書式はないので、段落ごとに付ける。
    let html = html.replace("</p><p>", &format!("</span></p><p>{open}"));
    format!("{open}{html}</span>")
}

/// 仮名から漢字やカタカナに変わるところと、空白や読点の後を言葉の切れ目とみなし、
/// 長さのそろう `lines` 行に分ける。`room` は一行の文字の数。書式や読みのある題名は分けない。
fn phrases(text: &str, lines: usize, room: f32) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    if text.contains(['<', '&']) || chars.len() > 200 {
        return None;
    }
    let kana = |c: char| matches!(c, 'ぁ'..='ゖ');
    let after = |c: char| matches!(c, '、' | '。' | '　' | ' ' | '：' | '・' | '」' | '）');
    let mut breaks = vec![0];
    breaks.extend((1..chars.len()).filter(|&at| {
        let (before, next) = (chars[at - 1], chars[at]);
        !kana(next)
            && !after(next)
            && !matches!(next, 'ー' | '？' | '！' | '々')
            && (kana(before) && !matches!(before, 'お' | 'ご') || after(before))
    }));
    breaks.push(chars.len());
    let width = |from: usize, to: usize| -> f32 {
        let widths = chars[from..to]
            .iter()
            .map(|c| if c.is_ascii() { 0.6 } else { 1. });
        widths.sum()
    };
    // `best[i]` は、`breaks[i]` までを決まった行数に分けたときの、行の長さの二乗の和と、行の始まり。
    let mut best: Vec<Option<(f32, Vec<usize>)>> = vec![None; breaks.len()];
    best[0] = Some((0., vec![]));
    for _ in 0..lines {
        let mut next = vec![None; breaks.len()];
        for end in 1..breaks.len() {
            for start in 0..end {
                let Some((cost, starts)) = &best[start] else {
                    continue;
                };
                let length = width(breaks[start], breaks[end]);
                let cost = cost + length * length;
                let better = next[end]
                    .as_ref()
                    .is_none_or(|(known, _): &(f32, Vec<usize>)| cost < *known);
                if length <= room && better {
                    let mut starts = starts.clone();
                    starts.push(breaks[start]);
                    next[end] = Some((cost, starts));
                }
            }
        }
        best = next;
    }
    let (_, starts) = best.pop()??;
    let ends = starts.iter().skip(1).copied().chain([chars.len()]);
    let lines: Vec<String> = starts
        .iter()
        .zip(ends)
        .map(|(&start, end)| chars[start..end].iter().collect::<String>())
        .collect();
    let lines: Vec<_> = lines.iter().map(|line| line.trim()).collect();
    Some(lines.join("</p><p>"))
}

/// 題名を紙面に合う大きさで組む。二行以上になるときは、行の長さをそろえる。
fn cover_title(
    html: &str,
    length: f32,
    room: f32,
    options: &Options,
    fonts: &Fonts,
) -> Result<(Piece, f32), String> {
    let look = Look {
        heading: true,
        align: Align::Start,
    };
    let mut size = (length / 15.).clamp(16., 48.);
    let color = options.heading_ink();
    let set = |along: f32| {
        let html = colored(html, color);
        piece(&html, look, along, options, fonts)
    };
    let mut title = set(length * BODY / size)?;
    while title.across * size / BODY > room && size > 8. {
        size *= 0.9;
        title = set(length * BODY / size)?;
    }
    let lines = title.across / (LINE * BODY);
    if lines > 1.5 && !html.contains("</p><p>") {
        // 言葉の切れ目で分けられるときは、分ける。
        if let Some(html) = phrases(html, lines.round() as usize, length / size) {
            let html = colored(&html, color);
            let along = length * BODY / size;
            return Ok((piece(&html, look, along, options, fonts)?, size / BODY));
        }
        let (mut low, mut high) = (0., length * BODY / size);
        for _ in 0..8 {
            let middle = (low + high) / 2.;
            if middle > BODY * 4. && set(middle)?.across <= title.across + 0.5 {
                high = middle;
            } else {
                low = middle;
            }
        }
        title = set(high)?;
    }
    Ok((title, size / BODY))
}

pub(crate) fn cover(
    title: &str,
    frames: Vec<Ready>,
    options: &Options,
    fonts: &Fonts,
    paper: &Paper,
    missing: &mut BTreeSet<char>,
) -> Result<Page, String> {
    let vertical = options.vertical;
    let mut sheet = Sheet::new(fonts, missing);
    let color = options.heading_ink();
    let left = paper.left(1);
    let (length, room) = if vertical {
        (paper.inner_height * 0.8, paper.inner_width * 0.45)
    } else {
        (paper.inner_width, paper.inner_height * 0.4)
    };
    // 題名の始まり。縦書きでは右端、横書きでは上端を表す。
    let mut at = if vertical {
        left + paper.inner_width * 0.84
    } else {
        paper.top + paper.inner_height * 0.24
    };
    if !title.is_empty() {
        let (piece, scale) = cover_title(title, length, room, options, fonts)?;
        let em = BODY * scale;
        let bar = if vertical {
            [at + em * 0.7, paper.top, 3., em * 2.]
        } else {
            [left, at - em * 0.7 - 3., em * 2., 3.]
        };
        sheet.page.rules.push((bar, color));
        let corner = if vertical {
            (at, paper.top)
        } else {
            (left, at)
        };
        sheet.place(&piece.chapter, corner, scale, options);
        let used = piece.across * scale + em * 0.5;
        at += if vertical { -used } else { used };
    }
    let plain = Look {
        heading: false,
        align: Align::Start,
    };
    if !options.subtitle.trim().is_empty() {
        let scale = (length / 28.).clamp(11., 22.) / BODY;
        let html = colored(
            &markup::inline(&options.subtitle, options.notation()),
            QUIET,
        );
        let piece = piece(&html, plain, length / scale, options, fonts)?;
        let corner = if vertical {
            (at, paper.top)
        } else {
            (left, at)
        };
        sheet.place(&piece.chapter, corner, scale, options);
        let used = piece.across * scale;
        at += if vertical { -used } else { used };
    }
    let heads = sheet.page.glyphs.len();
    // 日付と作成者は、紙面の終わりにそろえる。
    let scale = options.font_size * 1.15 / BODY;
    let look = Look {
        align: if vertical { Align::End } else { Align::Start },
        ..plain
    };
    let room = if vertical {
        paper.inner_height
    } else {
        paper.inner_width
    };
    let mut end = if vertical {
        left
    } else {
        paper.top + paper.inner_height
    };
    for text in [&options.author, &options.date] {
        if text.trim().is_empty() {
            continue;
        }
        let html = markup::inline(text, options.notation());
        let piece = piece(&html, look, room / scale, options, fonts)?;
        let used = piece.across * scale;
        let corner = if vertical {
            end += used;
            (end, paper.top)
        } else {
            end -= used;
            (left, end)
        };
        sheet.place(&piece.chapter, corner, scale, options);
    }
    // 縦書きでは、題名の下の空いたところに作成者と日付が入ることがあるので、文字どうしの重なりを調べる。
    let (head, foot) = sheet.page.glyphs.split_at(heads);
    let crossed = head.iter().any(|a| {
        let near = (a.size + options.font_size) / 2.;
        foot.iter()
            .any(|b| (a.x - b.x).abs() < near && (a.y - b.y).abs() < near)
    });
    let outside = if vertical {
        at < left || end > left + paper.inner_width
    } else {
        at > end
    };
    if outside || crossed {
        return Err(
            "表紙の文字が紙面に収まりません。題名、副題、作成者、日付のどれかを短くするか、余白を小さくしてください。"
                .into(),
        );
    }
    // 題名の前の線も、題名の一部とみなす。
    let bar = sheet.page.rules.first().map(|rule| rule.0);
    let title = match (bounds(head), bar) {
        (Some(a), Some(b)) => Some(union(a, b)),
        (a, _) => a,
    };
    let texts = [title, bounds(foot)];
    let mut page = sheet.page;
    page.fill = 1.;
    let mut others = vec![];
    let mut covered = [false; 2];
    let mut clash = None;
    for ready in frames {
        let rect = ready.rect(paper, 1);
        let photo = matches!(ready.frame.content, Framed::Photo(_));
        for (text, covered) in texts.iter().zip(&mut covered) {
            let Some(text) = text.filter(|text| overlap(text, &rect)) else {
                continue;
            };
            // 文字の全体が写真の上にあるときは、文字の下に白い地を敷く。
            if photo && inside(&text, &rect) {
                *covered = true;
            } else {
                clash.get_or_insert((ready.frame.name.clone(), ready.frame.place));
            }
        }
        ready.draw(&mut page, rect, paper, &others);
        others.push(rect);
    }
    for (text, covered) in texts.into_iter().zip(covered) {
        if let Some([x, y, width, height]) = text.filter(|_| covered) {
            let pad = options.font_size;
            let back = [x - pad, y - pad, width + 2. * pad, height + 2. * pad];
            page.rules.insert(0, (back, [255; 3]));
        }
    }
    if let Some((name, place)) = clash {
        page.troubles.push(Trouble {
            kind: "cover_overlap",
            chart: name,
            place,
            message: "枠が表紙の文字に重なっています。x か y を変えるか、小さくしてください。写真を表紙の全体に敷くときは「全面」と書きます。".into(),
        });
    }
    Ok(page)
}

/// 文字の全体を囲む、左、上、幅、高さ。
fn bounds(glyphs: &[Placed]) -> Option<[f32; 4]> {
    let boxes = glyphs.iter().filter(|glyph| !glyph.text.trim().is_empty());
    let boxes = boxes.map(|glyph| {
        let (x, y, size) = (glyph.x, glyph.y, glyph.size);
        // 位置は基線の左端で、倒した字形では上端になる。
        if glyph.sideways {
            [x - size * 0.12, y, size, size]
        } else {
            [x, y - size * 0.88, size, size]
        }
    });
    boxes.reduce(union)
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (left, top) = (a[0].min(b[0]), a[1].min(b[1]));
    let right = (a[0] + a[2]).max(b[0] + b[2]);
    let bottom = (a[1] + a[3]).max(b[1] + b[3]);
    [left, top, right - left, bottom - top]
}

fn inside(inner: &[f32; 4], outer: &[f32; 4]) -> bool {
    inner[0] >= outer[0]
        && inner[1] >= outer[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

struct Entry {
    piece: Piece,
    /// 行の始まりと、最後の行の文章の終わり。
    start: f32,
    end: f32,
    /// 章の前の空き。
    gap: f32,
    depth: usize,
    /// 見出しの番号。
    heading: usize,
}

/// 目次。長さはすべて組版の座標で表す。
pub(crate) struct Contents {
    title: Piece,
    /// ページごとの行。
    pages: Vec<Vec<Entry>>,
}

/// 最後の行の文章が終わる位置。
fn last_end(chapter: &PaginatedChapter, vertical: bool) -> f32 {
    let items = chapter.layout.chunks.iter().flat_map(|chunk| &chunk.items);
    let ends = items.filter_map(|item| match item {
        DisplayItem::TextRun { rect, .. } | DisplayItem::TateChuYoko { rect, .. } => {
            Some(if vertical {
                (-rect.origin.x, rect.bottom())
            } else {
                (rect.bottom(), rect.right())
            })
        }
        _ => None,
    });
    let far = |line: f32, end: f32, (next, length): (f32, f32)| {
        if next > line + BODY / 2. {
            (next, length)
        } else {
            (line.max(next), end.max(length))
        }
    };
    ends.fold((f32::MIN, 0.), |(line, end), next| far(line, end, next))
        .1
}

impl Contents {
    pub fn new(
        headings: &[(&str, usize)],
        options: &Options,
        fonts: &Fonts,
        paper: &Paper,
    ) -> Result<Self, String> {
        let vertical = options.vertical;
        let scale = options.font_size / BODY;
        let (along, room) = if vertical {
            (paper.inner_height / scale, paper.inner_width / scale)
        } else {
            (paper.inner_width / scale, paper.inner_height / scale)
        };
        let look = |heading| Look {
            heading,
            align: Align::Start,
        };
        let title = colored("目次", options.heading_ink());
        let title = piece(&title, look(true), along, options, fonts)?;
        let mut entries = vec![];
        for (heading, &(text, depth)) in headings.iter().enumerate() {
            if depth >= options.contents_depth {
                continue;
            }
            let start = (depth as f32 * INDENT * BODY).min(along / 4.);
            // 見出しだけの目次では、章を太字にしても区別にならない。
            let strong = depth == 0 && options.contents_depth > 1;
            let html = markup::literal(text, vertical);
            let length = (along - start - NUMBER_ROOM * BODY).max(BODY * 2.);
            let piece = piece(&html, look(strong), length, options, fonts)?;
            entries.push(Entry {
                end: start + last_end(&piece.chapter, vertical),
                piece,
                start,
                gap: if depth == 0 { CHAPTER_GAP * BODY } else { 0. },
                depth,
                heading,
            });
        }
        if title.across * CONTENTS_TITLE > room {
            return Err(
                "「目次」の見出しが紙面に収まりません。余白か文字を小さくしてください。".into(),
            );
        }
        let mut pages: Vec<Vec<Entry>> = vec![];
        let mut used = title.across * CONTENTS_TITLE + CONTENTS_TITLE_GAP * BODY;
        let mut rest = entries.into_iter().peekable();
        while let Some(entry) = rest.next() {
            // 章の行だけがページの最後に残らないよう、続く行も入るときだけ置く。
            let next = rest.peek().filter(|next| next.depth > entry.depth);
            let needed = entry.gap + entry.piece.across;
            let with_next = needed + next.map_or(0., |next| next.piece.across);
            let empty = pages.last().is_none_or(Vec::is_empty);
            if used + if empty { needed } else { with_next } > room {
                // 「目次」の見出しだけで紙面が埋まるときは、項目を次のページから置く。
                if pages.is_empty() {
                    pages.push(vec![]);
                }
                used = 0.;
                pages.push(vec![]);
                if needed > room {
                    return Err("目次の一つの行が、一ページに収まりません。見出しを短くするか、文字を小さくしてください。".into());
                }
            } else if pages.is_empty() {
                pages.push(vec![]);
            }
            used += needed;
            let last = pages.len() - 1;
            pages[last].push(entry);
        }
        Ok(Self { title, pages })
    }

    pub fn pages(&self) -> usize {
        self.pages.len()
    }

    /// `number` は、見出しの番号から、そのページの番号を引く。
    pub fn draw(
        &self,
        number: &dyn Fn(usize) -> usize,
        options: &Options,
        fonts: &Fonts,
        paper: &Paper,
        missing: &mut BTreeSet<char>,
    ) -> Vec<Page> {
        let vertical = options.vertical;
        let scale = options.font_size / BODY;
        let along = if vertical {
            paper.inner_height
        } else {
            paper.inner_width
        } / scale;
        let mut pages = vec![];
        for (index, entries) in self.pages.iter().enumerate() {
            let mut sheet = Sheet::new(fonts, missing);
            let left = paper.left(index + 1);
            // 行の向きと行の進む向きの位置を、紙面の位置に直す。
            let point = |along: f32, across: f32| {
                if vertical {
                    (
                        left + paper.inner_width - across * scale,
                        paper.top + along * scale,
                    )
                } else {
                    (left + along * scale, paper.top + across * scale)
                }
            };
            let mut at = 0.;
            if index == 0 {
                let title = scale * CONTENTS_TITLE;
                sheet.place(&self.title.chapter, point(0., 0.), title, options);
                at = self.title.across * CONTENTS_TITLE + CONTENTS_TITLE_GAP * BODY;
            }
            for (order, entry) in entries.iter().enumerate() {
                if order > 0 || index == 0 {
                    at += entry.gap;
                }
                sheet.place(&entry.piece.chapter, point(entry.start, at), scale, options);
                let (x, y) = point(0., at);
                let (length, thick) = (along * scale, entry.piece.across * scale);
                let rect = if vertical {
                    [x - thick, y, thick, length]
                } else {
                    [x, y, length, thick]
                };
                sheet.page.links.push((rect, entry.heading));
                at += entry.piece.across;
                let line = at - LINE * BODY / 2.;
                let digits = number(entry.heading).to_string();
                let digits_start =
                    sheet.contents_number(&digits, line, along, scale, &point, options);
                sheet.leaders(entry.end, digits_start, line, scale, &point, options);
            }
            sheet.page.fill = 1.;
            pages.push(sheet.page);
        }
        pages
    }
}

impl Sheet<'_> {
    /// 目次のページ番号を行の終わりに置き、その始まりを返す。`line` は行の中央。
    fn contents_number(
        &mut self,
        digits: &str,
        line: f32,
        along: f32,
        scale: f32,
        point: &dyn Fn(f32, f32) -> (f32, f32),
        options: &Options,
    ) -> f32 {
        let size = BODY * scale;
        let length = label_length(self.fonts, digits, size);
        if options.vertical {
            // 縦書きでも横に並べる。三桁以上は、行からはみ出さない幅に縮める。
            let shrink = (size * 1.2 / length).min(1.);
            let (x, y) = point(along - BODY / 2., line);
            let y = y + BASELINE * size * shrink;
            self.label(
                digits,
                x - length * shrink / 2.,
                y,
                size * shrink,
                options.text_ink(),
            );
            along - BODY
        } else {
            let (x, y) = point(along, line);
            self.label(
                digits,
                x - length,
                y + BASELINE * size,
                size,
                options.text_ink(),
            );
            along - length / scale
        }
    }

    /// 文章とページ番号の間を点でつなぐ。点の位置は、どの行でもそろえる。
    fn leaders(
        &mut self,
        start: f32,
        end: f32,
        line: f32,
        scale: f32,
        point: &dyn Fn(f32, f32) -> (f32, f32),
        options: &Options,
    ) {
        let step = BODY * 0.5;
        let size = 0.9;
        let first = ((start + BODY * 0.6) / step).ceil() as usize;
        let last = ((end - BODY * 0.4) / step).floor() as usize;
        for index in first..last.max(first) {
            let (x, y) = point(index as f32 * step, line);
            let rect = if options.vertical {
                [x - size / 2., y, size, size]
            } else {
                // 点は、文字の下端に近い高さに置く。
                [x, y + BODY * scale * 0.22, size, size]
            };
            self.page.rules.push((rect, QUIET));
        }
    }
}

/// `page` の最初の行が属する章。章がページの最初から始まるときは、すぐ下に見出しがあるので None とする。
pub(crate) fn chapter(headings: &[Landmark], page: usize) -> Option<&str> {
    let mut chapters = headings.iter().filter(|heading| heading.depth == 0);
    if chapters
        .clone()
        .any(|heading| heading.page == page && heading.leads)
    {
        return None;
    }
    let before = chapters.rfind(|heading| heading.page < page)?;
    Some(&before.text)
}

pub(crate) fn running_head(
    sheet: &mut Sheet,
    title: Option<&str>,
    chapter: Option<&str>,
    number: usize,
    options: &Options,
    paper: &Paper,
) {
    let outside_right = paper.bound_left(number);
    let right_page = outside_right;
    let (at_left, at_right) = match (options.running_head, options.facing) {
        (RunningHead::None, _) => return,
        (RunningHead::Title, false) => (title, None),
        (RunningHead::Chapter, false) => (None, chapter),
        (RunningHead::Both, false) => (title, chapter),
        (head, true) => {
            let text = match head {
                RunningHead::Title => title,
                RunningHead::Chapter => chapter,
                _ if right_page => chapter,
                _ => title,
            };
            if outside_right {
                (None, text)
            } else {
                (text, None)
            }
        }
    };
    let size = page_number_size(options);
    let y = paper.top / 2. + BASELINE * size;
    let both = at_left.is_some() && at_right.is_some();
    let room = paper.inner_width * if both { 0.47 } else { 1. };
    for (text, right) in [(at_left, false), (at_right, true)] {
        let Some(text) = text else { continue };
        let mut text = text.to_owned();
        while label_length(sheet.fonts, &text, size) > room {
            let kept = text.trim_end_matches('…').chars().count().saturating_sub(1);
            if kept == 0 {
                break;
            }
            text = text.chars().take(kept).chain(['…']).collect();
        }
        let left = paper.left(number);
        let x = if right {
            left + paper.inner_width - label_length(sheet.fonts, &text, size)
        } else {
            left
        };
        sheet.label(&text, x, y, size, QUIET);
    }
}

pub(crate) fn page_number(sheet: &mut Sheet, number: usize, options: &Options, paper: &Paper) {
    let size = page_number_size(options);
    let text = number.to_string();
    let length = label_length(sheet.fonts, &text, size);
    let left = paper.left(number);
    let x = match (options.facing, paper.bound_left(number)) {
        (false, _) => left + (paper.inner_width - length) / 2.,
        (true, true) => left + paper.inner_width - length,
        (true, false) => left,
    };
    let y = paper.height - options.margin_bottom * POINTS_PER_MM / 2. + BASELINE * size;
    sheet.label(&text, x, y, size, options.text_ink());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_break_between_words() {
        let split = |text: &str, lines, room| {
            phrases(text, lines, room).map(|text| text.replace("</p><p>", "/"))
        };
        assert_eq!(
            split("市民図書館の夜間開館に関する提案", 2, 15.).as_deref(),
            Some("市民図書館の/夜間開館に関する提案")
        );
        assert_eq!(
            split("2026年度　来館者のアンケートの結果", 2, 15.).as_deref(),
            Some("2026年度　来館者の/アンケートの結果")
        );
        // 切れ目がないか、行に収まらないときは分けない。
        assert_eq!(split("市民図書館夜間開館計画書案", 2, 10.), None);
        assert_eq!(split("市民図書館の夜間開館に関する提案", 2, 8.), None);
    }
}
