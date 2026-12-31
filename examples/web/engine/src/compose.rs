//! 文章と設定から、ページごとの字形の位置を決める。画面と PDF は、この結果だけを使って描く。

use std::collections::HashMap;

use pine_core::display_list::DisplayItem;
use pine_core::geometry::Rect;
use pine_core::import::{DocumentAdapter, XhtmlAdapter};
use pine_core::layout::{LayoutEngine, ViewportSpec};
use pine_core::pagination::PaginatedChapter;
use pine_core::style::{ResolvedStyle, WritingMode};
use serde::Deserialize;

use crate::block::Blocks;
use crate::markup::{self, Align};
use crate::picture::Pictures;
use crate::text::{Faces, Shaped};

const POINTS_PER_MM: f32 = 72. / 25.4;
/// pine-core の CSS は文字の大きさを 12〜32 に限る。印刷では小さい文字も使うので、
/// 本文を常にこの大きさで組み、紙面に置くときに拡大または縮小する。
pub(crate) const BODY: f32 = 16.;
/// 段と段の間。本文の文字の大きさに対する倍率。
const COLUMN_GAP: f32 = 2.;
/// 区切りの線の太さ。
const RULE: f32 = 0.4;
/// 横書きの文字の、行の中央から基線までの距離。
const BASELINE: f32 = 0.38;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Options {
    pub text: String,
    pub vertical: bool,
    /// 紙面の寸法と余白は mm、文字の大きさは pt。
    pub width: f32,
    pub height: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_side: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub columns: usize,
    pub sans: bool,
    pub sans_headings: bool,
    pub justify: bool,
    pub indent: bool,
    pub proportional: bool,
    pub hanging: bool,
    pub page_numbers: bool,
    /// 見出しの色。色の名前か `#rrggbb` で指定する。
    pub heading_color: Option<String>,
    /// 原稿に書いた画像の名前と、読み込んだ画像の識別子。
    pub images: HashMap<String, String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            text: String::new(),
            vertical: true,
            width: 148.,
            height: 210.,
            margin_top: 20.,
            margin_bottom: 20.,
            margin_side: 18.,
            font_size: 10.,
            line_height: 1.75,
            columns: 1,
            sans: false,
            sans_headings: false,
            justify: true,
            indent: true,
            proportional: false,
            hanging: false,
            page_numbers: true,
            heading_color: None,
            images: HashMap::new(),
        }
    }
}

/// 紙面に置いた一つの字形。位置は紙面の左上から測った pt。
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub face: usize,
    pub glyph: u32,
    pub x: f32,
    pub y: f32,
    pub size: f32,
    /// 右に 90 度倒す。
    pub sideways: bool,
    /// 赤、緑、青。
    pub color: [u8; 3],
    pub text: String,
}

/// 紙面に置いた画像。
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedImage {
    /// 読み込んだ画像の識別子。見つからなければ None とし、枠だけを描く。
    pub key: Option<String>,
    pub name: String,
    /// 左、上、幅、高さ。
    pub rect: [f32; 4],
}

#[derive(Debug, Default)]
pub struct Page {
    pub glyphs: Vec<Placed>,
    /// 区切りの線。左、上、幅、高さ。
    pub rules: Vec<[f32; 4]>,
    pub images: Vec<PlacedImage>,
    /// 本文が占める割合。0 から 1。
    pub fill: f32,
    /// 行の幅に収まらない文字。
    pub overflow: Vec<String>,
    /// 列が狭く、語の途中で改行した表がある。
    pub narrow_table: bool,
    /// 段の最後に残り、続く本文と離れた見出し。
    pub stranded: Vec<String>,
}

#[derive(Debug)]
pub struct Composed {
    pub width: f32,
    pub height: f32,
    pub title: Option<String>,
    pub pages: Vec<Page>,
    /// 書体に字形がない文字。
    pub missing: Vec<char>,
}

impl Composed {
    /// 読み込まれていない画像の名前。
    pub fn missing_images(&self) -> Vec<&str> {
        let images = self.pages.iter().flat_map(|page| &page.images);
        let mut names: Vec<_> = images
            .filter(|image| image.key.is_none())
            .map(|image| image.name.as_str())
            .collect();
        names.dedup();
        names
    }
}

/// 一行の中の一文字が占める枠の中央。傍点を付けるために使う。
struct Cell {
    x: f32,
    y: f32,
    size: f32,
    mark: bool,
    color: [u8; 3],
}

pub(crate) struct Sheet<'a> {
    faces: &'a Faces,
    pub page: Page,
    cells: Vec<Cell>,
    missing: &'a mut std::collections::BTreeSet<char>,
    /// 組版の座標の原点を紙面に置く位置（pt）と、組版の 1 が表す長さ（pt）。
    pub origin: (f32, f32),
    pub scale: f32,
    /// これから置く字形の色。
    color: [u8; 3],
}

fn ink(style: &ResolvedStyle) -> [u8; 3] {
    let [red, green, blue, _] = style.color_rgba.to_be_bytes();
    [red, green, blue]
}

impl Sheet<'_> {
    #[allow(clippy::too_many_arguments)]
    fn put(
        &mut self,
        face: usize,
        text: &str,
        glyph: &Shaped,
        x: f32,
        y: f32,
        size: f32,
        sideways: bool,
    ) {
        let text = &text[glyph.at..glyph.end];
        if glyph.id == 0 {
            self.missing
                .extend(text.chars().filter(|c| !c.is_whitespace()));
        }
        let (dx, dy) = if sideways {
            (glyph.y, glyph.x)
        } else {
            (glyph.x, -glyph.y)
        };
        self.page.glyphs.push(Placed {
            face,
            glyph: glyph.id,
            x: self.origin.0 + (x + dx * size) * self.scale,
            y: self.origin.1 + (y + dy * size) * self.scale,
            size: size * self.scale,
            sideways,
            color: self.color,
            text: text.into(),
        });
    }

    fn run(&mut self, text: &str, rect: &Rect, style: &ResolvedStyle) {
        let index = Faces::index(style);
        let Some(face) = self.faces.get(index) else {
            return;
        };
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let size = style.font_size;
        let (center_x, center_y) = center(rect);
        let mut pen = 0.;
        for (_, part, upright) in face.runs(text, vertical) {
            for glyph in face.shape(part, upright, None) {
                let advance = glyph.advance * size;
                let (x, y) = match (vertical, upright) {
                    (true, true) => (center_x, rect.origin.y + pen),
                    (true, false) => (center_x - BASELINE * size, rect.origin.y + pen),
                    _ => (rect.origin.x + pen, center_y + BASELINE * size),
                };
                self.put(index, part, &glyph, x, y, size, vertical && !upright);
                let c = part[glyph.at..].chars().next().unwrap_or(' ');
                let middle = pen + advance / 2.;
                self.cells.push(Cell {
                    x: if vertical {
                        center_x
                    } else {
                        rect.origin.x + middle
                    },
                    y: if vertical {
                        rect.origin.y + middle
                    } else {
                        center_y
                    },
                    size,
                    color: self.color,
                    mark: c.is_alphanumeric() || matches!(c, 'ー' | '々' | '〇'),
                });
                pen += advance;
            }
        }
    }

    /// 読みの各文字は、等分した枠の中央に置く。
    fn ruby(&mut self, text: &str, rect: &Rect, style: &ResolvedStyle) {
        let index = Faces::index(style);
        let Some(face) = self.faces.get(index) else {
            return;
        };
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let (long, thick) = if vertical {
            (rect.size.height, rect.size.width)
        } else {
            (rect.size.width, rect.size.height)
        };
        let count = text.chars().count().max(1) as f32;
        let size = thick.min(long / count);
        let (center_x, center_y) = center(rect);
        for (start, part, upright) in face.runs(text, vertical) {
            for glyph in face.shape(part, upright, None) {
                let order = text[..start + glyph.at].chars().count() as f32;
                let at = long * (order + 0.5) / count - glyph.advance * size / 2.;
                let (x, y) = match (vertical, upright) {
                    (true, true) => (center_x, rect.origin.y + at),
                    (true, false) => (center_x - BASELINE * size, rect.origin.y + at),
                    _ => (rect.origin.x + at, center_y + BASELINE * size),
                };
                self.put(index, part, &glyph, x, y, size, vertical && !upright);
            }
        }
    }

    /// 縦中横は半角幅の字形を使い、枠の中央にそろえる。
    fn together(&mut self, text: &str, rect: &Rect, style: &ResolvedStyle) {
        if style.writing_mode == WritingMode::HorizontalTb {
            return self.run(text, rect, style);
        }
        let index = Faces::index(style);
        let Some(face) = self.faces.get(index) else {
            return;
        };
        let size = style.font_size;
        let glyphs = face.shape(text, false, (text.len() > 1).then_some(b"hwid"));
        let width: f32 = glyphs.iter().map(|glyph| glyph.advance).sum::<f32>() * size;
        let (center_x, center_y) = center(rect);
        let mut x = center_x - width / 2.;
        for glyph in &glyphs {
            self.put(
                index,
                text,
                glyph,
                x,
                center_y + BASELINE * size,
                size,
                false,
            );
            x += glyph.advance * size;
        }
    }

    /// 傍点は、縦書きではゴマ点を右に、横書きでは黒丸を上に、一文字ずつ付ける。
    fn emphasis(&mut self, rect: &Rect, face: usize, vertical: bool) {
        let mark = if vertical { "﹅" } else { "•" };
        let Some(shape) = self
            .faces
            .get(face)
            .map(|face| face.shape(mark, false, None))
        else {
            return;
        };
        let Some(glyph) = shape.first().filter(|glyph| glyph.id != 0) else {
            return;
        };
        let targets: Vec<_> = self
            .cells
            .iter()
            .filter(|cell| {
                // 前の行の文字に付けないよう、行の端より内側にある文字だけを選ぶ。
                let (along, start, length, inside) = if vertical {
                    (
                        cell.y,
                        rect.origin.y,
                        rect.size.height,
                        rect.origin.x - cell.x,
                    )
                } else {
                    (
                        cell.x,
                        rect.origin.x,
                        rect.size.width,
                        cell.y - rect.bottom(),
                    )
                };
                cell.mark
                    && along > start
                    && along < start + length
                    && (0. ..cell.size * 1.5).contains(&inside)
            })
            .map(|cell| (cell.x, cell.y, cell.size, cell.color))
            .collect();
        for (x, y, size, color) in targets {
            self.color = color;
            let small = size * 0.5;
            let (x, y) = if vertical {
                (x + size * 0.72, y)
            } else {
                (x, y - size * 0.72)
            };
            self.put(
                face,
                mark,
                glyph,
                x - glyph.advance * small / 2.,
                y + BASELINE * small,
                small,
                false,
            );
            // 傍点は本文の文字ではないので、PDF から取り出す文章に含めない。
            if let Some(last) = self.page.glyphs.last_mut() {
                last.text.clear();
            }
        }
    }
}

impl Sheet<'_> {
    pub fn item(&mut self, item: &DisplayItem, options: &Options) {
        let scale = self.scale;
        let rect = match item {
            DisplayItem::TextRun { rect, .. }
            | DisplayItem::TateChuYoko { rect, .. }
            | DisplayItem::Rule { rect, .. }
            | DisplayItem::Decoration { rect, .. } => rect,
            DisplayItem::RubyText { base_rect, .. } => base_rect,
            _ => return,
        };
        let (x, y) = center(rect);
        if let DisplayItem::TextRun { style, .. }
        | DisplayItem::TateChuYoko { style, .. }
        | DisplayItem::RubyText { style, .. } = item
        {
            self.color = ink(style);
        }
        match item {
            DisplayItem::TextRun { text, style, .. } => self.run(text, rect, style),
            DisplayItem::TateChuYoko { text, style, .. } => self.together(text, rect, style),
            DisplayItem::RubyText {
                ruby_text,
                ruby_rect,
                style,
                ..
            } => self.ruby(ruby_text, ruby_rect, style),
            DisplayItem::Decoration { .. } => {
                self.emphasis(rect, 2 * usize::from(options.sans), options.vertical)
            }
            DisplayItem::Rule { .. } => {
                // 枠の中央に細い線を引く。
                let (x, y) = (self.origin.0 + x * scale, self.origin.1 + y * scale);
                self.page.rules.push(if options.vertical {
                    let length = rect.size.height * scale;
                    [x - RULE / 2., y - length / 2., RULE, length]
                } else {
                    let length = rect.size.width * scale;
                    [x - length / 2., y - RULE / 2., length, RULE]
                });
            }
            _ => {}
        }
    }

    /// 箇条書きの記号を、項目の一行目の文章の前に置く。`line` は一行目にある文字の枠。
    fn marker(&mut self, item: &markup::Item, line: &Rect, style: &ResolvedStyle) {
        let mut style = style.clone();
        (style.font_weight, style.color_rgba) = (400, 0x0000_00ff);
        self.color = ink(&style);
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let size = style.font_size;
        let end = item.indent * size;
        let place = |start: f32, length: f32| {
            if vertical {
                Rect::new(line.origin.x, start, line.size.width, length)
            } else {
                Rect::new(start, line.origin.y, length, line.size.height)
            }
        };
        let Some(number) = item.number else {
            let mark = if item.level.is_multiple_of(2) {
                "・"
            } else {
                "◦"
            };
            let length = self.length(mark, &style);
            return self.run(mark, &place(end - (size + length) / 2., length), &style);
        };
        let digits = number.to_string();
        if vertical && digits.len() <= 2 {
            return self.together(&digits, &place(end - size * 1.4, size), &style);
        }
        let text = format!("{digits}.");
        let length = self.length(&text, &style);
        self.run(&text, &place(end - size * 0.4 - length, length), &style);
    }

    fn length(&self, text: &str, style: &ResolvedStyle) -> f32 {
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let face = self.faces.get(Faces::index(style));
        face.map_or(0., |face| {
            let runs = face.runs(text, vertical).into_iter();
            let glyphs = runs.flat_map(|(_, part, upright)| face.shape(part, upright, None));
            glyphs.map(|glyph| glyph.advance).sum::<f32>() * style.font_size
        })
    }

    /// 画像を置く。見つからない画像の場所は、枠の線で示す。
    pub fn picture(&mut self, key: Option<&str>, name: &str, rect: [f32; 4]) {
        let [x, y, width, height] = rect;
        if key.is_none() {
            self.page.rules.extend([
                [x, y, width, RULE],
                [x, y + height - RULE, width, RULE],
                [x, y, RULE, height],
                [x + width - RULE, y, RULE, height],
            ]);
        }
        self.page.images.push(PlacedImage {
            key: key.map(String::from),
            name: name.into(),
            rect,
        });
    }

    /// 別に組んだ紙面を、右上（縦書き）または左上（横書き）を合わせて置く。
    pub fn place(
        &mut self,
        chapter: &PaginatedChapter,
        corner: (f32, f32),
        scale: f32,
        options: &Options,
    ) {
        let Some(page) = chapter.pages.first() else {
            return;
        };
        let clip = page.clip;
        let edge = if options.vertical {
            clip.right()
        } else {
            clip.origin.x
        };
        let origin = (corner.0 - edge * scale, corner.1 - clip.origin.y * scale);
        let before = (self.origin, self.scale, std::mem::take(&mut self.cells));
        (self.origin, self.scale) = (origin, scale);
        for item in chapter.layout.chunks.iter().flat_map(|chunk| &chunk.items) {
            self.item(item, options);
        }
        (self.origin, self.scale, self.cells) = before;
    }
}

fn center(rect: &Rect) -> (f32, f32) {
    (
        rect.origin.x + rect.size.width / 2.,
        rect.origin.y + rect.size.height / 2.,
    )
}

fn family(sans: bool) -> &'static str {
    if sans {
        "sans"
    } else {
        "serif"
    }
}

/// 表のセルを組む書式。
pub(crate) fn cell_stylesheet(options: &Options, bold: bool, align: Align, body: &str) -> String {
    format!(
        "<html><head><style>\
         body{{writing-mode:{mode};font-family:{family};font-size:{BODY}px;line-height:1.5;\
         font-weight:{weight};text-align:{align};text-autospace:normal;word-break:keep-all;\
         --pine-first-bracket:flush;--pine-wrap-bracket:flush}}\
         </style></head><body><p>{body}</p></body></html>",
        mode = writing_mode(options),
        family = family(options.sans),
        weight = if bold { "bold" } else { "normal" },
        align = match align {
            Align::Start => "start",
            Align::Center => "center",
            Align::End => "end",
        },
    )
}

fn writing_mode(options: &Options) -> &'static str {
    if options.vertical {
        "vertical-rl"
    } else {
        "horizontal-tb"
    }
}

fn stylesheet(options: &Options, body: &str) -> String {
    format!(
        "<html><head><style>\
         body{{writing-mode:{mode};font-family:{family};font-size:{BODY}px;line-height:{line};\
         text-align:{align};text-indent:{indent}em;hanging-punctuation:{hanging};\
         text-autospace:normal;word-break:keep-all;\
         --pine-first-bracket:{bracket};--pine-wrap-bracket:flush;\
         font-feature-settings:{features}}}\
         h1,h2,h3{{font-family:{heading};font-weight:bold;color:{color};text-indent:0;text-align:start}}\
         h1{{font-size:1.7em;line-height:1.5;margin-block-start:1em;margin-block-end:1em}}\
         h2{{font-size:1.25em;margin-block-start:1.2em;margin-block-end:.4em}}\
         h3{{font-size:1em;margin-block-start:.8em}}\
         </style></head><body>{body}</body></html>",
        mode = writing_mode(options),
        family = family(options.sans),
        heading = family(options.sans || options.sans_headings),
        line = options.line_height,
        color = heading_color(options).unwrap_or_else(|| "#000000".into()),
        align = if options.justify { "justify" } else { "start" },
        indent = u8::from(options.indent),
        bracket = if options.indent {
            "half-width"
        } else {
            "flush"
        },
        hanging = if options.hanging { "allow-end" } else { "none" },
        features = if options.proportional {
            "\"palt\",\"vpal\""
        } else {
            "normal"
        },
    )
}

fn heading_color(options: &Options) -> Option<String> {
    options.heading_color.as_deref().and_then(markup::color)
}

/// `open` で始まり `close` で終わる要素の、文字数で数えた範囲。
fn elements(html: &str, open: &str, close: &str) -> Vec<std::ops::Range<u32>> {
    let (mut found, mut at, mut count) = (vec![], 0, 0);
    let mut advance = |to: usize| {
        count += html[at..to].chars().count() as u32;
        at = to;
        count
    };
    for (start, _) in html.match_indices(open) {
        let end = html[start..]
            .find(close)
            .map_or(html.len(), |end| start + end);
        let start = advance(start);
        found.push(start..advance(end));
    }
    found
}

fn page_number_size(options: &Options) -> f32 {
    (options.font_size * 0.85).clamp(6., 12.)
}

pub fn compose(options: &Options, faces: &Faces, pictures: &Pictures) -> Result<Composed, String> {
    let range = |value: f32, low: f32, high: f32, name: &str| {
        if (low..=high).contains(&value) {
            Ok(())
        } else {
            Err(format!("{name}は {low}〜{high} の範囲で指定してください。"))
        }
    };
    range(options.width, 50., 600., "用紙の幅")?;
    range(options.height, 50., 600., "用紙の高さ")?;
    range(options.font_size, 5., 40., "文字の大きさ")?;
    range(options.line_height, 1.5, 2.5, "行送り")?;
    range(options.columns as f32, 1., 4., "段数")?;
    for margin in [
        options.margin_top,
        options.margin_bottom,
        options.margin_side,
    ] {
        range(margin, 0., 200., "余白")?;
    }
    // 番号が本文に重なったり、用紙の端で切れたりしない余白を求める。
    let needed = (page_number_size(options) * 1.5 / POINTS_PER_MM).ceil();
    if options.page_numbers && options.margin_bottom < needed {
        return Err(format!(
            "ページ番号を付けるには、下の余白を {needed} mm 以上にしてください。"
        ));
    }
    let (width, height) = (
        options.width * POINTS_PER_MM,
        options.height * POINTS_PER_MM,
    );
    let (left, top) = (
        options.margin_side * POINTS_PER_MM,
        options.margin_top * POINTS_PER_MM,
    );
    let inner_width = width - 2. * left;
    let inner_height = height - top - options.margin_bottom * POINTS_PER_MM;
    let columns = options.columns as f32;
    // 一行に 5 字、ページに 3 行は入る大きさを求める。
    let along = if options.vertical {
        inner_height
    } else {
        inner_width
    };
    let across = if options.vertical {
        inner_width
    } else {
        inner_height
    };
    if (along - COLUMN_GAP * (columns - 1.) * options.font_size) / columns < 5. * options.font_size
        || across < 3. * options.font_size * options.line_height
    {
        return Err(
            "文字を置く場所が足りません。余白、文字の大きさ、段数を小さくしてください。".into(),
        );
    }

    if options.heading_color.is_some() && heading_color(options).is_none() {
        return Err(
            "見出しの色は、赤、青などの名前か #0b5d4e のような形で指定してください。".into(),
        );
    }
    let scale = options.font_size / BODY;
    // 段の一つずつを、pine-core には一ページとして組ませる。
    let gap = COLUMN_GAP * BODY;
    let column = (along / scale - gap * (columns - 1.)) / columns;
    let document = markup::parse(
        &options.text,
        options.vertical,
        options.indent,
        column / BODY,
    );
    let mut composed = Composed {
        width,
        height,
        title: document.title,
        pages: vec![],
        missing: vec![],
    };
    if document.body.is_empty() {
        composed.pages.push(Page::default());
        return Ok(composed);
    }
    let failed =
        |error: pine_core::error::PineCoreError| format!("組版できませんでした（{error}）。");
    let viewport = if options.vertical {
        ViewportSpec {
            width: inner_width / scale,
            height: column,
        }
    } else {
        ViewportSpec {
            width: column,
            height: inner_height / scale,
        }
    };
    let mut blocks = Blocks::new(&document.insets, faces, options, pictures, viewport)?;
    let (chapter, html) = loop {
        let body = blocks.fill(&document.body);
        let html = stylesheet(options, &body);
        let publication = XhtmlAdapter.import(&html).map_err(failed)?;
        let chapter = LayoutEngine::new(faces)
            .layout_chapter(&publication, viewport)
            .map_err(failed)?;
        // 見出しを繰り返すと後ろのページだけが変わるので、前から一か所ずつ決めれば必ず終わる。
        if !blocks.repeat_header(&chapter) {
            break (chapter, html);
        }
    };
    let mut missing = Default::default();
    let body_face = 2 * usize::from(options.sans);
    let items: Vec<_> = chapter
        .layout
        .chunks
        .iter()
        .flat_map(|chunk| &chunk.items)
        .collect();
    let images: Vec<_> = items
        .iter()
        .copied()
        .filter(|item| matches!(item, DisplayItem::Image { .. }))
        .collect();
    // 各項目で最初に組まれたものは一行目にあるので、記号の行の位置に使う。
    let mut markers = HashMap::new();
    for (item, range) in document
        .items
        .iter()
        .zip(elements(&html, markup::ITEM, "</p>"))
    {
        let first = items
            .iter()
            .position(|item| range.contains(&item.source().start));
        markers.extend(first.map(|first| (first, item)));
    }
    let mut titles: Vec<_> = ["1", "2", "3"]
        .iter()
        .flat_map(|level| elements(&html, &format!("<h{level}>"), &format!("</h{level}>")))
        .collect();
    titles.sort_unstable_by_key(|range| range.start);
    let is_title = |item: &DisplayItem| {
        let at = item.source().start;
        let next = titles.partition_point(|range| range.end <= at);
        titles.get(next).is_some_and(|range| range.contains(&at))
    };
    for (number, columns_of_page) in chapter.pages.chunks(options.columns).enumerate() {
        let mut sheet = Sheet {
            faces,
            page: Page::default(),
            cells: vec![],
            missing: &mut missing,
            origin: (0., 0.),
            scale,
            color: [0; 3],
        };
        for (position, page) in columns_of_page.iter().enumerate() {
            let shift = (column + gap) * position as f32 * scale;
            // 縦書きは右端から、横書きは上端から詰める。
            sheet.page.fill += if options.vertical {
                page.clip.size.width / viewport.width
            } else {
                page.clip.size.height / viewport.height
            } / columns;
            let last_column = number * options.columns + position + 1 == chapter.pages.len();
            let mut heading: Option<String> = None;
            sheet.origin = if options.vertical {
                (
                    left + inner_width - page.clip.right() * scale,
                    top + shift - page.clip.origin.y * scale,
                )
            } else {
                (
                    left + shift - page.clip.origin.x * scale,
                    top - page.clip.origin.y * scale,
                )
            };
            for (order, item) in items.iter().enumerate() {
                let rect = match item {
                    DisplayItem::TextRun { rect, .. }
                    | DisplayItem::TateChuYoko { rect, .. }
                    | DisplayItem::Rule { rect, .. }
                    | DisplayItem::Image { rect, .. }
                    | DisplayItem::Decoration { rect, .. } => rect,
                    // ルビはページの端の外に出ることがあるので、親文字の位置でページを決める。
                    DisplayItem::RubyText { base_rect, .. } => base_rect,
                    _ => continue,
                };
                let (x, y) = center(rect);
                let inside = if options.vertical {
                    x >= page.clip.origin.x && x < page.clip.right()
                } else {
                    y >= page.clip.origin.y && y < page.clip.bottom()
                };
                if !inside {
                    continue;
                }
                if let DisplayItem::TextRun { text, style, .. }
                | DisplayItem::TateChuYoko { text, style, .. } = item
                {
                    if let Some(marker) = markers.get(&order) {
                        sheet.marker(marker, rect, style);
                    }
                    let (end, limit) = if options.vertical {
                        (rect.bottom(), viewport.height)
                    } else {
                        (rect.right(), viewport.width)
                    };
                    // 行末の句読点の空きと、ぶら下げた句読点は、はみ出しとみなさない。
                    let allowed = BODY * if options.hanging { 1.05 } else { 0.55 };
                    if end > limit + allowed {
                        sheet.page.overflow.push(text.clone());
                    }
                    heading = if is_title(item) {
                        Some(heading.unwrap_or_default() + text)
                    } else {
                        None
                    };
                }
                match item {
                    DisplayItem::Image { rect, .. } => {
                        heading = None;
                        let index = images.iter().position(|image| std::ptr::eq(*image, *item));
                        if let Some(index) = index {
                            blocks.draw(index, &mut sheet, rect);
                        }
                    }
                    item => sheet.item(item, options),
                }
            }
            sheet.page.stranded.extend(heading.filter(|_| !last_column));
        }
        if options.page_numbers {
            let text = (number + 1).to_string();
            let glyphs = faces
                .get(body_face)
                .map(|face| face.shape(&text, false, None))
                .unwrap_or_default();
            let size = page_number_size(options);
            let advance: f32 = glyphs.iter().map(|glyph| glyph.advance).sum::<f32>() * size;
            sheet.origin = (0., 0.);
            sheet.scale = 1.;
            sheet.color = [0; 3];
            let mut x = (width - advance) / 2.;
            let y = height - options.margin_bottom * POINTS_PER_MM / 2. + BASELINE * size;
            for glyph in &glyphs {
                sheet.put(body_face, &text, glyph, x, y, size, false);
                x += glyph.advance * size;
            }
        }
        composed.pages.push(sheet.page);
    }
    composed.missing = missing.into_iter().collect();
    Ok(composed)
}
