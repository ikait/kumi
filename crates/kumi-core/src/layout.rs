use std::cell::OnceCell;
use std::ops::Range;
use std::sync::Arc;

use crate::action::{ActionId, ActionTableBuilder};
use crate::area::{Area, Line, Slot};
use crate::chunk::{ChunkBuilder, ChunkDependencies};
use crate::composition::{tighten, LineEdges, Spacing};
use crate::display_list::{
    AccessibilityRange, AccessibilityRole, ChunkLayout, DecorationKind, DisplayItem, HitKind,
    HitRegion, LayoutResult,
};
use crate::error::{KumiCoreError, Result};
use crate::geometry::{Rect, Size};
use crate::line_break::{LineBreakRules, LineBreaker};
use crate::model::{Block, Inline, InlineStyle, Publication, Section, TableCell, MAX_TABLE_DEPTH};
use crate::pagination::PageLine;
use crate::shaping::Shaper;
use crate::source::{DocumentVersion, FontVersion, SectionId, SourceRange, StyleVersion};
use crate::style::{ResolvedStyle, WritingMode};
use serde::{Deserialize, Serialize};
use unicode_segmentation::UnicodeSegmentation;

const BLOCKQUOTE_INDENT: f32 = 16.0;
const LIST_MARKER_WIDTH: f32 = 16.0;
const LIST_CONTENT_INDENT: f32 = 24.0;
/// よける場所の横に置く行の、最小の長さ。文字の大きさに対する倍率。
const SHORTEST_LINE: f32 = 6.;
const UNORDERED_LIST_MARKER: &str = "-";

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ViewportSpec {
    pub width: f32,
    pub height: f32,
}

pub struct LayoutEngine<S> {
    shaper: S,
    chunk_builder: ChunkBuilder,
    line_breaker: LineBreaker,
}

/// 一段分のページ寸法、段数、段の間隔。画面表示とページ番号の計算で同じ値を使う。
pub(crate) fn column_page(
    section: &Section,
    viewport: ViewportSpec,
    extent: Option<f32>,
) -> (ViewportSpec, usize, f32) {
    let vertical = section.style.writing_mode == WritingMode::VerticalRl;
    let typography = &section.style.typography;
    let columns = typography.columns.clamp(1, 8);
    let gap = typography.column_gap * section.style.font_size * typography.text_scale;
    let inline = |size: f32| (size - (columns - 1) as f32 * gap) / columns as f32;
    let page = if vertical {
        ViewportSpec {
            width: extent.unwrap_or(viewport.width),
            height: inline(viewport.height),
        }
    } else {
        ViewportSpec {
            width: inline(viewport.width),
            height: extent.unwrap_or(viewport.height),
        }
    };
    (page, columns, gap)
}

/// 列の多い表や小さな紙面は、端末の倍率を掛けると収まらないことがある。
/// 大きな文字を選んだ人にだけ本文が出なくなるのを避け、収まる倍率まで下げる。
/// ページ番号の計算と画面表示の両方で使い、同じ倍率に揃える。
pub(crate) fn fit_text_scale<T>(
    publication: &Publication,
    layout: impl Fn(&Publication) -> Result<T>,
) -> Result<T> {
    let enlarged = |p: &Publication| {
        p.sections
            .iter()
            .any(|s| s.style.typography.text_scale > 1.)
    };
    let mut result = layout(publication);
    if matches!(result, Err(KumiCoreError::InvalidGeometry(_))) && enlarged(publication) {
        let mut smaller = publication.clone();
        while matches!(result, Err(KumiCoreError::InvalidGeometry(_))) && enlarged(&smaller) {
            for section in &mut smaller.sections {
                let scale = &mut section.style.typography.text_scale;
                *scale = scale.min((*scale * 0.9).max(1.));
            }
            result = layout(&smaller);
        }
    }
    result
}

impl<S: Shaper> LayoutEngine<S> {
    pub fn new(shaper: S) -> Self {
        Self {
            shaper,
            chunk_builder: ChunkBuilder::new(8),
            line_breaker: LineBreaker,
        }
    }

    pub fn layout_publication(
        &self,
        publication: &Publication,
        viewport: ViewportSpec,
    ) -> Result<LayoutResult> {
        fit_text_scale(publication, |p| self.layout_at_text_scale(p, viewport))
    }

    fn layout_at_text_scale(
        &self,
        publication: &Publication,
        viewport: ViewportSpec,
    ) -> Result<LayoutResult> {
        if let [section] = publication.sections.as_slice() {
            let t = &section.style.typography;
            // 行数を指定したラベルは紙面の残りを空白で埋めず、表示した行の寸法を返す。
            if t.max_lines == 0 && (t.columns > 1 || t.page_extent.is_some()) {
                let vertical = section.style.writing_mode == WritingMode::VerticalRl;
                let (page, columns, gap) = column_page(section, viewport, t.page_extent);
                return Ok(self
                    .layout_chapter(publication, page)?
                    .into_scroll_layout(viewport, vertical, columns, gap));
            }
        }
        self.or_stack_tables(publication, |publication| {
            self.layout_with_lines(publication, viewport, None, Area::default())
        })
    }

    /// 表が収まらずに失敗したら、許可されている場合だけ表を段落にして組み直す。
    /// 本を開く前に全章の表の大きさを調べることはできず、一つの表で本全体が読めなくなるのを防ぐ。
    /// 原文の位置は変わらないため、ページ番号と表示のどちらから呼んでも同じ結果になる。
    pub(crate) fn or_stack_tables<T>(
        &self,
        publication: &Publication,
        layout: impl Fn(&Publication) -> Result<T>,
    ) -> Result<T> {
        let stackable = publication.sections.iter().any(|section| {
            section.style.typography.stack_tables
                && section
                    .blocks
                    .iter()
                    .any(|block| matches!(block, Block::TableRows { .. }))
        });
        match layout(publication) {
            Err(KumiCoreError::InvalidGeometry(_)) if stackable => {
                layout(&stack_tables(publication))
            }
            result => result,
        }
    }

    pub(crate) fn layout_with_lines(
        &self,
        publication: &Publication,
        viewport: ViewportSpec,
        mut page_lines: Option<&mut Vec<PageLine>>,
        area: Area,
    ) -> Result<LayoutResult> {
        let mut actions = ActionTableBuilder::new();
        let mut layouts = Vec::new();

        for section in &publication.sections {
            // 各描画命令には解決済みの書式だけを渡し、スタイルシートの複製を避ける。
            let mut body = section.style.clone();
            let block_rules = std::mem::take(&mut body.typography.block_rules);
            let headings = std::mem::take(&mut body.typography.heading_rules)
                .into_iter()
                .map(|(level, rules)| {
                    (
                        level,
                        crate::stylesheet::HeadingStyle::resolve(&body, &rules).scaled(),
                    )
                })
                .collect::<std::collections::BTreeMap<_, _>>();
            // 段落と見出しの指定は端末の倍率を掛ける前の本文を基準に解決する。
            let base = body.clone();
            let scale = body.typography.text_scale;
            let body = body.scaled();
            let section_has_ruby = blocks_have_ruby(&section.blocks, 0);
            let metrics = LineMetrics::new(&body, section_has_ruby);
            let area = if area.is_open() {
                Area::open(inline_constraint(body.writing_mode, viewport, 0.))
            } else {
                area.clone()
                    .fitted(body.font_size * SHORTEST_LINE, metrics.pitch)
            };
            let mut previous_margin: f32 = 0.;
            let dependencies = ChunkDependencies {
                style_version: StyleVersion(1),
                font_version: FontVersion(1),
                viewport_width: viewport.width,
                writing_mode: section.style.writing_mode,
            };
            let chunks = self.chunk_builder.build_for_section(section, dependencies);
            let mut section_y = 0.0;
            let mut section_column_offset = 0.0;

            let mut remaining = body.typography.max_lines;
            let limited = remaining > 0;
            for chunk in chunks {
                if limited && remaining == 0 {
                    break;
                }
                let chunk_start_y = section_y;
                let chunk_start_column_offset = section_column_offset;
                let mut y = chunk_start_y;
                let mut column_offset = chunk_start_column_offset;
                let mut items = Vec::new();
                let mut hit_regions = Vec::new();
                let mut accessibility_ranges = Vec::new();

                for index in chunk.block_range.clone() {
                    if limited && remaining == 0 {
                        break;
                    }
                    let block = &section.blocks[index];
                    let more_blocks = index + 1 < section.blocks.len();
                    let local = block_rules.get(&block.source().start).and_then(|chain| {
                        let mut parent = base.clone();
                        let mut result = None;
                        for rules in chain {
                            let layer = crate::stylesheet::HeadingStyle::resolve(&parent, rules);
                            parent = layer.text.clone();
                            result = Some(layer);
                        }
                        result.map(|layer| layer.scaled())
                    });
                    let heading = local.as_ref().or(match block {
                        Block::Heading { level, .. } => headings.get(level),
                        _ => None,
                    });
                    if index > 0 && matches!(block, Block::Paragraph { .. } | Block::Heading { .. })
                    {
                        let gap = (body.font_size * body.typography.paragraph_spacing)
                            .max(previous_margin)
                            .max(heading.map_or(0., |h| h.before));
                        match section.style.writing_mode {
                            WritingMode::HorizontalTb => y += gap,
                            WritingMode::VerticalRl => column_offset += gap,
                        }
                    }
                    previous_margin = heading.map_or(0., |h| h.after);
                    let position = match section.style.writing_mode {
                        WritingMode::HorizontalTb => &mut y,
                        WritingMode::VerticalRl => &mut column_offset,
                    };
                    if heading.is_some_and(|h| h.new_page) {
                        *position = area.next_page(*position);
                    }
                    match block {
                        Block::Paragraph { inlines, .. } | Block::Heading { inlines, .. } => {
                            let start = page_lines.as_ref().map_or(0, |lines| lines.len());
                            let (text, line_metrics) = heading.map_or((&body, metrics), |h| {
                                // 段落に書式の指定があっても、ルビのない隣の段落と行の中の文字位置を揃える。
                                let has_ruby = match block {
                                    Block::Paragraph { .. } => section_has_ruby,
                                    _ => blocks_have_ruby(std::slice::from_ref(block), 0),
                                };
                                (&h.text, LineMetrics::new(&h.text, has_ruby))
                            });
                            self.layout_inlines(
                                publication,
                                section.id,
                                &mut actions,
                                text,
                                line_metrics,
                                viewport,
                                &area,
                                inlines,
                                heading.map_or(0., |h| h.indent),
                                &mut y,
                                &mut column_offset,
                                &mut items,
                                &mut hit_regions,
                                &mut accessibility_ranges,
                                limited.then_some((&mut remaining, more_blocks)),
                                page_lines.as_deref_mut().map(|lines| (lines, block)),
                            )?;
                            if heading.is_some_and(|h| h.new_page) {
                                if let Some(first) = page_lines
                                    .as_deref_mut()
                                    .and_then(|lines| lines.get_mut(start))
                                {
                                    first.break_before = true;
                                }
                            }
                        }
                        Block::Figure {
                            asset_id,
                            source,
                            alt_text,
                            ..
                        } => {
                            let asset = publication
                                .assets
                                .iter()
                                .find(|asset| asset.id == *asset_id)
                                .ok_or_else(|| {
                                    KumiCoreError::MissingAsset(format!("{asset_id:?}"))
                                })?;
                            let vertical = body.writing_mode == WritingMode::VerticalRl;
                            let size = asset.intrinsic_size;
                            let ratio = if size.width > 0. && size.height > 0. {
                                size.width / size.height
                            } else {
                                1.
                            };
                            let (width, height) = if page_lines.is_some() || vertical {
                                let width = viewport.width.min(viewport.height * ratio);
                                (width, width / ratio)
                            } else {
                                (viewport.width, viewport.width / ratio)
                            };
                            let slot = if vertical {
                                area.block(column_offset, height, width)
                            } else {
                                area.block(y, width, height)
                            };
                            let rect = if vertical {
                                column_offset = slot.at;
                                let x = viewport.width - column_offset - width;
                                Rect::new(x, slot.from, width, height)
                            } else {
                                y = slot.at;
                                Rect::new(slot.from, y, width, height)
                            };
                            if let Some(lines) = page_lines.as_deref_mut() {
                                lines.push(PageLine::atomic(
                                    if vertical { column_offset } else { y },
                                    if vertical { width } else { height },
                                    *source,
                                ));
                            }

                            items.push(DisplayItem::Image {
                                source: *source,
                                asset_id: *asset_id,
                                rect,
                                intrinsic_size: asset.intrinsic_size,
                            });
                            hit_regions.push(HitRegion {
                                source: *source,
                                action_id: None,
                                rects: vec![rect],
                                kind: HitKind::Image,
                            });
                            accessibility_ranges.push(AccessibilityRange {
                                source: *source,
                                action_id: None,
                                role: AccessibilityRole::Image,
                                label: alt_text.clone(),
                                rects: vec![rect],
                            });
                            match section.style.writing_mode {
                                WritingMode::HorizontalTb => y += height,
                                WritingMode::VerticalRl => column_offset += width,
                            }
                        }
                        Block::TableRows {
                            cells,
                            rows,
                            columns,
                            source,
                        } => {
                            let advance = self.layout_table(
                                publication,
                                section.id,
                                &mut actions,
                                &body,
                                metrics,
                                viewport,
                                1,
                                (cells, *rows, *columns),
                                0.0,
                                y,
                                column_offset,
                                &mut items,
                                &mut hit_regions,
                                &mut accessibility_ranges,
                                limited.then_some((&mut remaining, more_blocks)),
                            )?;
                            let position = match body.writing_mode {
                                WritingMode::HorizontalTb => &mut y,
                                WritingMode::VerticalRl => &mut column_offset,
                            };
                            if let Some(lines) = page_lines.as_deref_mut() {
                                lines.push(PageLine::atomic(*position, advance, *source))
                            }
                            *position += advance;
                        }
                        Block::Separator { source } => {
                            let slot = area.block(*position, area.length(), metrics.pitch);
                            *position = slot.at;
                            let rect = rule_rect(
                                section.style.writing_mode,
                                viewport,
                                column_offset,
                                y,
                                metrics.pitch,
                            );
                            items.push(DisplayItem::Rule {
                                source: *source,
                                rect,
                            });
                            if let Some(lines) = page_lines.as_deref_mut() {
                                let start = match section.style.writing_mode {
                                    WritingMode::HorizontalTb => y,
                                    WritingMode::VerticalRl => column_offset,
                                };
                                lines.push(PageLine::atomic(start, metrics.pitch, *source));
                            }
                            match section.style.writing_mode {
                                WritingMode::HorizontalTb => y += metrics.pitch,
                                WritingMode::VerticalRl => column_offset += metrics.pitch,
                            }
                        }
                        Block::BlockQuote { blocks, .. } => {
                            for (child, block) in blocks.iter().enumerate() {
                                if limited && remaining == 0 {
                                    break;
                                }
                                if let Block::Paragraph { inlines, .. }
                                | Block::Heading { inlines, .. } = block
                                {
                                    self.layout_inlines(
                                        publication,
                                        section.id,
                                        &mut actions,
                                        &body,
                                        metrics,
                                        viewport,
                                        &area,
                                        inlines,
                                        BLOCKQUOTE_INDENT * scale,
                                        &mut y,
                                        &mut column_offset,
                                        &mut items,
                                        &mut hit_regions,
                                        &mut accessibility_ranges,
                                        limited.then_some((
                                            &mut remaining,
                                            more_blocks || child + 1 < blocks.len(),
                                        )),
                                        page_lines.as_deref_mut().map(|lines| (lines, block)),
                                    )?;
                                }
                            }
                        }
                        Block::List {
                            items: list_items, ..
                        } => {
                            for (item, list_item) in list_items.iter().enumerate() {
                                if limited && remaining == 0 {
                                    break;
                                }
                                let marker_index = items.len();
                                let mut first = None;
                                let mut laid_out_content = false;
                                for (child, block) in list_item.blocks.iter().enumerate() {
                                    if limited && remaining == 0 {
                                        break;
                                    }
                                    if let Block::Paragraph { inlines, .. }
                                    | Block::Heading { inlines, .. } = block
                                    {
                                        laid_out_content = true;
                                        let line = self.layout_inlines(
                                            publication,
                                            section.id,
                                            &mut actions,
                                            &body,
                                            metrics,
                                            viewport,
                                            &area,
                                            inlines,
                                            LIST_CONTENT_INDENT * scale,
                                            &mut y,
                                            &mut column_offset,
                                            &mut items,
                                            &mut hit_regions,
                                            &mut accessibility_ranges,
                                            limited.then_some((
                                                &mut remaining,
                                                more_blocks
                                                    || item + 1 < list_items.len()
                                                    || child + 1 < list_item.blocks.len(),
                                            )),
                                            page_lines.as_deref_mut().map(|lines| (lines, block)),
                                        )?;
                                        first = first.or(line);
                                    }
                                }

                                let vertical =
                                    section.style.writing_mode == WritingMode::VerticalRl;
                                let line = Line {
                                    pitch: metrics.pitch,
                                    inset: metrics.inset,
                                    thick: metrics.body,
                                    indent: LIST_CONTENT_INDENT * scale,
                                };
                                // 記号は、本文の最初の行にそろえる。
                                let slot = first.unwrap_or_else(|| {
                                    area.slot(if vertical { column_offset } else { y }, line)
                                });
                                if first.is_none() {
                                    if vertical {
                                        column_offset = slot.at;
                                    } else {
                                        y = slot.at;
                                    }
                                }
                                let (across, down) = if vertical {
                                    (slot.at, y)
                                } else {
                                    (column_offset, slot.at)
                                };
                                let mut marker_rect = list_marker_rect(
                                    section.style.writing_mode,
                                    viewport,
                                    across + metrics.inset,
                                    down + metrics.inset,
                                    metrics.body,
                                    LIST_MARKER_WIDTH * scale,
                                );
                                if vertical {
                                    marker_rect.origin.y += slot.from;
                                } else {
                                    marker_rect.origin.x += slot.from;
                                }
                                items.insert(
                                    marker_index,
                                    DisplayItem::ListMarker {
                                        source: list_item.source,
                                        marker: UNORDERED_LIST_MARKER.to_string(),
                                        rect: marker_rect,
                                        style: body.clone(),
                                    },
                                );

                                if !laid_out_content {
                                    remaining = remaining.saturating_sub(1);
                                    match section.style.writing_mode {
                                        WritingMode::HorizontalTb => y += metrics.pitch,
                                        WritingMode::VerticalRl => column_offset += metrics.pitch,
                                    }
                                }
                            }
                        }
                        Block::NoteBlock { inlines, .. } => {
                            self.layout_inlines(
                                publication,
                                section.id,
                                &mut actions,
                                &body,
                                metrics,
                                viewport,
                                &area,
                                inlines,
                                0.0,
                                &mut y,
                                &mut column_offset,
                                &mut items,
                                &mut hit_regions,
                                &mut accessibility_ranges,
                                limited.then_some((&mut remaining, more_blocks)),
                                page_lines.as_deref_mut().map(|lines| (lines, block)),
                            )?;
                        }
                    }
                }

                layouts.push(ChunkLayout {
                    chunk_id: chunk.id,
                    section_id: chunk.section_id,
                    source: chunk.source,
                    bounds: chunk_bounds(
                        section.style.writing_mode,
                        viewport,
                        chunk_start_y,
                        y,
                        chunk_start_column_offset,
                        column_offset,
                    ),
                    items,
                    hit_regions,
                    accessibility_ranges,
                });
                section_y = y;
                section_column_offset = column_offset;
            }
        }

        Ok(LayoutResult::new(
            DocumentVersion(1),
            viewport,
            actions.finish(),
            layouts,
        ))
    }

    /// 結合セルでつながった行を組み、行の進む方向に使った長さを返す。
    /// 表の領域は `horizontal_indent` から `viewport` の行末まで。入れ子の表にも使う。
    #[allow(clippy::too_many_arguments)]
    fn layout_table(
        &self,
        publication: &Publication,
        section_id: SectionId,
        actions: &mut ActionTableBuilder,
        style: &ResolvedStyle,
        metrics: LineMetrics,
        viewport: ViewportSpec,
        depth: usize,
        (cells, rows, columns): (&[TableCell], usize, usize),
        horizontal_indent: f32,
        y: f32,
        column_offset: f32,
        items: &mut Vec<DisplayItem>,
        hit_regions: &mut Vec<HitRegion>,
        accessibility_ranges: &mut Vec<AccessibilityRange>,
        mut limit: Option<(&mut usize, bool)>,
    ) -> Result<f32> {
        // 呼び出し側がモデルを直接作った場合も、深すぎる再帰や範囲外の位置、過大な行数を避ける。
        if depth > MAX_TABLE_DEPTH {
            return Err(KumiCoreError::Layout("tables nested too deeply"));
        }
        let fits =
            |start: usize, span: usize, end: usize| span > 0 && start < end && span <= end - start;
        if rows > cells.len()
            || !cells.windows(2).all(|pair| pair[0].row <= pair[1].row)
            || !cells.iter().all(|cell| {
                fits(cell.row, cell.row_span, rows) && fits(cell.column, cell.column_span, columns)
            })
        {
            return Err(KumiCoreError::Layout("invalid table grid"));
        }
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let stride = inline_constraint(style.writing_mode, viewport, horizontal_indent)
            / columns.max(1) as f32;
        if stride < style.font_size {
            return Err(KumiCoreError::InvalidGeometry(
                "table cell narrower than one character",
            ));
        }
        let budget = limit.as_ref().map(|(remaining, _)| **remaining);
        // 結合セルの長さは、最後にまたぐ行の終わりに反映する。先頭の行に足すと、
        // 隣の短いセルとの間に大きな空きができるため。添字は行の境界。
        let mut cell_ends = vec![(0.0_f32, 0_usize); rows + 1];
        let mut offset = 0.0_f32;
        let mut used = 0;
        let mut extent = 0.0_f32;
        let mut index = 0;
        for row in 0..rows {
            offset = offset.max(cell_ends[row].0);
            used = used.max(cell_ends[row].1);
            if budget.is_some_and(|budget| used >= budget) {
                break;
            }
            while let Some(cell) = cells.get(index).filter(|cell| cell.row == row) {
                index += 1;
                let last_in_row = cells.get(index).is_none_or(|next| next.row != row);
                let indent = horizontal_indent + cell.column as f32 * stride;
                let inline_end = indent + cell.column_span as f32 * stride;
                let mut area = viewport;
                if vertical {
                    area.height = inline_end;
                } else {
                    area.width = inline_end;
                }
                let (mut cell_y, mut cell_x) = if vertical {
                    (y, column_offset + offset)
                } else {
                    (y + offset, column_offset)
                };
                // セルは横並びなので、同じ残り行数から始めて最も多く折り返したセルの行数だけ消費する。
                let mut remaining = budget.unwrap_or(0).saturating_sub(used);
                for (child, block) in cell.blocks.iter().enumerate() {
                    if budget.is_some() && remaining == 0 {
                        break;
                    }
                    let more = child + 1 < cell.blocks.len()
                        || (last_in_row
                            && (row + 1 < rows || limit.as_ref().is_some_and(|(_, more)| *more)));
                    let cell_limit = budget.is_some().then_some((&mut remaining, more));
                    match block {
                        Block::Paragraph { inlines, .. } => {
                            self.layout_inlines(
                                publication,
                                section_id,
                                actions,
                                style,
                                metrics,
                                area,
                                &Area::open(inline_constraint(style.writing_mode, area, 0.)),
                                inlines,
                                indent,
                                &mut cell_y,
                                &mut cell_x,
                                items,
                                hit_regions,
                                accessibility_ranges,
                                cell_limit,
                                None,
                            )?;
                        }
                        Block::TableRows {
                            cells,
                            rows,
                            columns,
                            ..
                        } => {
                            let advance = self.layout_table(
                                publication,
                                section_id,
                                actions,
                                style,
                                metrics,
                                area,
                                depth + 1,
                                (cells, *rows, *columns),
                                indent,
                                cell_y,
                                cell_x,
                                items,
                                hit_regions,
                                accessibility_ranges,
                                cell_limit,
                            )?;
                            if vertical {
                                cell_x += advance;
                            } else {
                                cell_y += advance;
                            }
                        }
                        _ => return Err(KumiCoreError::Layout("unsupported block in table cell")),
                    }
                }
                let end = if vertical {
                    cell_x - column_offset
                } else {
                    cell_y - y
                };
                let boundary = &mut cell_ends[row + cell.row_span];
                boundary.0 = boundary.0.max(end);
                boundary.1 = boundary
                    .1
                    .max(budget.unwrap_or(0).saturating_sub(remaining));
                extent = extent.max(end);
            }
            offset += metrics.pitch;
            used += 1;
            extent = extent.max(offset);
        }
        if let Some((remaining, _)) = limit.as_mut() {
            let used = used.max(cell_ends[rows].1);
            **remaining = remaining.saturating_sub(used);
        }
        Ok(extent)
    }

    /// 太さの違う部分は書体が変わるので、分けて測ってからつなぐ。
    fn shape_runs(
        &self,
        text: &str,
        source: SourceRange,
        runs: &[StyleRun],
    ) -> Result<crate::shaping::ShapedRun> {
        let mut shaped: Option<crate::shaping::ShapedRun> = None;
        let mut rest = text;
        for runs in runs.chunk_by(|a, b| a.style.same_font(&b.style)) {
            let (first, last) = (&runs[0], &runs[runs.len() - 1]);
            let count = last.end - first.start;
            let split = rest
                .char_indices()
                .nth(count)
                .map_or(rest.len(), |(at, _)| at);
            let (part, next) = rest.split_at(split);
            rest = next;
            let source = SourceRange::new(source.start + first.start as u32, source.end);
            let run = self.shaper.shape(part, source, &first.style)?;
            if let Some(shaped) = &mut shaped {
                shaped.glyphs.extend(run.glyphs);
                shaped.ascent = shaped.ascent.max(run.ascent);
                shaped.descent = shaped.descent.max(run.descent);
            } else {
                shaped = Some(run);
            }
        }
        let mut shaped = shaped.ok_or(KumiCoreError::Layout("paragraph has no text"))?;
        shaped.text = text.into();
        shaped.source = source;
        Ok(shaped)
    }

    /// 最初の行を置いた場所を返す。
    #[allow(clippy::too_many_arguments)]
    fn layout_inlines(
        &self,
        publication: &Publication,
        section_id: SectionId,
        actions: &mut ActionTableBuilder,
        style: &ResolvedStyle,
        metrics: LineMetrics,
        viewport: ViewportSpec,
        area: &Area,
        inlines: &[Inline],
        horizontal_indent: f32,
        y: &mut f32,
        column_offset: &mut f32,
        items: &mut Vec<DisplayItem>,
        hit_regions: &mut Vec<HitRegion>,
        accessibility_ranges: &mut Vec<AccessibilityRange>,
        limit: Option<(&mut usize, bool)>,
        mut page_lines: Option<(&mut Vec<PageLine>, &Block)>,
    ) -> Result<Option<Slot>> {
        let paragraph =
            flatten_paragraph(inlines, publication, metrics.pitch, section_id, actions)?;
        if paragraph.text.is_empty() {
            return Ok(None);
        }
        let text = paragraph.text.clone();
        let source =
            inline_source(inlines).ok_or(KumiCoreError::Layout("paragraph has no source"))?;
        let runs = paragraph.style_runs(style);
        let mut shaped = self.shape_runs(&text, source, &runs)?;
        paragraph.apply_inline_advances(&mut shaped, |at| style_at(&runs, at).font_size);
        for note in &paragraph.notes {
            if let Some(glyph) = shaped
                .glyphs
                .iter_mut()
                .find(|g| g.cluster == source.start + note.offset as u32)
            {
                let half = note.text.graphemes(true).count().div_ceil(2);
                glyph.advance = (half as f32 * style.font_size * 0.5).min(inline_constraint(
                    style.writing_mode,
                    viewport,
                    horizontal_indent,
                ));
                glyph.advance = glyph.advance.min(area.least());
            }
        }
        let notes = paragraph.notes.iter().map(|n| n.offset..n.offset + 1);
        tighten(
            &mut shaped,
            style,
            paragraph
                .squares(style.writing_mode)
                .chain(paragraph.images())
                .chain(notes),
        );
        // よける場所があるときは、圏点の分だけ広げる行の送りを、段落の中でそろえる。
        // 行の位置が先に決まり、行ごとの長さを改行の前に求められる。
        let around = !area.is_open();
        // 画像は分けられないので、いちばん長い画像が入る場所にだけ行を置く。
        let widest = paragraph.image_lengths().fold(0., f32::max);
        let wide;
        let area = if around && widest > 0. {
            wide = area.widened(widest + (style.text_indent * style.font_size).max(0.));
            &wide
        } else {
            area
        };
        let length = shaped.text.chars().count();
        let whole = paragraph.emphasis_space(0..length, style.writing_mode);
        let sizes = Sizes::new(&runs, style, metrics);
        let most = sizes.growth(&paragraph, 0..length);
        let raised = (whole - metrics.inset).max(0.) + most.0;
        let extra_of = |emphasis: f32, line: Range<usize>| {
            if around {
                return (raised, most.1);
            }
            let (before, after) = sizes.growth(&paragraph, line);
            ((emphasis - metrics.inset).max(0.) + before, after)
        };
        // 読みと圏点は、文字より前の行側に出る。
        let reading = if paragraph.has_ruby() {
            metrics.ruby + metrics.gap
        } else {
            0.
        };
        let body = raised + metrics.inset;
        let side = (metrics.body - style.font_size) * 0.5;
        let above = reading.max(whole);
        let inset = if above > 0. {
            (body - above).max(0.)
        } else {
            body + side
        };
        let mut line_box = Line {
            pitch: metrics.pitch + raised,
            inset,
            thick: body + side + style.font_size - inset,
            indent: horizontal_indent,
        };
        // 大きな文字は、前後の行の側に広がる。
        line_box.pitch += most.1;
        line_box.thick += line_box.inset.min(most.0) + most.1;
        line_box.inset = (line_box.inset - most.0).max(0.);
        if widest > 0. {
            // 行内の画像は、行の送りと同じ高さで描く。
            line_box.inset = line_box.inset.min(raised - most.0);
            line_box.thick = line_box.pitch - line_box.inset;
        }
        let line_box = line_box;
        let mut total = shaped.total_advance();
        let (spacing, lines) = loop {
            let (widths, known) = if around {
                let position = match style.writing_mode {
                    WritingMode::HorizontalTb => *y,
                    WritingMode::VerticalRl => *column_offset,
                };
                area.lengths(position, line_box, total, style.font_size)
            } else {
                let width = inline_constraint(style.writing_mode, viewport, horizontal_indent);
                (vec![width], usize::MAX)
            };
            let spacing = Spacing::new(
                &shaped,
                style,
                widths,
                sizes.of_glyphs(&shaped),
                paragraph.squares(style.writing_mode),
                |offset| paragraph.can_break_at(offset, false),
            );
            let lines = self.line_breaker.break_paragraph(
                &shaped,
                &spacing,
                &LineBreakRules::japanese(style.typography.kinsoku),
                |offset, split_ruby| paragraph.can_break_at(offset, split_ruby),
            );
            if lines.len() <= known {
                break (spacing, lines);
            }
            // 行末の空きが多く、見積もりより行が増えたので、先の行の長さも調べて選び直す。
            total = total * 2. + style.font_size;
        };

        let char_count = shaped.text.chars().count();
        let ordered = shaped
            .glyphs
            .windows(2)
            .all(|pair| pair[0].cluster <= pair[1].cluster);
        let mut count = lines.len();
        let mut truncate = false;
        if let Some((remaining, more)) = limit {
            count = count.min(*remaining);
            *remaining -= count;
            truncate =
                style.typography.ellipsis && *remaining == 0 && (more || count < lines.len());
        }
        let mut first = None;
        for (index, mut line) in lines.into_iter().take(count).enumerate() {
            let mut reserved = 0.;
            if truncate && index + 1 == count {
                let available = spacing.width(index);
                reserved = self
                    .shaper
                    .shape("…", SourceRange::new(0, 1), style)?
                    .total_advance()
                    .min(available);
                // 行末から字形を削る際も、結合文字や縦中横の途中には省略記号を入れない。
                let mut used = reserved;
                let boundaries: std::collections::HashSet<_> = text
                    .graphemes(true)
                    .scan(0usize, |n, g| {
                        *n += g.chars().count();
                        Some(*n)
                    })
                    .collect();
                let mut end = line.glyph_start;
                for i in line.glyph_start..line.glyph_end {
                    used += shaped.glyphs[i].advance + spacing.step(index, line.glyph_start, i).0;
                    if used > available {
                        break;
                    }
                    let next = i + 1;
                    let (_, offset) = char_range_for_glyph_range(&shaped, char_count, i, next);
                    if next == shaped.glyphs.len()
                        || (shaped.glyphs[next].cluster != shaped.glyphs[i].cluster
                            && paragraph.can_break_at(offset, true)
                            && boundaries.contains(&offset))
                    {
                        end = next;
                    }
                }
                line.glyph_end = end;
                line.advance = shaped.glyphs[line.glyph_start..end]
                    .iter()
                    .map(|g| g.advance)
                    .sum();
            }
            let LineEdges {
                shift,
                head,
                tail,
                adjusted,
            } = spacing.fit_reserved(&mut shaped, index, &mut line, reserved);
            let (line_text_start, line_text_end) =
                char_range_for_glyph_range(&shaped, char_count, line.glyph_start, line.glyph_end);
            // 改行はクラスタ境界なので、順序が保たれていれば他の行の字形は送りに影響しない。
            // ホストが字形を並べ替えた場合だけ、従来どおり段落全体で文字範囲を照合する。
            let glyphs = LineGlyphs {
                source: shaped.source,
                natural: spacing
                    .natural
                    .get(line.glyph_start..line.glyph_end)
                    .filter(|_| adjusted),
                head,
                tail,
                glyphs: if ordered {
                    &shaped.glyphs[line.glyph_start..line.glyph_end]
                } else {
                    &shaped.glyphs
                },
            };
            let emphasis =
                paragraph.emphasis_space(line_text_start..line_text_end, style.writing_mode);
            let (extra, below) = extra_of(emphasis, line_text_start..line_text_end);
            let position = match style.writing_mode {
                WritingMode::HorizontalTb => &mut *y,
                WritingMode::VerticalRl => &mut *column_offset,
            };
            let slot = area.slot(*position, line_box);
            first = first.or(Some(slot));
            *position = slot.at;
            let start = slot.from + horizontal_indent;
            // 文字の描画枠を小さくしてもリンクの操作範囲や行内画像には行全体を使う。
            let grown = sizes.growth(&paragraph, line_text_start..line_text_end);
            let mut cell = line_rect(
                style.writing_mode,
                viewport,
                *column_offset + extra,
                *y + extra,
                line.advance,
                metrics.pitch,
                start,
            );
            let mut rect = line_rect(
                style.writing_mode,
                viewport,
                *column_offset + extra + metrics.inset,
                *y + extra + metrics.inset,
                line.advance,
                metrics.body,
                start,
            );
            for r in [&mut cell, &mut rect] {
                match style.writing_mode {
                    WritingMode::HorizontalTb => r.origin.x += shift,
                    WritingMode::VerticalRl => r.origin.y += shift,
                }
            }
            // 大きな文字の全体に触れられるよう、広げた分も操作の範囲に含める。
            let mut reach = cell;
            match style.writing_mode {
                WritingMode::HorizontalTb => reach.origin.y -= grown.0,
                WritingMode::VerticalRl => reach.origin.x -= grown.1,
            }
            let reach_pitch = metrics.pitch + grown.0 + grown.1;
            for segment in paragraph.text_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                rect,
                style.writing_mode,
                metrics.body,
            ) {
                let own = style_at(&runs, segment.start);
                let rect = sizes.place(segment.rect, own);
                items.push(DisplayItem::TextRun {
                    source: segment.source,
                    text: segment.text,
                    rect,
                    baseline: segment.rect.origin.y + style.font_size * 0.8,
                    style: own.clone(),
                });
            }
            if reserved > 0. {
                let mut mark = rect;
                match style.writing_mode {
                    WritingMode::HorizontalTb => {
                        mark.origin.x += line.advance;
                        mark.size.width = reserved;
                    }
                    WritingMode::VerticalRl => {
                        mark.origin.y += line.advance;
                        mark.size.height = reserved;
                    }
                }
                let at = paragraph
                    .char_sources
                    .get(line_text_end)
                    .map_or(source.end, |s| s.start);
                items.push(DisplayItem::TextRun {
                    source: SourceRange::new(at, at),
                    text: "…".into(),
                    rect: mark,
                    baseline: mark.origin.y + style.font_size * 0.8,
                    style: style.clone(),
                });
            }
            for segment in paragraph.accessibility_text_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                reach,
                style.writing_mode,
                reach_pitch,
            ) {
                hit_regions.push(HitRegion {
                    source: segment.source,
                    action_id: None,
                    rects: vec![segment.rect],
                    kind: HitKind::Text,
                });
            }
            for segment in paragraph.accessibility_text_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                reach,
                style.writing_mode,
                reach_pitch,
            ) {
                accessibility_ranges.push(AccessibilityRange {
                    source: segment.source,
                    action_id: None,
                    role: AccessibilityRole::Text,
                    label: Some(segment.text),
                    rects: vec![segment.rect],
                });
            }

            for segment in paragraph.ruby_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                rect,
                style.writing_mode,
                metrics,
            ) {
                let own = style_at(&runs, segment.text_start);
                items.push(DisplayItem::RubyText {
                    source: segment.source,
                    base_rect: sizes.place(segment.base_rect, own),
                    ruby_text: segment.ruby_text,
                    ruby_rect: sizes.place_ruby(segment.ruby_rect, own),
                    style: own.clone(),
                });
            }

            for note in &paragraph.notes {
                if !(line_text_start..line_text_end).contains(&note.offset) {
                    continue;
                }
                let before = advance_for_char_range(&glyphs, line_text_start, note.offset);
                let length = span_advance(&glyphs, note.offset, note.offset + 1);
                let area =
                    inline_segment_rect(rect, style.writing_mode, before, length, metrics.body);
                items.extend(note.runs(style, area));
                if !paragraph.text_range_is_linked(note.offset, 1) {
                    hit_regions.push(HitRegion {
                        source: note.source,
                        action_id: None,
                        kind: HitKind::Text,
                        rects: vec![area],
                    });
                    accessibility_ranges.push(AccessibilityRange {
                        source: note.source,
                        action_id: None,
                        role: AccessibilityRole::Text,
                        label: Some(note.text.clone()),
                        rects: vec![area],
                    });
                }
            }
            for segment in paragraph.tate_chu_yoko_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                rect,
                style.writing_mode,
                metrics.body,
            ) {
                let accessibility_label = segment.text.clone();
                let own = style_at(&runs, segment.text_start);
                let rect = sizes.place(segment.rect, own);
                items.push(DisplayItem::TateChuYoko {
                    source: segment.source,
                    text: segment.text,
                    rect,
                    style: own.clone(),
                });
                if !paragraph.text_range_is_linked(segment.text_start, segment.text_len) {
                    accessibility_ranges.push(AccessibilityRange {
                        source: segment.source,
                        action_id: None,
                        role: AccessibilityRole::Text,
                        label: Some(accessibility_label),
                        rects: vec![rect],
                    });
                }
            }

            for segment in paragraph.link_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                reach,
                style.writing_mode,
                reach_pitch,
            ) {
                hit_regions.push(HitRegion {
                    source: segment.source,
                    action_id: Some(segment.action_id),
                    rects: vec![segment.rect],
                    kind: HitKind::Link,
                });
                accessibility_ranges.push(AccessibilityRange {
                    source: segment.source,
                    action_id: Some(segment.action_id),
                    role: AccessibilityRole::Link,
                    label: Some(segment.text),
                    rects: vec![segment.rect],
                });
            }

            for mut segment in paragraph.note_ref_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                rect,
                style.writing_mode,
                metrics.body,
            ) {
                let own = style_at(&runs, segment.text_start);
                segment.rect = sizes.place(segment.rect, own);
                items.push(DisplayItem::NoteRef {
                    source: segment.source,
                    note_id: segment.note_id.clone(),
                    marker: segment.marker.clone(),
                    rect: segment.rect,
                    style: own.clone(),
                });
                hit_regions.push(HitRegion {
                    source: segment.source,
                    action_id: segment.action_id,
                    rects: vec![segment.rect],
                    kind: if segment.action_id.is_some() {
                        HitKind::Note
                    } else {
                        HitKind::Text
                    },
                });
                accessibility_ranges.push(AccessibilityRange {
                    source: segment.source,
                    action_id: segment.action_id,
                    role: if segment.action_id.is_some() {
                        AccessibilityRole::Note
                    } else {
                        AccessibilityRole::Text
                    },
                    label: Some(segment.marker),
                    rects: vec![segment.rect],
                });
            }

            for segment in paragraph.image_segments_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                cell,
                style.writing_mode,
                metrics.pitch,
            ) {
                items.push(DisplayItem::Image {
                    source: segment.source,
                    asset_id: segment.asset_id,
                    rect: segment.rect,
                    intrinsic_size: segment.intrinsic_size,
                });
                if let Some(owner) = segment.owner {
                    debug_assert_eq!(owner.section_id, section_id);
                    hit_regions.push(HitRegion {
                        source: owner.source,
                        action_id: Some(owner.action_id),
                        rects: vec![segment.rect],
                        kind: HitKind::Link,
                    });
                    accessibility_ranges.push(AccessibilityRange {
                        source: owner.source,
                        action_id: Some(owner.action_id),
                        role: AccessibilityRole::Link,
                        label: Some(linked_image_label(
                            segment.alt_text.as_deref(),
                            &owner.label_fallback,
                        )),
                        rects: vec![segment.rect],
                    });
                } else {
                    hit_regions.push(HitRegion {
                        source: segment.source,
                        action_id: None,
                        rects: vec![segment.rect],
                        kind: HitKind::Image,
                    });
                    accessibility_ranges.push(AccessibilityRange {
                        source: segment.source,
                        action_id: None,
                        role: AccessibilityRole::Image,
                        label: segment.alt_text,
                        rects: vec![segment.rect],
                    });
                }
            }
            items.extend(paragraph.emphasis_decorations_for_line(
                line_text_start,
                line_text_end,
                &glyphs,
                rect,
                style.writing_mode,
                &sizes,
            ));

            let advance = metrics.pitch + extra + below;
            // 表示命令はルビやリンクで一行が複数の矩形に分かれるため、改行位置をここで記録する。
            if let Some((lines, block)) = page_lines.as_mut() {
                if line_text_start > line_text_end
                    || (line_text_start == line_text_end && reserved == 0.)
                    || line_text_end > paragraph.char_sources.len()
                {
                    return Err(KumiCoreError::Layout("invalid glyph range for pagination"));
                }
                lines.push(PageLine {
                    start: match style.writing_mode {
                        WritingMode::HorizontalTb => *y,
                        WritingMode::VerticalRl => *column_offset,
                    },
                    advance,
                    source: if line_text_start == line_text_end {
                        paragraph
                            .char_sources
                            .get(line_text_start)
                            .copied()
                            .unwrap_or(source)
                    } else {
                        paragraph.source_for_text_range(line_text_start, line_text_end)
                    },
                    block: block.source(),
                    heading: matches!(block, Block::Heading { .. }),
                    footnote: matches!(block, Block::NoteBlock { .. }),
                    break_before: false,
                });
            }
            match style.writing_mode {
                WritingMode::HorizontalTb => *y += advance,
                WritingMode::VerticalRl => *column_offset += advance,
            }
        }

        Ok(first)
    }
}

#[derive(Clone, Copy)]
struct LineMetrics {
    pitch: f32,
    inset: f32,
    body: f32,
    ruby: f32,
    gap: f32,
    overhang: f32,
}

impl LineMetrics {
    fn new(style: &ResolvedStyle, has_ruby: bool) -> Self {
        if !has_ruby {
            return Self {
                pitch: style.line_height,
                inset: 0.0,
                body: style.line_height,
                ruby: 0.0,
                gap: 0.,
                overhang: 0.,
            };
        }
        // ルビが途中で現れても行や列を動かさないよう、章全体で同じ送りを使う。
        // 読みを親文字の字面に寄せ、前の行側に最低 1/16 em の空きを残す。
        let body = style.font_size;
        let gap = body * style.typography.ruby_gap;
        let ruby = body * style.typography.ruby_scale.unwrap_or(7. / 16.);
        let inset_min = ruby + gap + body / 16.;
        let pitch = style.line_height.max(body + inset_min);
        let inset = inset_min + (pitch - body - inset_min) * 0.5;
        Self {
            pitch,
            inset,
            body,
            ruby,
            gap,
            overhang: style.typography.ruby_overhang,
        }
    }
}

/// `table_depth` は `blocks` を囲む表の数。上限を超えた表は組版でエラーになるため、
/// その検査より先にスタックを使い切らないよう、ここでも中を調べない。
fn blocks_have_ruby(blocks: &[Block], table_depth: usize) -> bool {
    fn has_ruby(inline: &Inline) -> bool {
        match inline {
            Inline::Ruby { .. } => true,
            Inline::Span { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Link { inlines, .. }
            | Inline::Emphasis { inlines, .. } => inlines.iter().any(has_ruby),
            _ => false,
        }
    }
    blocks.iter().any(|block| match block {
        Block::Paragraph { inlines, .. }
        | Block::Heading { inlines, .. }
        | Block::NoteBlock { inlines, .. } => inlines.iter().any(has_ruby),
        Block::TableRows { cells, .. } => {
            table_depth < MAX_TABLE_DEPTH
                && cells
                    .iter()
                    .any(|cell| blocks_have_ruby(&cell.blocks, table_depth + 1))
        }
        Block::BlockQuote { blocks, .. } => blocks_have_ruby(blocks, table_depth),
        Block::List { items, .. } => items
            .iter()
            .any(|item| blocks_have_ruby(&item.blocks, table_depth)),
        _ => false,
    })
}

fn inline_constraint(
    writing_mode: WritingMode,
    viewport: ViewportSpec,
    horizontal_indent: f32,
) -> f32 {
    match writing_mode {
        WritingMode::HorizontalTb => (viewport.width - horizontal_indent).max(0.0),
        WritingMode::VerticalRl => (viewport.height - horizontal_indent).max(0.),
    }
}

fn line_rect(
    writing_mode: WritingMode,
    viewport: ViewportSpec,
    column_offset: f32,
    y: f32,
    advance: f32,
    line_height: f32,
    horizontal_indent: f32,
) -> Rect {
    match writing_mode {
        WritingMode::HorizontalTb => Rect::new(horizontal_indent, y, advance, line_height),
        WritingMode::VerticalRl => Rect::new(
            viewport.width - column_offset - line_height,
            horizontal_indent,
            line_height,
            advance,
        ),
    }
}

fn chunk_bounds(
    writing_mode: WritingMode,
    viewport: ViewportSpec,
    chunk_start_y: f32,
    y: f32,
    chunk_start_column_offset: f32,
    column_offset: f32,
) -> Rect {
    match writing_mode {
        WritingMode::HorizontalTb => {
            Rect::new(0.0, chunk_start_y, viewport.width, y - chunk_start_y)
        }
        WritingMode::VerticalRl => Rect::new(
            viewport.width - column_offset,
            0.0,
            column_offset - chunk_start_column_offset,
            viewport.height,
        ),
    }
}

fn stack_tables(publication: &Publication) -> Publication {
    let mut stacked = publication.clone();
    // 許可していないセクションの表まで崩さない。
    for section in stacked
        .sections
        .iter_mut()
        .filter(|section| section.style.typography.stack_tables)
    {
        section.blocks = stacked_blocks(std::mem::take(&mut section.blocks));
    }
    stacked
}

/// セルは原文の順に並んでいるので、結合や入れ子を解くだけで読む順序は変わらない。
fn stacked_blocks(blocks: Vec<Block>) -> Vec<Block> {
    blocks
        .into_iter()
        .flat_map(|block| match block {
            Block::TableRows { cells, .. } => cells
                .into_iter()
                .flat_map(|cell| stacked_blocks(cell.blocks))
                .collect(),
            block => vec![block],
        })
        .collect()
}

fn rule_rect(
    writing_mode: WritingMode,
    viewport: ViewportSpec,
    column_offset: f32,
    y: f32,
    line_height: f32,
) -> Rect {
    match writing_mode {
        WritingMode::HorizontalTb => Rect::new(0.0, y + line_height / 2.0, viewport.width, 1.0),
        WritingMode::VerticalRl => Rect::new(
            viewport.width - column_offset - line_height * 0.5,
            0.0,
            1.0,
            viewport.height,
        ),
    }
}

fn list_marker_rect(
    writing_mode: WritingMode,
    viewport: ViewportSpec,
    column_offset: f32,
    y: f32,
    line_height: f32,
    advance: f32,
) -> Rect {
    match writing_mode {
        WritingMode::HorizontalTb => Rect::new(0.0, y, advance, line_height),
        WritingMode::VerticalRl => Rect::new(
            viewport.width - column_offset - line_height,
            0.0,
            line_height,
            advance,
        ),
    }
}

#[derive(Debug)]
struct SplitNote {
    offset: usize,
    source: SourceRange,
    text: String,
}

impl SplitNote {
    fn runs(&self, style: &ResolvedStyle, area: Rect) -> Vec<DisplayItem> {
        let chars: Vec<_> = self.text.graphemes(true).collect();
        let half = chars.len().div_ceil(2);
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let extent = if vertical {
            area.size.height
        } else {
            area.size.width
        };
        let mut small = style.clone();
        small.font_size = (style.font_size * 0.5).min(extent / half as f32);
        small.line_height = small.font_size;
        let pitch = small.line_height;
        chars
            .chunks(half)
            .enumerate()
            .map(|(i, part)| {
                let width = part.len() as f32 * pitch;
                let rect = if vertical {
                    Rect::new(
                        area.origin.x + area.size.width * 0.5 - i as f32 * pitch,
                        area.origin.y,
                        pitch,
                        width,
                    )
                } else {
                    Rect::new(
                        area.origin.x,
                        area.origin.y + area.size.height * 0.5 + (i as f32 - 1.) * pitch,
                        width,
                        pitch,
                    )
                };
                DisplayItem::TextRun {
                    source: self.source,
                    text: part.concat(),
                    rect,
                    baseline: rect.origin.y + pitch * 0.8,
                    style: small.clone(),
                }
            })
            .collect()
    }
}

#[derive(Debug)]
struct FlattenedParagraph {
    text: String,
    char_sources: Vec<SourceRange>,
    segments: Vec<InlineSegment>,
    notes: Vec<SplitNote>,
    /// 書式を変える範囲。内側の指定を後に置く。
    styles: Vec<(Range<usize>, InlineStyle)>,
}

/// 同じ書式が続く、文字の範囲。
struct StyleRun {
    start: usize,
    end: usize,
    style: ResolvedStyle,
}

fn style_at(runs: &[StyleRun], offset: usize) -> &ResolvedStyle {
    let index = runs.partition_point(|run| run.end <= offset);
    &runs[index.min(runs.len() - 1)].style
}

/// 行の中に、段落と大きさの違う文字を置くための寸法。横書きでは文字の下の線を、縦書きでは中央をそろえる。
struct Sizes<'a> {
    runs: &'a [StyleRun],
    base: &'a ResolvedStyle,
    /// 文字の大きさに対する、読みの長さと、親文字との間。
    ruby: (f32, f32),
    mixed: bool,
}

/// 全角の枠の上端から、文字の下の線までの距離。
const ASCENT: f32 = 0.88;

impl<'a> Sizes<'a> {
    fn new(runs: &'a [StyleRun], base: &'a ResolvedStyle, metrics: LineMetrics) -> Self {
        Self {
            runs,
            base,
            ruby: (metrics.ruby / base.font_size, metrics.gap / base.font_size),
            mixed: runs.iter().any(|run| run.style.font_size != base.font_size),
        }
    }

    fn difference(&self, style: &ResolvedStyle) -> f32 {
        style.font_size - self.base.font_size
    }

    /// 大きな文字が、段落の文字の端より前の行の側へ出る長さ。
    fn above(&self, difference: f32) -> f32 {
        match self.base.writing_mode {
            WritingMode::HorizontalTb => difference * ASCENT,
            WritingMode::VerticalRl => difference * 0.5,
        }
    }

    /// 行に含まれる範囲。
    fn within(&self, line: &Range<usize>) -> &'a [StyleRun] {
        let runs = self.runs;
        let from = runs.partition_point(|run| run.end <= line.start);
        let to = runs.partition_point(|run| run.start < line.end);
        &runs[from..to.max(from)]
    }

    /// 大きな文字がある行の、前後に足す長さ。
    fn growth(&self, paragraph: &FlattenedParagraph, line: Range<usize>) -> (f32, f32) {
        let (mut before, mut after) = (0_f32, 0_f32);
        if !self.mixed {
            return (before, after);
        }
        for run in self.within(&line) {
            let difference = self.difference(&run.style);
            let range = run.start.max(line.start)..run.end.min(line.end);
            if difference <= 0. || range.is_empty() {
                continue;
            }
            let above = self.above(difference);
            after = after.max(difference - above);
            let read = paragraph.segments.iter().any(|segment| {
                matches!(segment, InlineSegment::Ruby { text_start, text_len, .. }
                    if *text_start < range.end && range.start < text_start + text_len)
            });
            let reading = if read { self.ruby.0 + self.ruby.1 } else { 0. };
            before = before.max(above + difference * reading);
        }
        (before, after)
    }

    fn of_glyphs(&self, shaped: &crate::shaping::ShapedRun) -> Vec<f32> {
        if !self.mixed {
            return vec![];
        }
        let glyphs = shaped.glyphs.iter();
        glyphs
            .map(|glyph| {
                let at = glyph.cluster.saturating_sub(shaped.source.start) as usize;
                style_at(self.runs, at).font_size
            })
            .collect()
    }

    fn place(&self, mut rect: Rect, style: &ResolvedStyle) -> Rect {
        let difference = self.difference(style);
        let above = self.above(difference);
        match self.base.writing_mode {
            WritingMode::HorizontalTb => {
                rect.origin.y -= above;
                rect.size.height += difference;
            }
            WritingMode::VerticalRl => {
                rect.origin.x -= difference - above;
                rect.size.width += difference;
            }
        }
        rect
    }

    /// 読みを、親文字の大きさに合わせて、その端に寄せる。
    fn place_ruby(&self, mut rect: Rect, style: &ResolvedStyle) -> Rect {
        let difference = self.difference(style);
        if difference == 0. {
            return rect;
        }
        let (size, gap) = (difference * self.ruby.0, difference * self.ruby.1);
        let above = self.above(difference);
        match self.base.writing_mode {
            WritingMode::HorizontalTb => {
                rect.origin.y -= above + gap + size;
                rect.size.height += size;
            }
            WritingMode::VerticalRl => {
                rect.origin.x += above + gap;
                rect.size.width += size;
            }
        }
        rect
    }
}

impl FlattenedParagraph {
    /// 段落全体を、書式の変わる位置で分ける。
    fn style_runs(&self, style: &ResolvedStyle) -> Vec<StyleRun> {
        let mut edges = vec![0, self.char_sources.len()];
        edges.extend(
            self.styles
                .iter()
                .flat_map(|(range, ..)| [range.start, range.end]),
        );
        edges.sort_unstable();
        edges.dedup();
        // 範囲は入れ子にしかならないので、始まりの順に積み、終わったものから外す。
        let mut next = self.styles.iter().peekable();
        let mut open: Vec<(usize, ResolvedStyle)> = vec![(usize::MAX, style.clone())];
        edges
            .windows(2)
            .map(|edge| {
                while open.last().is_some_and(|(end, _)| *end <= edge[0]) {
                    open.pop();
                }
                while let Some((range, own)) = next.next_if(|(range, ..)| range.start <= edge[0]) {
                    let mut inner = open.last().map_or(style, |(_, style)| style).clone();
                    inner.font_weight = own.font_weight.unwrap_or(inner.font_weight);
                    inner.color_rgba = own.color_rgba.unwrap_or(inner.color_rgba);
                    // 入れ子の倍率を掛け合わせても、行からあふれるほど大きくしない。
                    let scale = own.font_scale.unwrap_or(1.);
                    inner.font_size = (inner.font_size * scale)
                        .clamp(style.font_size * 0.25, style.font_size * 4.);
                    if let Some(family) = &own.font_family {
                        inner.font_family.clone_from(family);
                    }
                    open.push((range.end, inner));
                }
                StyleRun {
                    start: edge[0],
                    end: edge[1],
                    style: open.last().map_or(style, |(_, style)| style).clone(),
                }
            })
            .collect()
    }

    fn can_break_at(&self, offset: usize, split_ruby: bool) -> bool {
        !self.segments.iter().any(|segment| match segment {
            InlineSegment::Ruby {
                text_start,
                text_len,
                ruby_text,
                boundaries,
                ..
            } if *text_start < offset && offset < *text_start + *text_len => {
                if !split_ruby {
                    return true;
                }
                // 通常の行では対応表を作らず、分割が必要な語だけ次の行でも使い回す。
                let map = boundaries.get_or_init(|| {
                    let base: String = self
                        .text
                        .chars()
                        .skip(*text_start)
                        .take(*text_len)
                        .collect();
                    ruby_boundaries(&base, ruby_text)
                });
                map[offset - text_start].is_none()
            }
            InlineSegment::TateChuYoko {
                text_start,
                text_len,
                ..
            } => *text_start < offset && offset < *text_start + *text_len,
            _ => false,
        })
    }

    /// 縦書きで全角一字の枠に収める縦中横の範囲。
    fn squares(&self, mode: WritingMode) -> impl Iterator<Item = Range<usize>> + '_ {
        self.segments
            .iter()
            .filter_map(move |segment| match segment {
                InlineSegment::TateChuYoko {
                    text_start,
                    text_len,
                    ..
                } if mode == WritingMode::VerticalRl => Some(*text_start..text_start + text_len),
                _ => None,
            })
    }

    fn emphasis_space(&self, line: Range<usize>, mode: WritingMode) -> f32 {
        if mode == WritingMode::HorizontalTb
            && self.segments.iter().any(|segment| {
                matches!(segment, InlineSegment::Emphasis { text_start, text_len, .. }
                if *text_start < line.end && line.start < text_start + text_len)
            })
        {
            4.0
        } else {
            0.0
        }
    }

    fn has_ruby(&self) -> bool {
        let ruby = |segment: &InlineSegment| matches!(segment, InlineSegment::Ruby { .. });
        self.segments.iter().any(ruby)
    }

    fn images(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        self.segments.iter().filter_map(|segment| match segment {
            InlineSegment::Image { text_start, .. } => Some(*text_start..text_start + 1),
            _ => None,
        })
    }

    fn image_lengths(&self) -> impl Iterator<Item = f32> + '_ {
        self.segments.iter().filter_map(|segment| match segment {
            InlineSegment::Image { size, .. } => Some(size.width),
            _ => None,
        })
    }

    fn apply_inline_advances(
        &self,
        shaped: &mut crate::shaping::ShapedRun,
        font_size: impl Fn(usize) -> f32,
    ) {
        for segment in &self.segments {
            match segment {
                InlineSegment::Image {
                    text_start, size, ..
                } => {
                    if let Some(glyph) = shaped.glyphs.iter_mut().find(|glyph| {
                        glyph.cluster.saturating_sub(shaped.source.start) as usize == *text_start
                    }) {
                        glyph.advance = size.width;
                    }
                }
                InlineSegment::TateChuYoko {
                    text_start,
                    text_len,
                    ..
                } if shaped.writing_mode == WritingMode::VerticalRl => {
                    let mut glyphs = shaped.glyphs.iter_mut().filter(|glyph| {
                        let char_index = glyph.cluster.saturating_sub(shaped.source.start) as usize;
                        *text_start <= char_index && char_index < text_start + text_len
                    });
                    // 半角数字の最初の字幅では前後の漢字に接触するため、一組に全角一字を割り当てる。
                    if let Some(first) = glyphs.next() {
                        first.advance = font_size(*text_start);
                    }
                    for glyph in glyphs {
                        glyph.advance = 0.0;
                    }
                }
                InlineSegment::TateChuYoko { .. }
                | InlineSegment::Ruby { .. }
                | InlineSegment::Link { .. }
                | InlineSegment::Emphasis { .. }
                | InlineSegment::NoteRef { .. } => {}
            }
        }
    }

    fn text_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<TextLineSegment> {
        self.text_segments_for_line_excluding_semantics(
            line_text_start,
            line_text_end,
            shaped,
            line_rect,
            writing_mode,
            line_height,
            false,
        )
    }

    fn accessibility_text_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<TextLineSegment> {
        self.text_segments_for_line_excluding_semantics(
            line_text_start,
            line_text_end,
            shaped,
            line_rect,
            writing_mode,
            line_height,
            true,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn text_segments_for_line_excluding_semantics(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
        exclude_links: bool,
    ) -> Vec<TextLineSegment> {
        let mut atomic_ranges: Vec<_> = self
            .notes
            .iter()
            .filter(|n| (line_text_start..line_text_end).contains(&n.offset))
            .map(|n| (n.offset, n.offset + 1))
            .collect();
        for segment in &self.segments {
            match segment {
                InlineSegment::Image { text_start, .. }
                    if line_text_start <= *text_start && *text_start < line_text_end =>
                {
                    atomic_ranges.push((*text_start, text_start + 1));
                }
                InlineSegment::TateChuYoko {
                    text_start,
                    text_len,
                    ..
                }
                | InlineSegment::NoteRef {
                    text_start,
                    text_len,
                    ..
                } if line_text_start <= *text_start && text_start + text_len <= line_text_end => {
                    atomic_ranges.push((*text_start, text_start + text_len));
                }
                InlineSegment::Link { text_ranges, .. } if exclude_links => {
                    atomic_ranges.extend(text_ranges.iter().filter_map(|range| {
                        intersect_text_ranges(
                            line_text_start,
                            line_text_end,
                            range.start,
                            range.end,
                        )
                    }));
                }
                _ => {}
            }
        }
        atomic_ranges.sort_unstable_by_key(|range| range.0);

        let mut text_ranges = Vec::new();
        let mut cursor = line_text_start;
        for (start, end) in atomic_ranges {
            if cursor < start {
                text_ranges.push((cursor, start));
            }
            cursor = cursor.max(end);
        }
        if cursor < line_text_end {
            text_ranges.push((cursor, line_text_end));
        }

        if !exclude_links && !self.styles.is_empty() {
            let mut edges: Vec<_> = self
                .styles
                .iter()
                .flat_map(|(range, ..)| [range.start, range.end])
                .collect();
            edges.sort_unstable();
            edges.dedup();
            text_ranges = text_ranges
                .into_iter()
                .flat_map(|(start, end)| {
                    let inside = edges.partition_point(|edge| *edge <= start)
                        ..edges.partition_point(|edge| *edge < end);
                    let points: Vec<_> = std::iter::once(start)
                        .chain(edges[inside].iter().copied())
                        .chain(std::iter::once(end))
                        .collect();
                    points
                        .windows(2)
                        .map(|pair| (pair[0], pair[1]))
                        .collect::<Vec<_>>()
                })
                .collect();
        }

        // UIKit / Canvas は一つの文字列内で Rust が決めた字間を再現できない。
        // 送りが変化した境界だけで描画を分け、読み上げやリンクは元のまとまりを保つ。
        if !exclude_links {
            if let Some(natural) = shaped.natural {
                let mut spans = Vec::new();
                let mut cursor = 0.;
                let mut begin = line_text_start;
                // 詰めた字は、もとの枠のまま前へずらして置く。除いた空きは隣の字の枠と重なる。
                let lead = |i: usize| shaped.glyphs.get(i).map_or(0., |g| g.trim_start);
                let tight = |i: usize| {
                    shaped
                        .glyphs
                        .get(i)
                        .is_some_and(|g| g.trim_start != 0. || g.trim_end != 0.)
                };
                let mut pen = -shaped.head - lead(0);
                let mut extent = 0.;
                let mut ranges = text_ranges.into_iter().peekable();
                let mut chars = self.text.chars().skip(line_text_start);
                let mut consumed = line_text_start;
                for (i, g) in shaped.glyphs.iter().enumerate() {
                    let at = g.cluster.saturating_sub(shaped.source.start) as usize;
                    let next = shaped.glyphs.get(i + 1).map_or(line_text_end, |n| {
                        n.cluster.saturating_sub(shaped.source.start) as usize
                    });
                    if let Some(&(start, end)) = ranges.peek() {
                        if at >= start && at < end {
                            if at == start && (i == 0 || shaped.glyphs[i - 1].cluster != g.cluster)
                            {
                                begin = start;
                                pen = if i == 0 { -shaped.head } else { cursor } - lead(i);
                            }
                            extent += natural[i] + g.trim_start + g.trim_end;
                            if next > at
                                && (next >= end
                                    || natural[i] != g.advance
                                    || tight(i)
                                    || tight(i + 1))
                            {
                                let stop = next.min(end);
                                if begin > consumed {
                                    chars.by_ref().take(begin - consumed).for_each(drop);
                                }
                                let text = chars.by_ref().take(stop - begin).collect();
                                consumed = stop;
                                spans.push(TextLineSegment {
                                    start: begin,
                                    source: self.source_for_text_range(begin, stop),
                                    text,
                                    rect: inline_segment_rect(
                                        line_rect,
                                        writing_mode,
                                        pen,
                                        extent,
                                        line_height,
                                    ),
                                });
                                begin = stop;
                                pen = cursor + g.advance - lead(i + 1);
                                extent = 0.;
                                if stop == end {
                                    ranges.next();
                                }
                            }
                        }
                    }
                    cursor += g.advance;
                }
                return spans;
            }
        }
        text_ranges
            .into_iter()
            .map(|(start, end)| {
                let advance_before = advance_for_char_range(shaped, line_text_start, start);
                let advance = span_advance(shaped, start, end);
                TextLineSegment {
                    start,
                    source: self.source_for_text_range(start, end),
                    text: self.text.chars().skip(start).take(end - start).collect(),
                    rect: inline_segment_rect(
                        line_rect,
                        writing_mode,
                        advance_before,
                        advance,
                        line_height,
                    ),
                }
            })
            .collect()
    }

    fn source_for_text_range(&self, start: usize, end: usize) -> SourceRange {
        self.char_sources[start..end]
            .iter()
            .copied()
            .reduce(SourceRange::join)
            .expect("text segment ranges are non-empty")
    }

    fn ruby_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        metrics: LineMetrics,
    ) -> Vec<RubyLineSegment> {
        let mut runs: Vec<_> = self
            .segments
            .iter()
            .filter_map(|segment| match segment {
                InlineSegment::Ruby {
                    source,
                    text_start,
                    text_len,
                    ruby_text,
                    boundaries,
                } => {
                    let (start, end) = intersect_text_ranges(
                        line_text_start,
                        line_text_end,
                        *text_start,
                        text_start + text_len,
                    )?;
                    let (source, reading) = if start == *text_start && end == text_start + text_len
                    {
                        (*source, ruby_text.as_str())
                    } else {
                        let map = boundaries.get()?;
                        let from = map[start - text_start]?;
                        let to = map[end - text_start]?;
                        // 読みが行数より短いときに、同じ読みを繰り返し描くのを防ぐ。
                        if from == to {
                            return None;
                        }
                        (self.source_for_text_range(start, end), &ruby_text[from..to])
                    };
                    let advance_before = advance_for_char_range(shaped, line_text_start, start);
                    let base_advance = span_advance(shaped, start, end);
                    let base_rect = inline_segment_rect(
                        line_rect,
                        writing_mode,
                        advance_before,
                        base_advance,
                        metrics.body,
                    );
                    let ruby_rect = match writing_mode {
                        WritingMode::HorizontalTb => Rect::new(
                            base_rect.origin.x,
                            base_rect.origin.y - metrics.ruby - metrics.gap,
                            base_advance,
                            metrics.ruby,
                        ),
                        WritingMode::VerticalRl => Rect::new(
                            base_rect.right() + metrics.gap,
                            base_rect.origin.y,
                            metrics.ruby,
                            base_advance,
                        ),
                    };

                    Some(RubyLineSegment {
                        text_start: start,
                        source,
                        base_rect,
                        ruby_text: reading.to_owned(),
                        ruby_rect,
                    })
                }
                _ => None,
            })
            .collect();
        // 前後の本文の半角分までを使い、親文字の中心を動かさずに読みの縮小を抑える。
        // 隣り合う読みが同じ空きを二重に使わないよう、親文字どうしの中点で区切る。
        let vertical = writing_mode == WritingMode::VerticalRl;
        let start = |r: Rect| if vertical { r.origin.y } else { r.origin.x };
        let end = |r: Rect| if vertical { r.bottom() } else { r.right() };
        for i in 0..runs.len() {
            let base = runs[i].base_rect;
            let needed = runs[i].ruby_text.graphemes(true).count() as f32 * metrics.ruby;
            let extra = (needed - (end(base) - start(base))) * 0.5;
            if extra <= 0.0 {
                continue;
            }
            let before = if i == 0 {
                start(base) - start(line_rect)
            } else {
                (start(base) - end(runs[i - 1].base_rect)) * 0.5
            };
            let after = if let Some(next) = runs.get(i + 1) {
                (start(next.base_rect) - end(base)) * 0.5
            } else {
                end(line_rect) - end(base)
            };
            let margin = extra
                .min(metrics.body * metrics.overhang)
                .min(before)
                .min(after)
                .max(0.0);
            let rect = &mut runs[i].ruby_rect;
            if vertical {
                rect.origin.y -= margin;
                rect.size.height += margin * 2.0;
            } else {
                rect.origin.x -= margin;
                rect.size.width += margin * 2.0;
            }
        }
        runs
    }

    fn link_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<LinkLineSegment> {
        self.segments
            .iter()
            .flat_map(|segment| match segment {
                InlineSegment::Link {
                    source,
                    action_id,
                    text_ranges,
                } => text_ranges
                    .iter()
                    .filter_map(|text_range| {
                        let (start, end) = intersect_text_ranges(
                            line_text_start,
                            line_text_end,
                            text_range.start,
                            text_range.end,
                        )?;
                        let advance_before = advance_for_char_range(shaped, line_text_start, start);
                        let advance = span_advance(shaped, start, end);
                        // 割注の配置用に挿入したオブジェクト置換文字は、リンクの読み上げには使わない。
                        let mut text = String::new();
                        for (i, c) in self.text.chars().enumerate().take(end).skip(start) {
                            if let Some(note) = self.notes.iter().find(|n| n.offset == i) {
                                text.push_str(&note.text);
                            } else {
                                text.push(c)
                            }
                        }
                        Some(LinkLineSegment {
                            source: *source,
                            action_id: *action_id,
                            text,
                            rect: inline_segment_rect(
                                line_rect,
                                writing_mode,
                                advance_before,
                                advance,
                                line_height,
                            ),
                        })
                    })
                    .collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    fn text_range_is_linked(&self, text_start: usize, text_len: usize) -> bool {
        self.segments.iter().any(|segment| match segment {
            InlineSegment::Link { text_ranges, .. } => text_ranges
                .iter()
                .any(|range| range.start <= text_start && text_start + text_len <= range.end),
            _ => false,
        })
    }

    fn tate_chu_yoko_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<TateChuYokoLineSegment> {
        self.segments
            .iter()
            .filter_map(|segment| match segment {
                InlineSegment::TateChuYoko {
                    source,
                    text_start,
                    text_len,
                    text,
                } if line_text_start <= *text_start && text_start + text_len <= line_text_end => {
                    let advance_before =
                        advance_for_char_range(shaped, line_text_start, *text_start);
                    let advance = span_advance(shaped, *text_start, text_start + text_len);
                    let rect = match writing_mode {
                        WritingMode::HorizontalTb => Rect::new(
                            line_rect.origin.x + advance_before,
                            line_rect.origin.y,
                            advance,
                            line_height,
                        ),
                        WritingMode::VerticalRl => Rect::new(
                            line_rect.origin.x,
                            line_rect.origin.y + advance_before,
                            line_height,
                            advance,
                        ),
                    };

                    Some(TateChuYokoLineSegment {
                        source: *source,
                        text_start: *text_start,
                        text_len: *text_len,
                        text: text.clone(),
                        rect,
                    })
                }
                _ => None,
            })
            .collect()
    }

    fn note_ref_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<NoteRefLineSegment> {
        self.segments
            .iter()
            .filter_map(|segment| match segment {
                InlineSegment::NoteRef {
                    source,
                    action_id,
                    text_start,
                    text_len,
                    note_id,
                    marker,
                } if line_text_start <= *text_start && text_start + text_len <= line_text_end => {
                    let advance_before =
                        advance_for_char_range(shaped, line_text_start, *text_start);
                    let advance = span_advance(shaped, *text_start, text_start + text_len);
                    let rect = inline_segment_rect(
                        line_rect,
                        writing_mode,
                        advance_before,
                        advance,
                        line_height,
                    );

                    Some(NoteRefLineSegment {
                        source: *source,
                        action_id: *action_id,
                        note_id: note_id.clone(),
                        marker: marker.clone(),
                        text_start: *text_start,
                        rect,
                    })
                }
                _ => None,
            })
            .collect()
    }

    fn image_segments_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        line_height: f32,
    ) -> Vec<ImageLineSegment> {
        self.segments
            .iter()
            .filter_map(|segment| match segment {
                InlineSegment::Image {
                    source,
                    text_start,
                    asset_id,
                    size,
                    intrinsic_size,
                    alt_text,
                    owner,
                } if line_text_start <= *text_start && *text_start < line_text_end => {
                    let advance_before =
                        advance_for_char_range(shaped, line_text_start, *text_start);
                    let origin_rect = inline_segment_rect(
                        line_rect,
                        writing_mode,
                        advance_before,
                        size.width,
                        line_height,
                    );
                    let rect = match writing_mode {
                        WritingMode::HorizontalTb => Rect::new(
                            origin_rect.origin.x,
                            line_rect.origin.y + (line_height - size.height),
                            size.width,
                            size.height,
                        ),
                        WritingMode::VerticalRl => Rect::new(
                            line_rect.origin.x,
                            origin_rect.origin.y,
                            line_height,
                            size.width,
                        ),
                    };
                    Some(ImageLineSegment {
                        source: *source,
                        asset_id: *asset_id,
                        rect,
                        intrinsic_size: *intrinsic_size,
                        alt_text: alt_text.clone(),
                        owner: owner.clone(),
                    })
                }
                _ => None,
            })
            .collect()
    }

    fn emphasis_decorations_for_line(
        &self,
        line_text_start: usize,
        line_text_end: usize,
        shaped: &LineGlyphs<'_>,
        line_rect: Rect,
        writing_mode: WritingMode,
        sizes: &Sizes,
    ) -> Vec<DisplayItem> {
        // 大きさの違う文字では、点もその文字の端に寄せる。
        let parts: Vec<_> = if sizes.mixed {
            let runs = sizes.within(&(line_text_start..line_text_end)).iter();
            runs.map(|run| (run.start..run.end, sizes.difference(&run.style)))
                .collect()
        } else {
            vec![(line_text_start..line_text_end, 0.)]
        };
        self.segments
            .iter()
            .flat_map(|segment| parts.iter().map(move |part| (segment, part)))
            .filter_map(|(segment, (part, difference))| match segment {
                InlineSegment::Emphasis {
                    source,
                    text_start,
                    text_len,
                } => {
                    let (start, end) = intersect_text_ranges(
                        line_text_start.max(part.start),
                        line_text_end.min(part.end),
                        *text_start,
                        text_start + text_len,
                    )?;
                    let advance_before = advance_for_char_range(shaped, line_text_start, start);
                    let width = span_advance(shaped, start, end);
                    let above = sizes.above(*difference);
                    let rect = match writing_mode {
                        WritingMode::HorizontalTb => Rect::new(
                            line_rect.origin.x + advance_before,
                            line_rect.origin.y - 4.0 - above,
                            width,
                            4.0,
                        ),
                        WritingMode::VerticalRl => Rect::new(
                            line_rect.origin.x + line_rect.size.width - 4.0 + above,
                            line_rect.origin.y + advance_before,
                            4.0,
                            width,
                        ),
                    };
                    Some(DisplayItem::Decoration {
                        source: *source,
                        rect,
                        kind: DecorationKind::EmphasisMark,
                    })
                }
                _ => None,
            })
            .collect()
    }
}

#[derive(Debug)]
enum InlineSegment {
    Ruby {
        source: SourceRange,
        text_start: usize,
        text_len: usize,
        ruby_text: String,
        boundaries: OnceCell<Vec<Option<usize>>>,
    },
    Link {
        source: SourceRange,
        action_id: ActionId,
        text_ranges: Vec<Range<usize>>,
    },
    Emphasis {
        source: SourceRange,
        text_start: usize,
        text_len: usize,
    },
    TateChuYoko {
        source: SourceRange,
        text_start: usize,
        text_len: usize,
        text: String,
    },
    NoteRef {
        source: SourceRange,
        action_id: Option<ActionId>,
        text_start: usize,
        text_len: usize,
        note_id: String,
        marker: String,
    },
    Image {
        source: SourceRange,
        text_start: usize,
        asset_id: crate::source::AssetId,
        size: Size,
        intrinsic_size: Size,
        alt_text: Option<String>,
        owner: Option<Arc<InteractiveOwner>>,
    },
}

#[derive(Debug)]
struct InteractiveOwner {
    action_id: ActionId,
    section_id: SectionId,
    source: SourceRange,
    label_fallback: Arc<str>,
}

#[derive(Debug)]
struct RubyLineSegment {
    text_start: usize,
    source: SourceRange,
    base_rect: Rect,
    ruby_text: String,
    ruby_rect: Rect,
}

#[derive(Debug)]
struct TextLineSegment {
    start: usize,
    source: SourceRange,
    text: String,
    rect: Rect,
}

#[derive(Debug)]
struct LinkLineSegment {
    source: SourceRange,
    action_id: ActionId,
    text: String,
    rect: Rect,
}

#[derive(Debug)]
struct ImageLineSegment {
    source: SourceRange,
    asset_id: crate::source::AssetId,
    rect: Rect,
    intrinsic_size: Size,
    alt_text: Option<String>,
    owner: Option<Arc<InteractiveOwner>>,
}

#[derive(Debug)]
struct TateChuYokoLineSegment {
    source: SourceRange,
    text_start: usize,
    text_len: usize,
    text: String,
    rect: Rect,
}

#[derive(Debug)]
struct NoteRefLineSegment {
    text_start: usize,
    source: SourceRange,
    action_id: Option<ActionId>,
    note_id: String,
    marker: String,
    rect: Rect,
}

struct LineGlyphs<'a> {
    natural: Option<&'a [f32]>,
    head: f32,
    tail: f32,
    source: SourceRange,
    glyphs: &'a [crate::shaping::Glyph],
}

fn char_range_for_glyph_range(
    shaped: &crate::shaping::ShapedRun,
    char_count: usize,
    glyph_start: usize,
    glyph_end: usize,
) -> (usize, usize) {
    let char_index = |glyph_index: usize| {
        shaped
            .glyphs
            .get(glyph_index)
            .map(|glyph| glyph.cluster.saturating_sub(shaped.source.start) as usize)
            .unwrap_or(char_count)
            .min(char_count)
    };
    (char_index(glyph_start), char_index(glyph_end))
}

fn advance_for_char_range(shaped: &LineGlyphs<'_>, start: usize, end: usize) -> f32 {
    shaped
        .glyphs
        .iter()
        .filter(|glyph| {
            let char_index = glyph.cluster.saturating_sub(shaped.source.start) as usize;
            start <= char_index && char_index < end
        })
        .map(|glyph| glyph.advance)
        .sum()
}

// 次の文字までのアキは、ルビの中心やリンクの終端に含めない。
fn span_advance(shaped: &LineGlyphs<'_>, start: usize, end: usize) -> f32 {
    let total = advance_for_char_range(shaped, start, end);
    let Some(natural) = shaped.natural else {
        return total;
    };
    let Some(i) = shaped.glyphs.iter().rposition(|g| {
        let index = g.cluster.saturating_sub(shaped.source.start) as usize;
        (start..end).contains(&index)
    }) else {
        return total;
    };
    // 行の両端で除いた空きは、文字の描画枠にだけ含める。選択やリンクは行の端で止める。
    let mut trim = if i == 0 { shaped.head } else { 0. };
    if i + 1 == shaped.glyphs.len() {
        trim += shaped.tail;
    }
    (total - shaped.glyphs[i].advance + natural[i] - trim).max(0.)
}

fn inline_segment_rect(
    line_rect: Rect,
    writing_mode: WritingMode,
    advance_before: f32,
    advance: f32,
    line_height: f32,
) -> Rect {
    match writing_mode {
        WritingMode::HorizontalTb => Rect::new(
            line_rect.origin.x + advance_before,
            line_rect.origin.y,
            advance,
            line_height,
        ),
        WritingMode::VerticalRl => Rect::new(
            line_rect.origin.x,
            line_rect.origin.y + advance_before,
            line_height,
            advance,
        ),
    }
}

fn intersect_text_ranges(
    first_start: usize,
    first_end: usize,
    second_start: usize,
    second_end: usize,
) -> Option<(usize, usize)> {
    let start = first_start.max(second_start);
    let end = first_end.min(second_end);
    (start < end).then_some((start, end))
}

// 親文字の文字位置を読みのバイト位置へ対応付ける。グループルビには字ごとの対応が
// ないため、両方の書記素数に比例させ、結合濁点や異体字セレクタの途中では切らない。
fn ruby_boundaries(base: &str, reading: &str) -> Vec<Option<usize>> {
    let mut boundaries = vec![None; base.chars().count() + 1];
    boundaries[0] = Some(0);
    let count = base.graphemes(true).count();
    if count == 0 {
        return boundaries;
    }
    let offsets: Vec<_> = reading
        .grapheme_indices(true)
        .map(|(byte, _)| byte)
        .chain(std::iter::once(reading.len()))
        .collect();
    let mut position = 0;
    for (index, part) in base.graphemes(true).enumerate() {
        position += part.chars().count();
        // 32ビットの端末でも長い入力どうしの積が桁あふれしないようにする。
        let target =
            ((index + 1) as u64 * (offsets.len() - 1) as u64 + count as u64 / 2) / count as u64;
        boundaries[position] = Some(offsets[target as usize]);
    }
    boundaries
}

fn flatten_paragraph(
    inlines: &[Inline],
    publication: &Publication,
    line_height: f32,
    section_id: SectionId,
    actions: &mut ActionTableBuilder,
) -> Result<FlattenedParagraph> {
    let mut paragraph = FlattenedParagraph {
        text: String::new(),
        char_sources: Vec::new(),
        segments: Vec::new(),
        notes: Vec::new(),
        styles: Vec::new(),
    };
    append_inlines(
        inlines,
        &mut paragraph,
        publication,
        line_height,
        section_id,
        actions,
        false,
        None,
    )?;
    Ok(paragraph)
}

#[allow(clippy::too_many_arguments)]
fn append_inlines(
    inlines: &[Inline],
    paragraph: &mut FlattenedParagraph,
    publication: &Publication,
    line_height: f32,
    section_id: SectionId,
    actions: &mut ActionTableBuilder,
    inside_link: bool,
    owner: Option<Arc<InteractiveOwner>>,
) -> Result<()> {
    for inline in inlines {
        match inline {
            Inline::Text { text, source } => append_text(paragraph, text, *source),
            Inline::Ruby { base, ruby, source } => {
                let text_start = paragraph.text.chars().count();
                append_text(paragraph, base, *source);
                paragraph.segments.push(InlineSegment::Ruby {
                    source: *source,
                    text_start,
                    text_len: base.chars().count(),
                    ruby_text: ruby.clone(),
                    boundaries: OnceCell::new(),
                });
            }
            Inline::Warichu { text, source } => {
                if text.is_empty() {
                    continue;
                }
                let offset = paragraph.char_sources.len();
                append_text(paragraph, "\u{fffc}", *source);
                paragraph.notes.push(SplitNote {
                    offset,
                    source: *source,
                    text: text.clone(),
                });
            }
            Inline::TateChuYoko { text, source } => {
                let text_start = paragraph.text.chars().count();
                append_text(paragraph, text, *source);
                paragraph.segments.push(InlineSegment::TateChuYoko {
                    source: *source,
                    text_start,
                    text_len: text.chars().count(),
                    text: text.clone(),
                });
            }
            Inline::Emphasis { inlines, source } => {
                let text_start = paragraph.text.chars().count();
                append_inlines(
                    inlines,
                    paragraph,
                    publication,
                    line_height,
                    section_id,
                    actions,
                    inside_link,
                    owner.clone(),
                )?;
                let text_len = paragraph.text.chars().count() - text_start;
                paragraph.segments.push(InlineSegment::Emphasis {
                    source: *source,
                    text_start,
                    text_len,
                });
            }
            Inline::Link {
                target,
                inlines,
                source,
            } => {
                if inside_link {
                    return Err(KumiCoreError::Layout("interactive inline cannot be nested"));
                }
                let text_start = paragraph.text.chars().count();
                if target.is_empty() {
                    append_inlines(
                        inlines,
                        paragraph,
                        publication,
                        line_height,
                        section_id,
                        actions,
                        true,
                        None,
                    )?;
                } else {
                    let mut link_text = String::new();
                    collect_link_text(inlines, &mut link_text);
                    let action_id = actions.add_link(section_id, *source, target.clone())?;
                    let label_fallback = if link_text.is_empty() {
                        Arc::from(target.as_str())
                    } else {
                        Arc::from(link_text)
                    };
                    let owner = Arc::new(InteractiveOwner {
                        action_id,
                        section_id,
                        source: *source,
                        label_fallback,
                    });
                    let child_segment_start = paragraph.segments.len();
                    append_inlines(
                        inlines,
                        paragraph,
                        publication,
                        line_height,
                        section_id,
                        actions,
                        true,
                        Some(owner),
                    )?;
                    let text_end = paragraph.text.chars().count();
                    let text_ranges = link_text_ranges_without_images(
                        text_start,
                        text_end,
                        &paragraph.segments[child_segment_start..],
                        action_id,
                    );
                    paragraph.segments.push(InlineSegment::Link {
                        source: *source,
                        action_id,
                        text_ranges,
                    });
                }
            }
            Inline::Span { inlines, .. } | Inline::Styled { inlines, .. } => {
                let start = paragraph.char_sources.len();
                let index = paragraph.styles.len();
                if let Inline::Styled { style, .. } = inline {
                    paragraph.styles.push((start..start, style.clone()));
                }
                append_inlines(
                    inlines,
                    paragraph,
                    publication,
                    line_height,
                    section_id,
                    actions,
                    inside_link,
                    owner.clone(),
                )?;
                if matches!(inline, Inline::Styled { .. }) {
                    let end = paragraph.char_sources.len();
                    if end > start {
                        paragraph.styles[index].0.end = end;
                    } else {
                        paragraph.styles.truncate(index);
                    }
                }
            }
            Inline::InlineImage {
                asset_id,
                alt_text,
                source,
            } => {
                let asset = publication
                    .assets
                    .iter()
                    .find(|asset| asset.id == *asset_id)
                    .ok_or_else(|| KumiCoreError::MissingAsset(format!("{asset_id:?}")))?;
                let height = line_height;
                let width = if asset.intrinsic_size.height > 0.0 {
                    asset.intrinsic_size.width * (height / asset.intrinsic_size.height)
                } else {
                    height
                };
                let text_start = paragraph.text.chars().count();
                append_text(paragraph, "\u{fffc}", *source);
                paragraph.segments.push(InlineSegment::Image {
                    source: *source,
                    text_start,
                    asset_id: *asset_id,
                    size: Size::new(width, height),
                    intrinsic_size: asset.intrinsic_size,
                    alt_text: alt_text.clone(),
                    owner: owner.clone(),
                });
            }
            Inline::NoteRef { note_id, source } => {
                if inside_link {
                    return Err(KumiCoreError::Layout("interactive inline cannot be nested"));
                }
                let marker = note_marker(note_id, *source);
                let text_start = paragraph.text.chars().count();
                append_text(paragraph, &marker, *source);
                let action_id = if note_id.is_empty() {
                    None
                } else {
                    Some(actions.add_note(section_id, *source, note_id.clone())?)
                };
                paragraph.segments.push(InlineSegment::NoteRef {
                    source: *source,
                    action_id,
                    text_start,
                    text_len: marker.chars().count(),
                    note_id: note_id.clone(),
                    marker,
                });
            }
        }
    }

    Ok(())
}

fn link_text_ranges_without_images(
    text_start: usize,
    text_end: usize,
    child_segments: &[InlineSegment],
    action_id: ActionId,
) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut cursor = text_start;
    for segment in child_segments {
        let InlineSegment::Image {
            text_start: image_start,
            owner: Some(owner),
            ..
        } = segment
        else {
            continue;
        };
        if owner.action_id != action_id {
            continue;
        }

        debug_assert!(cursor <= *image_start);
        if cursor < *image_start {
            ranges.push(cursor..*image_start);
        }
        cursor = image_start + 1;
    }
    if cursor < text_end {
        ranges.push(cursor..text_end);
    }
    ranges
}

fn collect_link_text(inlines: &[Inline], text: &mut String) {
    for inline in inlines {
        match inline {
            Inline::Text { text: value, .. }
            | Inline::Warichu { text: value, .. }
            | Inline::TateChuYoko { text: value, .. } => text.push_str(value),
            Inline::Ruby { base, .. } => text.push_str(base),
            Inline::Emphasis { inlines, .. }
            | Inline::Span { inlines, .. }
            | Inline::Styled { inlines, .. } => {
                collect_link_text(inlines, text);
            }
            Inline::Link { .. } | Inline::InlineImage { .. } | Inline::NoteRef { .. } => {}
        }
    }
}

fn linked_image_label(alt_text: Option<&str>, fallback: &str) -> String {
    alt_text
        .filter(|value| !value.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn append_text(paragraph: &mut FlattenedParagraph, text: &str, source: SourceRange) {
    let char_count = text.chars().count();
    paragraph.text.push_str(text);
    if source.end.saturating_sub(source.start) as usize == char_count {
        paragraph.char_sources.extend((0..char_count).map(|offset| {
            SourceRange::new(
                source.start + offset as u32,
                source.start + offset as u32 + 1,
            )
        }));
    } else {
        paragraph
            .char_sources
            .extend(std::iter::repeat_n(source, char_count));
    }
}

fn note_marker(note_id: &str, source: SourceRange) -> String {
    let source_len = (source.end - source.start) as usize;
    if !note_id.is_empty() && source_len == note_id.chars().count() {
        note_id.to_string()
    } else {
        "*".to_string()
    }
}

fn inline_source(inlines: &[Inline]) -> Option<SourceRange> {
    inlines.iter().map(Inline::source).reduce(SourceRange::join)
}
