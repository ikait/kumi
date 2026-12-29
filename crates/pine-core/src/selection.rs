use serde::{Deserialize, Serialize};

use crate::display_list::{DisplayItem, LayoutResult};
use crate::geometry::Rect;
use crate::source::SourceRange;
use crate::style::WritingMode;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SelectionFragment {
    pub source: SourceRange,
    pub rect: Rect,
}

pub fn selection_fragments(
    layout: &LayoutResult,
    selection: SourceRange,
) -> Vec<SelectionFragment> {
    layout
        .chunks
        .iter()
        .flat_map(|chunk| {
            chunk.items.iter().filter_map(|item| match item {
                DisplayItem::TextRun {
                    source,
                    rect,
                    style,
                    ..
                } => selection_overlap(*source, selection)
                    .map(|overlap| text_run_fragment(*source, *rect, style.writing_mode, overlap)),
                DisplayItem::TateChuYoko { source, rect, .. }
                | DisplayItem::NoteRef { source, rect, .. }
                | DisplayItem::Image { source, rect, .. } => selection_overlap(*source, selection)
                    .map(|overlap| SelectionFragment {
                        source: overlap,
                        rect: *rect,
                    }),
                DisplayItem::RubyText { .. }
                | DisplayItem::ListMarker { .. }
                | DisplayItem::Decoration { .. }
                | DisplayItem::Rule { .. } => None,
            })
        })
        .collect()
}

fn selection_overlap(item: SourceRange, selection: SourceRange) -> Option<SourceRange> {
    let start = item.start.max(selection.start);
    let end = item.end.min(selection.end);
    (start < end).then(|| SourceRange::new(start, end))
}

fn text_run_fragment(
    run_source: SourceRange,
    rect: Rect,
    writing_mode: WritingMode,
    overlap: SourceRange,
) -> SelectionFragment {
    let source_len = (run_source.end - run_source.start) as f32;
    let start_ratio = (overlap.start - run_source.start) as f32 / source_len;
    let end_ratio = (overlap.end - run_source.start) as f32 / source_len;
    let rect = match writing_mode {
        WritingMode::HorizontalTb => {
            let x = rect.origin.x + rect.size.width * start_ratio;
            let width = rect.size.width * (end_ratio - start_ratio);
            Rect::new(x, rect.origin.y, width, rect.size.height)
        }
        WritingMode::VerticalRl => {
            let y = rect.origin.y + rect.size.height * start_ratio;
            let height = rect.size.height * (end_ratio - start_ratio);
            Rect::new(rect.origin.x, y, rect.size.width, height)
        }
    };

    SelectionFragment {
        source: overlap,
        rect,
    }
}
