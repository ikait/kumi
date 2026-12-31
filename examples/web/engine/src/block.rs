//! 表と画像のように、kumi-core の外で組んで本文に差し込むまとまり。
//!
//! 本文の中では同じ大きさの画像として扱わせる。改ページの位置は kumi-core が決め、
//! 中身は決まった場所に後から描く。

use std::rc::Rc;

use kumi_core::display_list::DisplayItem;
use kumi_core::geometry::Rect;
use kumi_core::import::{DocumentAdapter, XhtmlAdapter};
use kumi_core::layout::{LayoutEngine, ViewportSpec};
use kumi_core::pagination::PaginatedChapter;

use crate::chart::{self, Chart, Drawing, LABEL_SCALE};
use crate::compose::{cell_stylesheet, Options, PlacedImage, Sheet, BODY};
use crate::markup::{inset_mark, Align, Inset, Place, Shown, Table, Text};
use crate::picture::Pictures;
use crate::place::Origins;
use crate::text::{Fonts, Role};

/// 表の文字の、本文に対する大きさ。
const TABLE_SCALE: f32 = 0.9;
/// セルの文字と、隣の列、上下の罫線との間。表の文字の大きさに対する倍率。
const PAD_ALONG: f32 = 0.6;
const PAD_ACROSS: f32 = 0.35;
/// 表の前後の空き。本文の文字の大きさに対する倍率。
const SPACE: f32 = 0.7;
/// 画像の説明の文字の、本文に対する大きさ。
pub(crate) const CAPTION_SCALE: f32 = 0.85;
/// 画像と説明の間と、並べた画像の間。本文の文字の大きさに対する倍率。
pub(crate) const CAPTION_GAP: f32 = 0.4;
const PICTURE_GAP: f32 = 1.;
/// 大きさの指定がない画像が、ページの中で占める割合の上限。
const PICTURE_LIMIT: f32 = 0.45;
/// 見つからない画像の代わりに置く枠の、幅と高さ（画素）。
pub(crate) const UNKNOWN: (f32, f32) = (640., 400.);
/// 表の端、見出しの下、行の間の罫線の太さ（pt）。
const EDGE: f32 = 0.8;
const HEADER: f32 = 0.5;
const INNER: f32 = 0.2;
/// ページの高さに対する割合がこれより小さい表は、ページの境目で分けない。
const WHOLE_TABLE: f32 = 0.35;
/// 一行の長さを測るための、十分に広い紙面。
pub(crate) const WIDE: f32 = 100_000.;

/// 縦書きでは行が右から左へ進むので、寸法は「行の向き」と「行の進む向き」で表す。
struct Row {
    cells: Vec<Small>,
    extent: f32,
}

/// 短い文章を組んだものと、その文字の原稿の中の位置。
pub(crate) struct Small {
    pub chapter: PaginatedChapter,
    pub origins: Rc<Origins>,
}

struct Grid {
    /// 列の始まりと、最後の列の終わり。
    edges: Vec<f32>,
    header: Option<Row>,
    rows: Vec<Row>,
    /// 語を切らずに置ける幅がない。
    narrow: bool,
}

struct Figure {
    pictures: Vec<Framed>,
    /// 説明と前後の空きを含む、行の進む向きの長さ。
    extent: f32,
}

/// 大きさを決めた画像。行の向きの始まり、行の向きの長さ、行の進む向きの長さを持つ。
struct Framed {
    key: Option<String>,
    name: String,
    start: f32,
    along: f32,
    across: f32,
    caption: Option<Small>,
    /// 原稿の中の記述と、大きさを 100% にしたときの幅。
    place: Place,
    full: f32,
}

/// 組んだグラフと、本文の中での大きさ。寸法の向きは `Framed` と同じ。
struct Graph {
    drawing: Drawing,
    start: f32,
    along: f32,
    across: f32,
    title: Option<Small>,
    /// 題名と、題名の後の空きの長さ。
    lead: f32,
    place: Place,
    full: f32,
}

/// 本文に差し込む一まとまり。ページの境目では分かれない。
#[derive(Clone, Copy)]
enum Block {
    Rows {
        grid: usize,
        first: usize,
        end: usize,
        with_header: bool,
    },
    Figure(usize),
    Graph(usize),
}

pub struct Blocks<'a> {
    options: &'a Options,
    grids: Vec<Grid>,
    figures: Vec<Figure>,
    graphs: Vec<Graph>,
    viewport: ViewportSpec,
    /// 差し込む場所の番号とまとまり。本文に出る順に並ぶ。
    order: Vec<(usize, Block)>,
}

pub(crate) fn viewport(vertical: bool, along: f32, across: f32) -> ViewportSpec {
    let (width, height) = if vertical {
        (across, along)
    } else {
        (along, across)
    };
    ViewportSpec { width, height }
}

fn sides(vertical: bool, width: f32, height: f32) -> (f32, f32) {
    if vertical {
        (height, width)
    } else {
        (width, height)
    }
}

pub(crate) fn across(chapter: &PaginatedChapter, vertical: bool) -> f32 {
    chapter.pages.first().map_or(0., |page| {
        sides(vertical, page.clip.size.width, page.clip.size.height).1
    })
}

/// 改行せずに置いたときの長さ。
fn natural(chapter: &PaginatedChapter, vertical: bool) -> f32 {
    let items = chapter.layout.chunks.iter().flat_map(|chunk| &chunk.items);
    items
        .filter_map(|item| match item {
            DisplayItem::TextRun { rect, .. } | DisplayItem::TateChuYoko { rect, .. } => {
                Some(sides(vertical, rect.right(), rect.bottom()).0)
            }
            _ => None,
        })
        .fold(0., f32::max)
}

/// 途中で切ると読みにくい、英数字の並びのおよその長さ。
fn longest_word(cell: &str) -> f32 {
    let mut inside = false;
    let text: String = cell
        .chars()
        .filter(|&c| {
            let shown = !inside && c != '<';
            inside = c == '<' || (inside && c != '>');
            shown
        })
        .collect();
    let words = text.split(|c: char| !c.is_ascii_graphic());
    words.map(str::len).max().unwrap_or(0).min(24) as f32 * 0.6 * BODY
}

/// 内容の長さに合わせて列の幅を決める。短い列を先に収め、残りを長い列で分ける。
fn column_widths(natural: &[f32], least: &[f32], room: f32) -> Option<Vec<f32>> {
    let (total, needed): (f32, f32) = (natural.iter().sum(), least.iter().sum());
    if total <= room {
        // 余りは、長い列ほど多く受け取る。どの列も同じ量を半分は受け取り、短い列が窮屈にならないようにする。
        let spare = room - total;
        let even = spare / 2. / natural.len() as f32;
        return Some(
            natural
                .iter()
                .map(|n| n + even + spare / 2. * n / total.max(1.))
                .collect(),
        );
    }
    // 狭い段では、英数字の並びを途中で切ってでも収める。どの列にも一字分は残す。
    let floor = BODY * least.len() as f32;
    if floor > room {
        return None;
    }
    let kept = ((room - floor) / (needed - floor).max(1.)).min(1.);
    let least: Vec<f32> = least.iter().map(|n| BODY + (n - BODY) * kept).collect();
    // どの列にも同じ上限を置き、それより短い列は改行せずに収める。
    let width = |limit: f32| -> Vec<f32> {
        let pairs = natural.iter().zip(&least);
        pairs.map(|(n, least)| n.min(limit).max(*least)).collect()
    };
    let (mut low, mut high) = (0., room);
    for _ in 0..40 {
        let middle = (low + high) / 2.;
        if width(middle).iter().sum::<f32>() <= room {
            low = middle;
        } else {
            high = middle;
        }
    }
    Some(width(low))
}

/// 塗った色の上で読みやすい文字の色。白と黒のうち、明るさの差が大きいほうを選ぶ。
pub(crate) fn on(color: [u8; 3]) -> [u8; 3] {
    let [red, green, blue] = color.map(|value| {
        let value = f32::from(value) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    });
    // WCAG の相対輝度。白との比と黒との比は、この値で入れ替わる。
    let light = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    [if light > 0.179 { 0 } else { 255 }; 3]
}

/// 表のセルや画像の説明のような、短い文章を組む。
pub(crate) fn small(
    fonts: &Fonts,
    options: &Options,
    text: &Text,
    role: Role,
    color: [u8; 3],
    align: Align,
    along: f32,
) -> Result<Small, String> {
    let html = cell_stylesheet(options, role, color, align, &text.html);
    let chapter = XhtmlAdapter
        .import(&html)
        .and_then(|publication| {
            LayoutEngine::new(fonts)
                .layout_chapter(&publication, viewport(options.vertical, along, WIDE))
        })
        .map_err(|error| format!("表、画像の説明、グラフの題名を組めませんでした（{error}）。"))?;
    let origins = Rc::new(Origins::new(&html, &text.places));
    Ok(Small { chapter, origins })
}

impl Figure {
    fn new(
        images: &[Shown],
        fonts: &Fonts,
        options: &Options,
        pictures: &Pictures,
        (line, page): (f32, f32),
    ) -> Result<Self, String> {
        let vertical = options.vertical;
        // 96 dpi の画面での大きさを、組版の単位にした値。
        let unit = 0.75 * BODY / options.font_size;
        let found: Vec<_> = images
            .iter()
            .map(|image| {
                let key = options.images.get(&image.name);
                let known = key.and_then(|key| pictures.get(key).map(|picture| (key, picture)));
                let (width, height) =
                    known.map_or(UNKNOWN, |(_, picture)| (picture.width, picture.height));
                (known.map(|(key, _)| key), sides(vertical, width, height))
            })
            .collect();
        let gaps = PICTURE_GAP * BODY * (images.len() - 1) as f32;
        let ratio: f32 = found
            .iter()
            .map(|(_, (along, across))| along / across)
            .sum();
        // 並べた画像は、行の進む向きの長さをそろえる。
        let shared = ((line - gaps) / ratio).min(page * PICTURE_LIMIT);
        let mut sizes: Vec<_> = images
            .iter()
            .zip(&found)
            .map(|(image, &(_, (along, across)))| {
                let shape = along / across;
                match image.width {
                    Some(width) if vertical => (width * page * shape, width * page),
                    Some(width) => (width * line, width * line / shape),
                    None if images.len() > 1 => (shared * shape, shared),
                    // 小さな画像を引き伸ばさない。
                    None => {
                        let across = shared.min(across * unit);
                        (across * shape, across)
                    }
                }
            })
            .collect();
        let captions = images.iter().any(|image| !image.caption.html.is_empty());
        let caption_room = if captions { 4. * BODY } else { 0. };
        let used: f32 = sizes.iter().map(|size| size.0).sum();
        let tallest = sizes.iter().map(|size| size.1).fold(0., f32::max);
        let fit = ((line - gaps) / used)
            .min((page - 2. * SPACE * BODY - caption_room) / tallest)
            .min(1.);
        for size in &mut sizes {
            *size = (size.0 * fit, size.1 * fit);
        }
        let mut start = (line - gaps - used * fit) / 2.;
        let mut extent = 0f32;
        let mut framed = vec![];
        for ((image, (key, _)), (along, across)) in images.iter().zip(found).zip(sizes) {
            // 小さな画像の説明は、画像より長くしてよい。
            let room = if images.len() == 1 { line } else { along };
            let caption = (!image.caption.html.is_empty())
                .then(|| {
                    let room = (room / CAPTION_SCALE).max(BODY * 2.);
                    let ink = options.text_ink();
                    small(
                        fonts,
                        options,
                        &image.caption,
                        Role::default(),
                        ink,
                        Align::Center,
                        room,
                    )
                })
                .transpose()?;
            let below = caption.as_ref().map_or(0., |caption| {
                CAPTION_GAP * BODY + self::across(&caption.chapter, vertical) * CAPTION_SCALE
            });
            extent = extent.max(across + below);
            framed.push(Framed {
                key: key.cloned(),
                name: image.name.clone(),
                start,
                along,
                across,
                caption,
                place: image.place,
                full: if vertical { page } else { line },
            });
            start += along + PICTURE_GAP * BODY;
        }
        let extent = extent + 2. * SPACE * BODY;
        if extent > page {
            return Err("画像の説明が長く、一ページに収まりません。".into());
        }
        Ok(Self {
            pictures: framed,
            extent,
        })
    }
}

impl Graph {
    fn new(
        chart: &Chart,
        fonts: &Fonts,
        options: &Options,
        (line, page): (f32, f32),
    ) -> Result<Self, String> {
        let vertical = options.vertical;
        let unit = LABEL_SCALE * BODY;
        let compose_title = |along: f32| {
            (!chart.title.html.is_empty())
                .then(|| {
                    let room = (along / TABLE_SCALE).max(BODY * 2.);
                    let role = Role {
                        heading: false,
                        bold: true,
                    };
                    let ink = options.text_ink();
                    small(fonts, options, &chart.title, role, ink, Align::Start, room)
                })
                .transpose()
        };
        let lead_of = |title: &Option<Small>| {
            title.as_ref().map_or(0., |title| {
                across(&title.chapter, vertical) * TABLE_SCALE + CAPTION_GAP * BODY
            })
        };
        let spaces = 2. * SPACE * BODY;
        // 小さくしすぎても、文字が読める幅は残す。
        let narrowest = 16. * unit;
        // 縦書きでは、グラフの幅が、行の進む向きの長さになる。
        let (title, lead, width, limit) = if vertical {
            let title = compose_title(line)?;
            let lead = lead_of(&title);
            let width = (chart.width.unwrap_or(0.8) * page).max(narrowest);
            (title, lead, width.min(page - spaces - lead), line)
        } else {
            let width = (chart.width.unwrap_or(1.) * line).max(narrowest).min(line);
            let title = compose_title(width)?;
            let lead = lead_of(&title);
            (title, lead, width, page - spaces - lead)
        };
        let least = 6. * unit;
        if limit < least || width < unit * 4. {
            return Err(
                "グラフの題名が長いか紙面が小さく、グラフが一ページに収まりません。".into(),
            );
        }
        let drawing = chart::compose(chart, fonts, options, width / unit, limit / unit);
        let height = drawing.height * unit;
        let (along, across) = if vertical {
            (height, width)
        } else {
            (width, height)
        };
        Ok(Self {
            drawing,
            start: if vertical { 0. } else { (line - along) / 2. },
            along,
            across,
            title,
            lead,
            place: chart.place,
            full: if vertical { page } else { line },
        })
    }
}

impl Grid {
    fn new(table: &Table, fonts: &Fonts, options: &Options, along: f32) -> Result<Self, String> {
        let columns = table.align.len();
        let compose = |cell: &Text, bold: bool, align: Align, along: f32| {
            let role = Role {
                heading: false,
                bold,
            };
            let color = match options.filled_header && bold {
                true => on(options.accent_ink()),
                false => options.text_ink(),
            };
            small(fonts, options, cell, role, color, align, along)
        };
        // 見出しだけの表は、見出しを本文の行として扱う。
        let (header, rows) = match &table.header {
            Some(header) if table.rows.is_empty() => (None, std::slice::from_ref(header)),
            header => (header.as_ref(), table.rows.as_slice()),
        };
        let mut lengths = vec![BODY; columns];
        let mut least = vec![BODY; columns];
        let all = header.map(|row| (row, true));
        for (row, bold) in all.into_iter().chain(rows.iter().map(|row| (row, false))) {
            for (column, cell) in row.iter().enumerate() {
                let line = compose(cell, bold, Align::Start, WIDE)?;
                let length = natural(&line.chapter, options.vertical) + 0.5;
                lengths[column] = lengths[column].max(length);
                let word = longest_word(&cell.html).max(4. * BODY).min(length);
                least[column] = least[column].max(word);
            }
        }
        let pad = 2. * PAD_ALONG * BODY;
        let room = along - pad * columns as f32;
        let widths = column_widths(&lengths, &least, room).ok_or(
            "表が紙面の幅に収まりません。列を減らすか、文字を小さくするか、用紙を横にしてください。",
        )?;
        let mut edges = vec![0.];
        for width in &widths {
            edges.push(edges[edges.len() - 1] + width + pad);
        }
        let row = |cells: &Vec<Text>, bold: bool| -> Result<Row, String> {
            let cells: Vec<_> = cells
                .iter()
                .enumerate()
                .map(|(column, cell)| compose(cell, bold, table.align[column], widths[column]))
                .collect::<Result<_, _>>()?;
            let tallest = cells
                .iter()
                .map(|cell| across(&cell.chapter, options.vertical))
                .fold(0., f32::max);
            Ok(Row {
                cells,
                extent: tallest + 2. * PAD_ACROSS * BODY,
            })
        };
        Ok(Self {
            header: header.map(|cells| row(cells, true)).transpose()?,
            rows: rows
                .iter()
                .map(|cells| row(cells, false))
                .collect::<Result<_, _>>()?,
            narrow: least.iter().sum::<f32>() > room,
            edges,
        })
    }

    /// ページの境目で分けない行のまとまり。小さな表は全体を、大きな表は最初と最後の二行ずつを離さない。
    fn groups(&self, room: f32) -> Vec<(usize, usize)> {
        let count = self.rows.len();
        let extent = |first: usize, end: usize| {
            let header = self.header.as_ref().map_or(0., |row| row.extent);
            let rows: f32 = self.rows[first..end].iter().map(|row| row.extent).sum();
            (header + rows) * TABLE_SCALE + 2. * SPACE * BODY
        };
        if extent(0, count) < room * WHOLE_TABLE {
            return vec![(0, count)];
        }
        let mut groups = vec![];
        let mut first = 0;
        while first < count {
            let pair = first == 0 || first + 2 == count;
            let end = (first + 1 + usize::from(pair)).min(count);
            let end = if extent(first, end) > room {
                first + 1
            } else {
                end
            };
            groups.push((first, end));
            first = end;
        }
        groups
    }
}

impl<'a> Blocks<'a> {
    pub fn new(
        insets: &[Inset],
        fonts: &Fonts,
        options: &'a Options,
        pictures: &Pictures,
        viewport: ViewportSpec,
    ) -> Result<Self, String> {
        let (along, room) = sides(options.vertical, viewport.width, viewport.height);
        let mut blocks = Self {
            options,
            grids: vec![],
            figures: vec![],
            graphs: vec![],
            viewport,
            order: vec![],
        };
        for (place, inset) in insets.iter().enumerate() {
            match inset {
                Inset::Table(table) => {
                    let content = Grid::new(table, fonts, options, along / TABLE_SCALE)?;
                    let tallest = content.rows.iter().map(|row| row.extent).fold(0., f32::max);
                    let header = content.header.as_ref().map_or(0., |row| row.extent);
                    if (tallest + header) * TABLE_SCALE + 2. * SPACE * BODY > room {
                        return Err("表の一つの行が、一ページに収まりません。セルの文章を短くするか、行を分けてください。".into());
                    }
                    // 見出しは最初の行と同じまとまりにして、見出しだけがページの最後に残るのを防ぐ。
                    let with_header = content.header.is_some();
                    for (first, end) in content.groups(room) {
                        let block = Block::Rows {
                            grid: blocks.grids.len(),
                            first,
                            end,
                            with_header: with_header && first == 0,
                        };
                        blocks.order.push((place, block));
                    }
                    blocks.grids.push(content);
                }
                Inset::Chart(chart) => {
                    let graph = Graph::new(chart, fonts, options, (along, room))?;
                    blocks
                        .order
                        .push((place, Block::Graph(blocks.graphs.len())));
                    blocks.graphs.push(graph);
                }
                Inset::Figure(images) => {
                    let figure = Figure::new(images, fonts, options, pictures, (along, room))?;
                    blocks
                        .order
                        .push((place, Block::Figure(blocks.figures.len())));
                    blocks.figures.push(figure);
                }
            }
        }
        Ok(blocks)
    }

    /// まとまりの、行の進む向きの長さ。前後の空きを含む。
    fn extent(&self, block: Block) -> f32 {
        let (grid, first, end, with_header) = match block {
            Block::Figure(index) => return self.figures[index].extent,
            Block::Graph(index) => {
                let graph = &self.graphs[index];
                return graph.lead + graph.across + 2. * SPACE * BODY;
            }
            Block::Rows {
                grid,
                first,
                end,
                with_header,
            } => (&self.grids[grid], first, end, with_header),
        };
        let header = grid.header.as_ref().filter(|_| with_header);
        let rows = header.into_iter().chain(&grid.rows[first..end]);
        let edges = u8::from(first == 0) + u8::from(end == grid.rows.len());
        rows.map(|row| row.extent).sum::<f32>() * TABLE_SCALE + f32::from(edges) * SPACE * BODY
    }

    /// 本文の印を、同じ大きさの画像に置き換える。
    pub fn fill(&self, body: &str) -> String {
        let vertical = self.options.vertical;
        let along = sides(vertical, self.viewport.width, self.viewport.height).0;
        let mut body = body.to_owned();
        for blocks in self.order.chunk_by(|a, b| a.0 == b.0) {
            let figures: String = blocks
                .iter()
                .map(|(_, block)| {
                    let size = viewport(vertical, along, self.extent(*block));
                    format!(
                        "<figure><img src=\"block\" width=\"{}\" height=\"{}\"/></figure>",
                        size.width, size.height
                    )
                })
                .collect();
            body = body.replacen(&inset_mark(blocks[0].0), &figures, 1);
        }
        body
    }

    /// ページの途中から始まる行に見出しを付ける。変えたら true を返す。
    pub fn repeat_header(&mut self, chapter: &PaginatedChapter) -> bool {
        let vertical = self.options.vertical;
        let items = chapter.layout.chunks.iter().flat_map(|chunk| &chunk.items);
        let images = items.filter_map(|item| match item {
            DisplayItem::Image { rect, .. } => Some(rect),
            _ => None,
        });
        for (rect, (_, block)) in images.zip(&mut self.order) {
            let Block::Rows {
                grid, with_header, ..
            } = block
            else {
                continue;
            };
            let leads = chapter.pages.iter().any(|page| {
                let gap = if vertical {
                    page.clip.right() - rect.right()
                } else {
                    page.clip.origin.y - rect.origin.y
                };
                gap.abs() < 0.01
            });
            if leads && !*with_header && self.grids[*grid].header.is_some() {
                *with_header = true;
                return true;
            }
        }
        false
    }

    /// 本文に出る順の番号で選んだまとまりを、画像の場所に描く。
    pub fn draw(&self, index: usize, sheet: &mut Sheet, rect: &Rect) {
        let Some(&(_, block)) = self.order.get(index) else {
            return;
        };
        let (vertical, scale) = (self.options.vertical, sheet.scale);
        // 行の始まりと、行の進む向きの始まりを紙面の位置に直す。
        let (start, begin) = if vertical {
            (
                sheet.origin.1 + rect.origin.y * scale,
                sheet.origin.0 + rect.right() * scale,
            )
        } else {
            (
                sheet.origin.0 + rect.origin.x * scale,
                sheet.origin.1 + rect.origin.y * scale,
            )
        };
        let point = |along: f32, across: f32| {
            if vertical {
                (begin - across, start + along)
            } else {
                (start + along, begin + across)
            }
        };
        match block {
            Block::Rows {
                grid,
                first,
                end,
                with_header,
            } => self.draw_rows(&self.grids[grid], first..end, with_header, sheet, &point),
            Block::Graph(index) => self.draw_graph(&self.graphs[index], sheet, &point),
            Block::Figure(index) => self.draw_figure(&self.figures[index], sheet, &point),
        }
    }

    fn draw_graph(&self, graph: &Graph, sheet: &mut Sheet, point: &dyn Fn(f32, f32) -> (f32, f32)) {
        let (vertical, scale) = (self.options.vertical, sheet.scale);
        let begin = SPACE * BODY;
        if let Some(title) = &graph.title {
            let corner = point(graph.start * scale, begin * scale);
            sheet.origins = Some(title.origins.clone());
            sheet.place(&title.chapter, corner, scale * TABLE_SCALE, self.options);
            sheet.origins = None;
        }
        let (along, across) = (graph.along * scale, graph.across * scale);
        let (x, y) = point(graph.start * scale, (begin + graph.lead) * scale);
        let rect = if vertical {
            [x - across, y, across, along]
        } else {
            [x, y, along, across]
        };
        sheet.picture(PlacedImage {
            key: None,
            name: String::new(),
            rect,
            place: graph.place,
            full: graph.full * scale,
            chart: true,
            cropped: false,
            raised: false,
        });
        // 文字を置くと座標の原点が変わるので、最後に戻す。
        let kept = (sheet.origin, sheet.scale);
        let size = LABEL_SCALE * BODY * scale;
        graph.drawing.draw(sheet, (rect[0], rect[1]), size);
        (sheet.origin, sheet.scale) = kept;
    }

    fn draw_figure(
        &self,
        figure: &Figure,
        sheet: &mut Sheet,
        point: &dyn Fn(f32, f32) -> (f32, f32),
    ) {
        let (vertical, scale) = (self.options.vertical, sheet.scale);
        for picture in &figure.pictures {
            let begin = SPACE * BODY;
            let (along, across) = (picture.along * scale, picture.across * scale);
            let (x, y) = point(picture.start * scale, begin * scale);
            let rect = if vertical {
                [x - across, y, across, along]
            } else {
                [x, y, along, across]
            };
            sheet.picture(PlacedImage {
                key: picture.key.clone(),
                name: picture.name.clone(),
                rect,
                place: picture.place,
                full: picture.full * scale,
                chart: false,
                cropped: false,
                raised: false,
            });
            let Some(caption) = &picture.caption else {
                continue;
            };
            // 説明は、画像の中央にそろえる。
            let page = caption.chapter.pages.first().map(|page| page.clip.size);
            let room = page.map_or(0., |size| sides(vertical, size.width, size.height).0);
            let start = picture.start + (picture.along - room * CAPTION_SCALE) / 2.;
            let below = begin + picture.across + CAPTION_GAP * BODY;
            let corner = point(start * scale, below * scale);
            sheet.origins = Some(caption.origins.clone());
            sheet.place(
                &caption.chapter,
                corner,
                scale * CAPTION_SCALE,
                self.options,
            );
        }
    }

    fn draw_rows(
        &self,
        grid: &Grid,
        body: std::ops::Range<usize>,
        with_header: bool,
        sheet: &mut Sheet,
        point: &dyn Fn(f32, f32) -> (f32, f32),
    ) {
        let (vertical, scale) = (self.options.vertical, sheet.scale);
        sheet.page.narrow_table |= grid.narrow && body.start == 0;
        let unit = scale * TABLE_SCALE;
        let length = grid.edges[grid.edges.len() - 1] * unit;
        let accent = self.options.accent_ink();
        let line = |sheet: &mut Sheet, across: f32, weight: f32| {
            let (x, y) = point(0., across);
            let rect = if vertical {
                [x - weight / 2., y, weight, length]
            } else {
                [x, y - weight / 2., length, weight]
            };
            sheet.page.rules.push((rect, accent));
        };
        let mut position = if body.start == 0 {
            SPACE * BODY * scale
        } else {
            0.
        };
        let header = grid.header.as_ref().filter(|_| with_header);
        if let Some(header) = header.filter(|_| self.options.filled_header) {
            let (x, y) = point(0., position);
            let thick = header.extent * unit;
            let rect = if vertical {
                [x - thick, y, thick, length]
            } else {
                [x, y, length, thick]
            };
            sheet.page.rules.push((rect, accent));
        }
        if body.start == 0 || header.is_some() {
            line(sheet, position, EDGE);
        }
        let rows = header.map(|row| (row, HEADER)).into_iter();
        let body = body.map(|index| {
            let last = index + 1 == grid.rows.len();
            (&grid.rows[index], if last { EDGE } else { INNER })
        });
        for (row, weight) in rows.chain(body) {
            for (cell, edge) in row.cells.iter().zip(&grid.edges) {
                let corner = point(
                    (edge + PAD_ALONG * BODY) * unit,
                    position + PAD_ACROSS * BODY * unit,
                );
                // 見出しの行は、ページごとに繰り返し描く。
                cell.origins.restart();
                sheet.origins = Some(cell.origins.clone());
                sheet.place(&cell.chapter, corner, unit, self.options);
            }
            position += row.extent * unit;
            line(sheet, position, weight);
        }
    }
}
