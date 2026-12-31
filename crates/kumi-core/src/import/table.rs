//! HTML の表を、列の境界と結合が決まった行のまとまりに直す。

use super::{
    node_source, note_target, push_xhtml_inline, styled, xhtml_inlines, SourceText,
    XhtmlImportContext,
};
use crate::model::{Block, Inline, TableCell, MAX_TABLE_DEPTH};
use crate::source::SourceRange;

type Node<'a, 'input> = roxmltree::Node<'a, 'input>;

/// HTML が定める結合数の上限。
const MAX_COLUMN_SPAN: usize = 1000;
const MAX_ROW_SPAN: usize = 65534;

/// 列を詰める前の格子上の位置。`end` はその手前まで。
struct Placed<'a, 'input> {
    node: Node<'a, 'input>,
    row: usize,
    row_end: usize,
    column: usize,
    column_end: usize,
}

/// 上の行から続くセルが占める範囲。互いに重ならず、列の順に並ぶ。
struct Occupied {
    column: usize,
    column_end: usize,
    row_end: usize,
}

/// HTML の非負整数の規則に従い、先頭の空白と数字の後ろの文字を無視する。
fn span(node: Node<'_, '_>, name: &str, max: usize) -> Option<usize> {
    let value = node
        .attribute(name)?
        .trim_start_matches([' ', '\t', '\n', '\r', '\u{c}']);
    let (value, negative) = match value.strip_prefix('-') {
        Some(rest) => (rest, true),
        None => (value.strip_prefix('+').unwrap_or(value), false),
    };
    let digits = value.bytes().take_while(u8::is_ascii_digit);
    let mut number = None;
    for digit in digits {
        // 桁数に関係なく上限で止め、整数の桁あふれを防ぐ。
        number = Some((number.unwrap_or(0) * 10 + usize::from(digit - b'0')).min(max));
    }
    number.filter(|n| !negative || *n == 0)
}

/// 表の行と caption を原文の順に返す。`depth` は最も外側の表を 1 とする。
pub(super) fn xhtml_table(
    table: Node<'_, '_>,
    input: &SourceText,
    context: &mut XhtmlImportContext,
    depth: usize,
) -> Vec<Block> {
    let rows: Vec<_> = table
        .descendants()
        .filter(|n| {
            n.has_tag_name("tr") && n.ancestors().find(|a| a.has_tag_name("table")) == Some(table)
        })
        .collect();
    let placed = place_cells(&rows);

    // どのセルも始まらない列は HTML でも表の誤りとされる。等分した幅を空の列に
    // 使わないよう取り除く。残る列はセルの数を超えない。
    let mut starts: Vec<_> = placed.iter().map(|cell| cell.column).collect();
    starts.sort_unstable();
    starts.dedup();
    let column_at = |raw: usize| starts.partition_point(|&start| start < raw);

    let captions: Vec<_> = table
        .children()
        .filter(|n| n.has_tag_name("caption"))
        .collect();
    let mut captions = captions.into_iter().peekable();
    let mut blocks = Vec::new();
    let mut first = 0;
    while first < placed.len() {
        // 結合セルが次の行へ続く間は、同じまとまりに加える。
        let mut last = first;
        let mut row_end = placed[first].row_end;
        while placed.get(last).is_some_and(|cell| cell.row < row_end) {
            row_end = row_end.max(placed[last].row_end);
            last += 1;
        }
        let source = node_source(rows[placed[first].row], input)
            .join(node_source(rows[placed[last - 1].row], input));
        while let Some(caption) = captions.next_if(|n| node_source(*n, input).start < source.start)
        {
            blocks.extend(cell_blocks(caption, input, context, depth));
        }
        // セルのない行も結合数には数えるが、空の行としては組まない。
        let mut row_starts: Vec<_> = placed[first..last].iter().map(|cell| cell.row).collect();
        row_starts.dedup();
        let row_at = |raw: usize| row_starts.partition_point(|&start| start < raw);
        let cells = placed[first..last]
            .iter()
            .map(|cell| TableCell {
                row: row_at(cell.row),
                row_span: row_at(cell.row_end) - row_at(cell.row),
                column: column_at(cell.column),
                column_span: column_at(cell.column_end) - column_at(cell.column),
                blocks: cell_blocks(cell.node, input, context, depth),
            })
            .collect();
        blocks.push(Block::TableRows {
            cells,
            rows: row_starts.len(),
            columns: starts.len(),
            source,
        });
        first = last;
    }
    for caption in captions {
        blocks.extend(cell_blocks(caption, input, context, depth));
    }
    blocks
}

fn place_cells<'a, 'input>(rows: &[Node<'a, 'input>]) -> Vec<Placed<'a, 'input>> {
    let mut placed: Vec<Placed<'a, 'input>> = Vec::new();
    let mut occupied: Vec<Occupied> = Vec::new();
    let mut group_end = 0;
    for (row, tr) in rows.iter().enumerate() {
        if row == group_end {
            // 結合は thead、tbody、tfoot をまたがない。table 直下に続く行も一つの組とみなす。
            group_end += rows[row..]
                .iter()
                .take_while(|n| n.parent() == tr.parent())
                .count();
        }
        occupied.retain(|cell| cell.row_end > row);
        let above = occupied.len();
        let mut next = 0;
        let mut column = 0;
        for node in tr
            .children()
            .filter(|n| n.has_tag_name("td") || n.has_tag_name("th"))
        {
            while next < above && occupied[next].column <= column {
                column = occupied[next].column_end;
                next += 1;
            }
            // HTML は上から続くセルとの重なりを許すが、文字が重なって読めなくなるため手前で切る。
            let free = if next < above {
                occupied[next].column
            } else {
                usize::MAX
            };
            let width = span(node, "colspan", MAX_COLUMN_SPAN)
                .filter(|n| *n > 0)
                .unwrap_or(1);
            let column_end = (column + width).min(free);
            // 0 は行の組の最後まで続く指定。
            let row_end = match span(node, "rowspan", MAX_ROW_SPAN) {
                Some(0) => group_end,
                height => (row + height.unwrap_or(1)).min(group_end),
            };
            if row_end > row + 1 {
                occupied.push(Occupied {
                    column,
                    column_end,
                    row_end,
                });
            }
            placed.push(Placed {
                node,
                row,
                row_end,
                column,
                column_end,
            });
            column = column_end;
        }
        occupied.sort_unstable_by_key(|cell| cell.column);
    }
    placed
}

/// セルの内容を、文と入れ子の表に分けて原文の順に返す。
fn cell_blocks(
    node: Node<'_, '_>,
    input: &SourceText,
    context: &mut XhtmlImportContext,
    depth: usize,
) -> Vec<Block> {
    let has_table = |n: Node<'_, '_>| n.descendants().any(|d| d.has_tag_name("table"));
    // 上限より深い表は枠を作らず、内容だけを外側のセルの文として残す。
    if depth >= MAX_TABLE_DEPTH || !has_table(node) {
        return paragraph(xhtml_inlines(node, input, context))
            .into_iter()
            .collect();
    }
    let mut blocks = Vec::new();
    let mut pending = Vec::new();
    for child in node.children() {
        let name = child.tag_name().name();
        let keep_whole = matches!(name, "script" | "style" | "template" | "ruby")
            || (name == "a" && note_target(child).is_some());
        if keep_whole || !has_table(child) {
            push_xhtml_inline(child, input, context, &mut pending);
            continue;
        }
        flush(&mut pending, &mut blocks);
        if child.has_tag_name("table") {
            blocks.extend(xhtml_table(child, input, context, depth + 1));
            continue;
        }
        let mut inner = cell_blocks(child, input, context, depth);
        let source = node_source(child, input);
        // 表を囲むリンクと傍点は、分けた後のそれぞれの文に付け直す。
        match name {
            "a" => {
                let target = child.attribute("href").unwrap_or_default();
                wrap(&mut inner, &|inlines| Inline::Link {
                    target: target.to_string(),
                    inlines,
                    source,
                });
            }
            "em" | "strong" => wrap(&mut inner, &|inlines| Inline::Emphasis { inlines, source }),
            "span" => wrap(&mut inner, &|inlines| styled(child, inlines, source)),
            _ => {}
        }
        blocks.extend(inner);
    }
    flush(&mut pending, &mut blocks);
    blocks
}

fn paragraph(inlines: Vec<Inline>) -> Option<Block> {
    let source = inlines
        .iter()
        .map(Inline::source)
        .reduce(SourceRange::join)?;
    Some(Block::Paragraph { inlines, source })
}

/// 表の前後にある字下げ用の空白だけで一行を使わない。
fn flush(pending: &mut Vec<Inline>, blocks: &mut Vec<Block>) {
    let inlines = std::mem::take(pending);
    if !inlines.iter().all(is_blank) {
        blocks.extend(paragraph(inlines));
    }
}

fn is_blank(inline: &Inline) -> bool {
    match inline {
        // 全角空白は著者が置いた文字として残す。
        Inline::Text { text, .. } => text.bytes().all(|b| b.is_ascii_whitespace()),
        Inline::Span { inlines, .. }
        | Inline::Styled { inlines, .. }
        | Inline::Emphasis { inlines, .. } => inlines.iter().all(is_blank),
        _ => false,
    }
}

fn wrap(blocks: &mut [Block], with: &dyn Fn(Vec<Inline>) -> Inline) {
    for block in blocks {
        match block {
            Block::Paragraph { inlines, .. } => *inlines = vec![with(std::mem::take(inlines))],
            Block::TableRows { cells, .. } => {
                for cell in cells {
                    wrap(&mut cell.blocks, with);
                }
            }
            _ => {}
        }
    }
}
