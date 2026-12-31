//! 章単位のページ組版。表示命令と原文位置は連続表示と共有する。

use crate::area::Area;
use crate::display_list::LayoutResult;
use crate::error::{KumiCoreError, Result};
use crate::geometry::Rect;
use crate::layout::{column_page, fit_text_scale, LayoutEngine, ViewportSpec};
use crate::model::{Block, Publication};
use crate::shaping::Shaper;
use crate::source::SourceRange;
use crate::style::WritingMode;

/// 足し算で生じる位置の誤差。
const ROUNDING: f32 = 0.01;

pub(crate) struct PageLine {
    pub start: f32,
    pub advance: f32,
    pub source: SourceRange,
    pub block: SourceRange,
    pub heading: bool,
    pub footnote: bool,
    pub break_before: bool,
}

impl PageLine {
    pub fn atomic(start: f32, advance: f32, source: SourceRange) -> Self {
        Self {
            start,
            advance,
            source,
            block: source,
            heading: false,
            footnote: false,
            break_before: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Page {
    /// 連続組版内の表示領域。負の X 座標もある。描画時は左上を原点に移す。
    pub clip: Rect,
    pub source: SourceRange,
    pub line_count: usize,
    /// 連続組版のページ先頭から脚注までの距離。紙面への変換時に脚注を末尾へ寄せる。
    pub footnote_start: Option<f32>,
}

#[derive(Debug)]
pub struct PaginatedChapter {
    pub layout: LayoutResult,
    pub pages: Vec<Page>,
}

impl PaginatedChapter {
    /// タグや段落間の空白では直前のページを選ぶ。章の識別子はホストが管理する。
    pub fn page_at(&self, offset: u32) -> Option<usize> {
        let found = page_index(&self.pages, offset, |page| page.source.start)?;
        // よける場所でふさがったページは、次に行のあるページと同じ位置を持つ。
        let blank = self.pages[found..]
            .iter()
            .take_while(|page| page.line_count == 0);
        Some(found + blank.count())
    }
}

fn page_index<T>(pages: &[T], offset: u32, start: impl Fn(&T) -> u32) -> Option<usize> {
    let last = pages
        .partition_point(|page| start(page) <= offset)
        .saturating_sub(1);
    // 文字参照を含む長い段落などでは、複数のページが同じ原文範囲を共有する。
    // 最後のページを選ぶと、位置の保存と復元を繰り返すたびに先へ進んでしまう。
    let first = start(pages.get(last)?);
    Some(pages.partition_point(|page| start(page) < first))
}

impl<S: Shaper> LayoutEngine<S> {
    pub fn layout_chapter(
        &self,
        chapter: &Publication,
        viewport: ViewportSpec,
    ) -> Result<PaginatedChapter> {
        self.or_stack_tables(chapter, |chapter| {
            Ok(self.paginate(chapter, viewport, &[], &[])?.0)
        })
    }

    /// `obstacles` の場所をよけて本文を組む。ページごとに、ページの左上から測った長方形を渡す。
    ///
    /// 行の途中に長方形があるときは、左右（縦書きでは上下）のうち長いほうに行を置く。
    /// 一行を置く長さがなければ、その先まで行を送る。画像と区切りの線は、行の全体が空いた場所に置く。
    /// 表の行はよけない。ページがすべてふさがると、行のないページになる。
    ///
    /// `known` には、組んだ後のページの始まりが入る。同じ章の `n` ページ目に長方形を加えて組み直すときは、
    /// 先頭の `n + 1` 個だけを残して渡すと、その続きから組む。初めて組むときと、ほかを変えたときは空にする。
    pub fn layout_chapter_around(
        &self,
        chapter: &Publication,
        viewport: ViewportSpec,
        obstacles: &[Vec<Rect>],
        known: &mut Vec<f32>,
    ) -> Result<PaginatedChapter> {
        let blocked = |page: usize| obstacles.get(page).is_some_and(|page| !page.is_empty());
        if !(0..obstacles.len()).any(blocked) {
            known.clear();
            return self.layout_chapter(chapter, viewport);
        }
        if known.is_empty() {
            known.push(0.);
        }
        let first = known.clone();
        let (result, starts) = self.or_stack_tables(chapter, |chapter| {
            // よける場所はページから測るので、ページの始まりを前から一つずつ決めて組み直す。
            let mut origins = first.clone();
            loop {
                let (result, starts) = self.paginate(chapter, viewport, &origins, obstacles)?;
                let mut settled = true;
                while settled && origins.len() < starts.len() {
                    let page = origins.len();
                    origins.push(starts[page]);
                    settled = !blocked(page) && !blocked(page - 1);
                }
                if settled {
                    return Ok((result, origins));
                }
            }
        })?;
        *known = starts;
        Ok(result)
    }

    /// `origins` は、始まりの決まっているページの位置。各ページの始まりも返す。
    fn paginate(
        &self,
        chapter: &Publication,
        viewport: ViewportSpec,
        origins: &[f32],
        obstacles: &[Vec<Rect>],
    ) -> Result<(PaginatedChapter, Vec<f32>)> {
        if !viewport.width.is_finite()
            || !viewport.height.is_finite()
            || viewport.width <= 0.0
            || viewport.height <= 0.0
        {
            return Err(KumiCoreError::InvalidGeometry(
                "expected positive page size",
            ));
        }
        let [section] = chapter.sections.as_slice() else {
            return Err(KumiCoreError::Layout("expected one section per chapter"));
        };
        for block in &section.blocks {
            let simple = |b: &Block| matches!(b, Block::Paragraph { .. } | Block::Heading { .. });
            if match block {
                Block::List { items, .. } => items.iter().any(|i| !i.blocks.iter().all(simple)),
                Block::BlockQuote { blocks, .. } => !blocks.iter().all(simple),
                _ => false,
            } {
                return Err(KumiCoreError::Layout("unsupported block in chapter"));
            }
        }
        let vertical = section.style.writing_mode == WritingMode::VerticalRl;
        let capacity = if vertical {
            viewport.width
        } else {
            viewport.height
        };
        let typography = &section.style.typography;
        let mut lines = Vec::new();
        let area = Area::new(origins, obstacles, viewport, vertical);
        let layout = self.layout_with_lines(chapter, viewport, Some(&mut lines), area)?;
        let mut starts = Vec::new();
        let mut pages = Vec::new();
        let mut start = 0;
        while start < lines.len() {
            let number = pages.len();
            let origin = origins.get(number).copied().unwrap_or(lines[start].start);
            let next = origins.get(number + 1).copied();
            starts.push(origin);
            let mut end = start;
            while end < lines.len() {
                let line = &lines[end];
                if !line.advance.is_finite() || line.advance <= 0.0 {
                    return Err(KumiCoreError::InvalidGeometry("invalid line advance"));
                }
                if next.is_some_and(|next| line.start >= next - ROUNDING) {
                    break;
                }
                if end > start && (line.break_before || (lines[end - 1].footnote && !line.footnote))
                {
                    break;
                }
                if line.start - origin + line.advance > capacity {
                    break;
                }
                end += 1;
            }
            // よける場所がページをふさぎ、最初の行が後ろのページに送られた。
            if end == start && lines[start].start > origin + ROUNDING {
                let at = lines[start].source.start;
                pages.push(Page {
                    clip: if vertical {
                        Rect::new(viewport.width - origin, 0., 0., viewport.height)
                    } else {
                        Rect::new(0., origin, viewport.width, 0.)
                    },
                    source: SourceRange::new(at, at),
                    line_count: 0,
                    footnote_start: None,
                });
                continue;
            }
            if end == start {
                return Err(KumiCoreError::InvalidGeometry(
                    "page cannot fit one whole line",
                ));
            }
            // 見出しを末尾に残さず、段落の先頭・末尾だけの一行を避ける。
            // 小さなページで両立できないときも、行を分断せず必ず先に進む。
            if next.is_none()
                && end < lines.len()
                && !lines[end].break_before
                && !lines[end - 1].footnote
            {
                end = (start + 1..=end)
                    .rev()
                    .min_by_key(|&i| {
                        break_penalty(&lines, start, i, typography.orphans, typography.widows)
                    })
                    .unwrap_or(end);
            }
            let last = &lines[end - 1];
            let extent = last.start - origin + last.advance;
            let clip = if vertical {
                Rect::new(
                    viewport.width - origin - extent,
                    0.0,
                    extent,
                    viewport.height,
                )
            } else {
                Rect::new(0.0, origin, viewport.width, extent)
            };
            pages.push(Page {
                clip,
                source: lines[start..end]
                    .iter()
                    .fold(lines[start].source, |range, line| range.join(line.source)),
                line_count: end - start,
                footnote_start: lines[start..end]
                    .iter()
                    .find(|l| l.footnote)
                    .map(|l| l.start - origin),
            });
            start = end;
        }
        Ok((PaginatedChapter { layout, pages }, starts))
    }
}

fn break_penalty(
    lines: &[PageLine],
    start: usize,
    end: usize,
    orphans: usize,
    widows: usize,
) -> u8 {
    let last = &lines[end - 1];
    let next = &lines[end];
    if next.footnote && !last.footnote {
        return 3;
    }
    if last.heading {
        return 4;
    }
    if last.block != next.block {
        return 0;
    }
    let before = lines[start..end]
        .iter()
        .rev()
        .take(orphans)
        .take_while(|l| l.block == last.block)
        .count();
    let after = lines[end..]
        .iter()
        .take(widows)
        .take_while(|l| l.block == last.block)
        .count();
    u8::from(before < orphans) + u8::from(after < widows)
}

impl PaginatedChapter {
    /// 改ページで残した空白をスクロール座標へ反映する。描画と操作範囲がずれないよう
    /// 全種類の矩形に同じ移動量を適用する。縦書きの原点は表示領域の右端。
    pub(crate) fn into_scroll_layout(
        mut self,
        viewport: ViewportSpec,
        vertical: bool,
        columns: usize,
        gap: f32,
    ) -> LayoutResult {
        use crate::display_list::DisplayItem::*;
        let page = self.layout.viewport;
        self.layout.viewport = viewport;
        if self.pages.is_empty() {
            return self.layout;
        }
        let extent = if vertical { page.width } else { page.height };
        let start = |r: Rect| {
            if vertical {
                page.width - r.right()
            } else {
                r.origin.y
            }
        };
        let length = |r: Rect| {
            if vertical {
                r.size.width
            } else {
                r.size.height
            }
        };
        // ページの境界にある浮動小数点の丸めを避けるため、所属は矩形の中央で判定する。
        let placement = |middle: f32| {
            let index = self
                .pages
                .partition_point(|p| start(p.clip) <= middle)
                .saturating_sub(1);
            let current = &self.pages[index];
            let pad = if current
                .footnote_start
                .is_some_and(|n| middle >= start(current.clip) + n)
            {
                (extent - length(current.clip)).max(0.)
            } else {
                0.
            };
            let stride = if vertical { page.height } else { page.width } + gap;
            (
                extent * (index / columns) as f32 - start(self.pages[index].clip) + pad,
                stride * (index % columns) as f32,
            )
        };
        let move_rect = |r: &mut Rect| {
            let (delta, inline) = placement(start(*r) + length(*r) * 0.5);
            let dy = if vertical { inline } else { delta };
            r.origin.y += dy;
            if vertical {
                r.origin.x += viewport.width - page.width - delta;
            } else {
                r.origin.x += inline;
            }
            dy
        };
        let mut begin = 0.;
        for chunk in &mut self.layout.chunks {
            for item in &mut chunk.items {
                match item {
                    TextRun { rect, baseline, .. } => {
                        *baseline += move_rect(rect);
                    }
                    RubyText {
                        base_rect,
                        ruby_rect,
                        ..
                    } => {
                        move_rect(base_rect);
                        move_rect(ruby_rect);
                    }
                    Image { rect, .. }
                    | TateChuYoko { rect, .. }
                    | NoteRef { rect, .. }
                    | ListMarker { rect, .. }
                    | Decoration { rect, .. }
                    | Rule { rect, .. } => {
                        move_rect(rect);
                    }
                }
            }
            for r in chunk
                .hit_regions
                .iter_mut()
                .flat_map(|h| &mut h.rects)
                .chain(
                    chunk
                        .accessibility_ranges
                        .iter_mut()
                        .flat_map(|a| &mut a.rects),
                )
            {
                move_rect(r);
            }
            let end = start(chunk.bounds) + length(chunk.bounds);
            if columns > 1 {
                // 複数の段にまたがるチャンクは段ごとに戻るため、表示判定には紙面全体を使う。
                let sheet = |pos| {
                    self.pages
                        .partition_point(|p| start(p.clip) <= pos)
                        .saturating_sub(1)
                        / columns
                };
                let from = sheet(start(chunk.bounds));
                let to = sheet((end - 0.01).max(start(chunk.bounds))).max(from) + 1;
                let size = (to - from) as f32 * extent;
                chunk.bounds = if vertical {
                    Rect::new(
                        viewport.width - to as f32 * extent,
                        0.,
                        size,
                        viewport.height,
                    )
                } else {
                    Rect::new(0., from as f32 * extent, viewport.width, size)
                };
                continue;
            }
            let limit = end + placement(end - 0.5).0;
            chunk.bounds = if vertical {
                Rect::new(viewport.width - limit, 0., limit - begin, viewport.height)
            } else {
                Rect::new(0., begin, viewport.width, limit - begin)
            };
            begin = limit;
        }
        if columns > 1 {
            return self.layout;
        }
        if let Some(last) = self.layout.chunks.last_mut() {
            let pad = (self.pages.len() as f32 * extent - begin).max(0.);
            if vertical {
                last.bounds.origin.x -= pad;
                last.bounds.size.width += pad;
            } else {
                last.bounds.size.height += pad;
            }
        }
        self.layout
    }
}

/// 組版結果を持たない、章ごとのページの原文範囲。表示する章だけを別に組版する場合に使う。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterPages {
    pub writing_mode: WritingMode,
    pub sources: Vec<SourceRange>,
}

impl<S: Shaper> LayoutEngine<S> {
    /// 寸法は紙面全体。段組なら、横に並ぶ段をまとめて一ページと数える。
    pub fn layout_chapter_pages(
        &self,
        chapter: &Publication,
        viewport: ViewportSpec,
    ) -> Result<ChapterPages> {
        fit_text_scale(chapter, |chapter| self.count_pages(chapter, viewport))
    }

    fn count_pages(&self, chapter: &Publication, viewport: ViewportSpec) -> Result<ChapterPages> {
        let [section] = chapter.sections.as_slice() else {
            return Err(KumiCoreError::Layout("expected one section per chapter"));
        };
        let (page, columns, _) = column_page(section, viewport, None);
        let pages = self.layout_chapter(chapter, page)?.pages;
        Ok(ChapterPages {
            writing_mode: section.style.writing_mode,
            sources: pages
                .chunks(columns)
                .map(|sheet| {
                    sheet
                        .iter()
                        .fold(sheet[0].source, |range, page| range.join(page.source))
                })
                .collect(),
        })
    }
}

/// 通しページ番号の索引。番号と章はすべて 0 始まり。
#[derive(Debug, Default, Clone)]
pub struct BookIndex {
    chapters: Vec<ChapterPages>,
    ends: Vec<usize>,
}

impl BookIndex {
    /// 末尾の次を指定すると章を追加する。範囲外なら何も変更せず false を返す。
    pub fn set_chapter(&mut self, index: usize, chapter: ChapterPages) -> bool {
        if index < self.chapters.len() {
            self.chapters[index] = chapter;
        } else if index == self.chapters.len() {
            self.chapters.push(chapter);
        } else {
            return false;
        }
        self.ends.truncate(index);
        for chapter in &self.chapters[index..] {
            self.ends.push(self.page_count() + chapter.sources.len());
        }
        true
    }

    pub fn page_count(&self) -> usize {
        self.ends.last().copied().unwrap_or(0)
    }

    pub fn chapter(&self, index: usize) -> Option<&ChapterPages> {
        self.chapters.get(index)
    }

    pub fn address(&self, number: usize) -> Option<PageAddress> {
        let chapter = self.ends.partition_point(|&n| n <= number);
        self.chapters.get(chapter)?;
        Some(PageAddress {
            chapter,
            page: number - self.first(chapter),
        })
    }

    fn first(&self, index: usize) -> usize {
        if index == 0 {
            0
        } else {
            self.ends[index - 1]
        }
    }

    pub fn page_at(&self, chapter: usize, offset: u32) -> Option<usize> {
        let sources = &self.chapters.get(chapter)?.sources;
        Some(page_index(sources, offset, |source| source.start)? + self.first(chapter))
    }

    /// 0 始まりの通しページを含む見開き。戻り値は画面の左、右の順。
    pub fn spread(&self, number: usize, right_bound: bool) -> Option<[Option<usize>; 2]> {
        self.address(number)?;
        let start = number / 2 * 2;
        let next = start + 1;
        let mut pages = [Some(start), (next < self.page_count()).then_some(next)];
        if right_bound {
            pages.reverse()
        }
        Some(pages)
    }
}

/// 全章の組版結果を保持する本。章の順序は呼び出し側が決める。
/// 原文位置やアクション、画像 ID は章ごとに独立する。
#[derive(Debug)]
pub struct PaginatedBook {
    viewport: ViewportSpec,
    chapters: Vec<PaginatedChapter>,
    index: BookIndex,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageAddress {
    pub chapter: usize,
    pub page: usize,
}

impl PaginatedBook {
    pub fn layout<S: Shaper>(
        engine: &LayoutEngine<S>,
        chapters: &[Publication],
        viewport: ViewportSpec,
    ) -> Result<Self> {
        let mut book = Self {
            viewport,
            chapters: Vec::with_capacity(chapters.len()),
            index: BookIndex::default(),
        };
        for source in chapters {
            let chapter = fit_text_scale(source, |p| engine.layout_chapter(p, viewport))?;
            book.index
                .set_chapter(book.chapters.len(), page_sources(source, &chapter));
            book.chapters.push(chapter);
        }
        Ok(book)
    }

    pub fn page_count(&self) -> usize {
        self.index.page_count()
    }

    pub fn chapter(&self, index: usize) -> Option<&PaginatedChapter> {
        self.chapters.get(index)
    }

    /// 差し替えが失敗した場合は表示中の章とページ番号を保つ。
    pub fn replace_chapter<S: Shaper>(
        &mut self,
        engine: &LayoutEngine<S>,
        index: usize,
        source: &Publication,
    ) -> Result<()> {
        let slot = self
            .chapters
            .get_mut(index)
            .ok_or(KumiCoreError::Layout("chapter out of range"))?;
        let chapter = fit_text_scale(source, |p| engine.layout_chapter(p, self.viewport))?;
        self.index
            .set_chapter(index, page_sources(source, &chapter));
        *slot = chapter;
        Ok(())
    }

    pub fn address(&self, number: usize) -> Option<PageAddress> {
        self.index.address(number)
    }

    pub fn page_at(&self, chapter: usize, offset: u32) -> Option<usize> {
        self.index.page_at(chapter, offset)
    }

    /// 0 始まりの通しページを含む見開き。戻り値は画面の左、右の順。
    pub fn spread(&self, number: usize, right_bound: bool) -> Option<[Option<PageAddress>; 2]> {
        let pages = self.index.spread(number, right_bound)?;
        Some(pages.map(|page| page.and_then(|number| self.address(number))))
    }
}

fn page_sources(source: &Publication, chapter: &PaginatedChapter) -> ChapterPages {
    ChapterPages {
        writing_mode: source.sections[0].style.writing_mode,
        sources: chapter.pages.iter().map(|page| page.source).collect(),
    }
}
