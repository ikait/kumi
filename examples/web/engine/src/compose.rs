//! 文章と設定から、ページごとの字形の位置を決める。画面と PDF は、この結果だけを使って描く。

use std::collections::HashMap;
use std::rc::Rc;

use kumi_core::action::Action;
use kumi_core::display_list::{DisplayItem, HitKind, LayoutResult};
use kumi_core::geometry::Rect;
use kumi_core::import::{DocumentAdapter, XhtmlAdapter};
use kumi_core::layout::{LayoutEngine, ViewportSpec};
use kumi_core::pagination::PaginatedChapter;
use kumi_core::style::{ResolvedStyle, WritingMode};
use serde::Deserialize;

use crate::block::Blocks;
use crate::chart::Trouble;
use crate::frame::{Boxed, Ready};
use crate::front::{self, Contents};
use crate::markup::{self, Align, Notation, Place, Reading, Section, Sheet as Sheeted, Swatch};
use crate::picture::Pictures;
use crate::place::{self, Origins, Spot};
use crate::text::{Faces, Family, Fonts, Role, Shaped};

pub(crate) const POINTS_PER_MM: f32 = 72. / 25.4;
/// kumi-core の CSS は文字の大きさを 12〜32 に限る。印刷では小さい文字も使うので、
/// 本文を常にこの大きさで組み、紙面に置くときに拡大または縮小する。
pub(crate) const BODY: f32 = 16.;
/// 段と段の間。本文の文字の大きさに対する倍率。
const COLUMN_GAP: f32 = 2.;
/// 区切りの線の太さ。
const RULE: f32 = 0.4;
/// リンクの文字の、初めの色。
const LINK: [u8; 3] = [0x0b, 0x4f, 0x9e];
/// 横書きの文字の、行の中央から基線までの距離。
pub(crate) const BASELINE: f32 = 0.38;

/// 柱に入れるもの。
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum RunningHead {
    #[default]
    None,
    Title,
    Chapter,
    Both,
}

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
    /// 見出しをゴシックにする。指定しなければ、本文と同じ書体にする。
    pub sans_headings: Option<bool>,
    /// 利用者の書体のうち、使うものの番号。4 と 5 は本文の標準と太字、6 は見出し、
    /// 7 と 8 は欧文の標準と太字。字形がない文字は、同梱する書体で組む。
    pub own_fonts: Vec<usize>,
    pub justify: bool,
    pub indent: bool,
    pub proportional: bool,
    pub hanging: bool,
    pub page_numbers: bool,
    /// 文書の題名。空なら、原稿の最初の見出しを使う。表紙、柱、PDF の題名になる。
    pub title: String,
    pub cover: bool,
    /// 表紙にだけ置く。
    pub subtitle: String,
    pub author: String,
    pub date: String,
    pub contents: bool,
    /// 目次に載せる見出しの段階の数。
    pub contents_depth: usize,
    pub chapter_breaks: bool,
    pub running_head: RunningHead,
    /// 左右のページを一組とし、柱とページ番号を外側に、とじしろを内側に置く。
    pub facing: bool,
    /// とじる側の余白に加える幅（mm）。
    pub gutter: f32,
    /// 見出しの色。色の名前か `#rrggbb` で指定する。
    pub heading_color: Option<String>,
    pub text_color: Option<String>,
    /// 表の罫線、箇条書きの記号、区切りの線の色。
    pub accent_color: Option<String>,
    /// 表の見出しの行を `accent_color` で塗る。
    pub filled_header: bool,
    /// 原稿と設定の中で、名前で使える色。
    pub colors: Vec<Swatch>,
    /// 原稿と紙面の文字の対応を返す。画面で直接編集するときに使う。
    pub spots: bool,
    /// 編集しているカーソルの位置。原稿の先頭からの長さを UTF-16 で数える。
    pub caret: Option<usize>,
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
            sans_headings: None,
            own_fonts: vec![],
            justify: true,
            indent: true,
            proportional: false,
            hanging: false,
            page_numbers: true,
            title: String::new(),
            cover: false,
            subtitle: String::new(),
            author: String::new(),
            date: String::new(),
            contents: false,
            contents_depth: 2,
            chapter_breaks: false,
            running_head: RunningHead::None,
            facing: false,
            gutter: 0.,
            heading_color: None,
            text_color: None,
            accent_color: None,
            filled_header: false,
            colors: vec![],
            spots: false,
            caret: None,
            images: HashMap::new(),
        }
    }
}

impl Options {
    pub(crate) fn notation(&self) -> Notation<'_> {
        Notation {
            vertical: self.vertical,
            colors: &self.colors,
            link: Some(self.link_ink()),
        }
    }

    /// リンクの文字の色。本文と見分けられるなら、表や箇条書きと同じ色にする。
    fn link_ink(&self) -> [u8; 3] {
        let accent = self.accent_color.is_some().then(|| self.accent_ink());
        let distinct = |ink: &[u8; 3]| {
            let text = self.text_ink();
            ink.iter().zip(text).any(|(&a, b)| a.abs_diff(b) > 48)
        };
        accent.filter(distinct).unwrap_or(LINK)
    }

    pub(crate) fn color(&self, value: &Option<String>) -> [u8; 3] {
        let names = Notation {
            colors: &self.colors,
            ..Notation::default()
        };
        let hex = value.as_deref().and_then(|name| names.color(name));
        let number = hex.and_then(|hex| u32::from_str_radix(&hex[1..], 16).ok());
        let [_, red, green, blue] = number.unwrap_or(0).to_be_bytes();
        [red, green, blue]
    }

    pub(crate) fn heading_ink(&self) -> [u8; 3] {
        self.color(&self.heading_color)
    }

    pub(crate) fn text_ink(&self) -> [u8; 3] {
        self.color(&self.text_color)
    }

    pub(crate) fn accent_ink(&self) -> [u8; 3] {
        self.color(&self.accent_color)
    }
}

pub(crate) fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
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
    /// 原稿の中の記述と、大きさを 100% にしたときの幅。
    pub place: Place,
    pub full: f32,
    /// 画像ではなく、原稿の数値から描いたグラフ。中身は `Page` の図形と文字にある。
    pub chart: bool,
    /// 枠と縦横の比が違うとき、枠を満たす大きさにして、はみ出す部分を切る。
    pub cropped: bool,
    /// 塗った地の上に置くので、線より後に描く。
    pub raised: bool,
}

impl PlacedImage {
    /// 画像の全体を描く場所。`cropped` なら、`rect` の外は描かない。
    pub fn drawn(&self, width: f32, height: f32) -> [f32; 4] {
        let [x, y, across, down] = self.rect;
        if !self.cropped {
            return self.rect;
        }
        let scale = (across / width).max(down / height);
        let (width, height) = (width * scale, height * scale);
        let (left, top) = ((across - width) / 2., (down - height) / 2.);
        [x + left, y + top, width, height]
    }
}

/// 図形の輪郭の一区切り。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Move(f32, f32),
    Line(f32, f32),
    /// 二つの制御点と終点。
    Curve([f32; 6]),
    Close,
}

/// 塗りつぶすか、線で描く図形。
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub steps: Vec<Step>,
    pub color: [u8; 3],
    /// 線の太さ。塗りつぶすときは None とする。
    pub stroke: Option<f32>,
}

impl Shape {
    /// SVG と Canvas が読む形で書いた輪郭。
    pub fn outline(&self) -> String {
        let steps = self.steps.iter().map(|step| match step {
            Step::Move(x, y) => format!("M{x:.2} {y:.2}"),
            Step::Line(x, y) => format!("L{x:.2} {y:.2}"),
            Step::Curve([a, b, c, d, x, y]) => {
                format!("C{a:.2} {b:.2} {c:.2} {d:.2} {x:.2} {y:.2}")
            }
            Step::Close => "Z".into(),
        });
        steps.collect()
    }
}

#[derive(Clone, Debug, Default)]
pub struct Page {
    pub glyphs: Vec<Placed>,
    /// 塗りつぶす線。左、上、幅、高さと、色。
    pub rules: Vec<([f32; 4], [u8; 3])>,
    /// 線より手前、文字より奥に描く図形。
    pub shapes: Vec<Shape>,
    pub images: Vec<PlacedImage>,
    /// 本文から離して置いた枠。
    pub boxes: Vec<Boxed>,
    /// グラフと枠の直したほうがよい点。
    pub troubles: Vec<Trouble>,
    /// 本文が占める割合。0 から 1。
    pub fill: f32,
    /// 行の幅に収まらない文字。
    pub overflow: Vec<String>,
    /// 列が狭く、語の途中で改行した表がある。
    pub narrow_table: bool,
    /// つなげられない結合の記号を書いた表がある。
    pub broken_table: bool,
    /// 段の最後に残り、続く本文と離れた見出し。
    pub stranded: Vec<String>,
    /// 紙面に出す番号。表紙と、その裏の白いページにはない。
    pub number: Option<usize>,
    /// 目次の行の場所と、その行が指す見出しの番号。
    pub links: Vec<([f32; 4], usize)>,
    /// 原稿に書いたリンクの場所と、開くページの URL。
    pub urls: Vec<([f32; 4], String)>,
    /// 本文、表、画像の説明の文字が占める場所。`Options::spots` を指定したときだけ入る。
    pub spots: Vec<Spot>,
    /// 表の場所。`Options::spots` を指定したときだけ入る。
    pub tables: Vec<Tabled>,
}

/// 紙面の上の表。ページをまたぐ表は、ページごとに分ける。
#[derive(Clone, Debug)]
pub struct Tabled {
    /// 原稿の中の始まり。
    pub start: u32,
    pub rect: [f32; 4],
    /// 表の始まりから、列の境までの長さ。最初は 0、最後は表の幅になる。
    pub edges: Vec<f32>,
    /// 表が使える幅。列の幅の割合は、これに対するもの。
    pub full: f32,
}

impl Page {
    /// 紙面に置いたものを、まとめて動かす。
    pub(crate) fn shift(&mut self, dx: f32, dy: f32) {
        let glyphs = self.glyphs.iter_mut();
        glyphs.for_each(|glyph| (glyph.x, glyph.y) = (glyph.x + dx, glyph.y + dy));
        let rects = (self.rules.iter_mut().map(|rule| &mut rule.0))
            .chain(self.images.iter_mut().map(|image| &mut image.rect))
            .chain(self.spots.iter_mut().map(|spot| &mut spot.rect))
            .chain(self.urls.iter_mut().map(|url| &mut url.0))
            .chain(self.tables.iter_mut().map(|table| &mut table.rect));
        rects.for_each(|rect| (rect[0], rect[1]) = (rect[0] + dx, rect[1] + dy));
        for step in self.shapes.iter_mut().flat_map(|shape| &mut shape.steps) {
            match step {
                Step::Move(x, y) | Step::Line(x, y) => (*x, *y) = (*x + dx, *y + dy),
                Step::Curve(points) => {
                    for pair in points.chunks_mut(2) {
                        (pair[0], pair[1]) = (pair[0] + dx, pair[1] + dy);
                    }
                }
                Step::Close => {}
            }
        }
    }

    /// 枠の中身を重ねる。
    pub(crate) fn absorb(&mut self, other: Self) {
        self.glyphs.extend(other.glyphs);
        self.rules.extend(other.rules);
        self.shapes.extend(other.shapes);
        self.images.extend(other.images);
        self.troubles.extend(other.troubles);
        self.overflow.extend(other.overflow);
        self.spots.extend(other.spots);
        self.tables.extend(other.tables);
        self.urls.extend(other.urls);
        self.narrow_table |= other.narrow_table;
        self.broken_table |= other.broken_table;
    }
}

/// 組んだ紙面の中の見出し。
#[derive(Clone, Debug, PartialEq)]
pub struct Landmark {
    pub text: String,
    /// 章の見出しを 0 とした深さ。
    pub depth: usize,
    /// 0 から数えたページと、紙面の上から見出しまでの距離。
    pub page: usize,
    pub top: f32,
    /// ページの最初にある。
    pub leads: bool,
}

#[derive(Debug)]
pub struct Composed {
    pub width: f32,
    pub height: f32,
    pub title: Option<String>,
    pub pages: Vec<Page>,
    /// 題名を除いた見出し。出る順に並ぶ。
    pub headings: Vec<Landmark>,
    /// 目次に載せる見出しがなく、目次を付けなかった。
    pub empty_contents: bool,
    /// 題名のない表紙がある。
    pub untitled_cover: bool,
    /// ページごとの、文字を置く範囲の左、上、幅、高さ。
    pub area: Vec<[f32; 4]>,
    /// 本文の最初のページの番号。0 から数える。
    pub first: usize,
    /// 書体に字形がない文字。
    pub missing: Vec<char>,
}

impl Composed {
    /// 読み込まれていない画像の名前。
    pub fn missing_images(&self) -> Vec<&str> {
        let images = self.pages.iter().flat_map(|page| &page.images);
        let mut names: Vec<_> = images
            .filter(|image| image.key.is_none() && !image.chart)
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
    pub fonts: &'a Fonts<'a>,
    pub page: Page,
    cells: Vec<Cell>,
    missing: &'a mut std::collections::BTreeSet<char>,
    /// 組版の座標の原点を紙面に置く位置（pt）と、組版の 1 が表す長さ（pt）。
    pub origin: (f32, f32),
    pub scale: f32,
    /// これから置く字形の色。
    color: [u8; 3],
    /// これから置く文字の、原稿の中の位置。本文の外の文字では None とする。
    pub origins: Option<Rc<Origins>>,
}

impl<'a> Sheet<'a> {
    pub fn new(fonts: &'a Fonts<'a>, missing: &'a mut std::collections::BTreeSet<char>) -> Self {
        Self {
            fonts,
            page: Page::default(),
            cells: vec![],
            missing,
            origin: (0., 0.),
            scale: 1.,
            color: [0; 3],
            origins: None,
        }
    }

    /// 横書きの短い文字を、本文の書体と紙面の座標で置く。
    pub fn label(&mut self, text: &str, x: f32, y: f32, size: f32, color: [u8; 3]) {
        (self.origin, self.scale, self.color) = ((0., 0.), 1., color);
        let mut x = x;
        for run in self.fonts.runs(Role::default(), text, false) {
            let Some(face) = self.fonts.get(run.face) else {
                continue;
            };
            for glyph in &face.shape(run.text, false, None) {
                self.put(run.face, run.text, glyph, x, y, size, false);
                x += glyph.advance * size;
            }
        }
    }
}

pub(crate) fn label_length(fonts: &Fonts, text: &str, size: f32) -> f32 {
    length(fonts, Role::default(), text, false) * size
}

/// 文字の大きさに対する、文章の長さ。
fn length(fonts: &Fonts, role: Role, text: &str, vertical: bool) -> f32 {
    let runs = fonts.runs(role, text, vertical).into_iter();
    let glyphs =
        runs.filter_map(|run| Some(fonts.get(run.face)?.shape(run.text, run.upright, None)));
    glyphs.flatten().map(|glyph| glyph.advance).sum()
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

    fn begin(&self, source: u32, text: &str) -> usize {
        let count = text.chars().count();
        self.origins
            .as_ref()
            .map_or(0, |origins| origins.begin(source, count))
    }

    /// 文字の範囲と、行の向きの始まりと長さから、原稿と紙面の対応を加える。
    fn spot(
        &mut self,
        chars: std::ops::Range<usize>,
        rect: &Rect,
        (start, length): (f32, f32),
        style: &ResolvedStyle,
    ) {
        let place = self
            .origins
            .as_ref()
            .and_then(|origins| origins.range(chars));
        let Some((first, end)) = place else { return };
        let (x, y) = center(rect);
        let size = style.font_size;
        let rect = if style.writing_mode == WritingMode::VerticalRl {
            [x - size / 2., rect.origin.y + start, size, length]
        } else {
            [rect.origin.x + start, y - size / 2., length, size]
        };
        self.page.spots.push(Spot {
            start: first,
            end,
            rect: [
                self.origin.0 + rect[0] * self.scale,
                self.origin.1 + rect[1] * self.scale,
                rect[2] * self.scale,
                rect[3] * self.scale,
            ],
        });
    }

    fn run(&mut self, source: u32, text: &str, rect: &Rect, style: &ResolvedStyle) {
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let size = style.font_size;
        let (center_x, center_y) = center(rect);
        let first = self.begin(source, text);
        let mut pen = 0.;
        for run in self.fonts.runs(Role::of(style), text, vertical) {
            let (index, start, part, upright) = (run.face, run.start, run.text, run.upright);
            let Some(face) = self.fonts.get(index) else {
                continue;
            };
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
                if self.origins.is_some() && glyph.end > glyph.at {
                    let first = first + text[..start + glyph.at].chars().count();
                    let count = part[glyph.at..glyph.end].chars().count();
                    self.spot(first..first + count, rect, (pen, advance), style);
                }
                pen += advance;
            }
        }
    }

    /// 読みの各文字は、等分した枠の中央に置く。
    fn ruby(&mut self, text: &str, rect: &Rect, style: &ResolvedStyle) {
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        let (long, thick) = if vertical {
            (rect.size.height, rect.size.width)
        } else {
            (rect.size.width, rect.size.height)
        };
        let count = text.chars().count().max(1) as f32;
        let size = thick.min(long / count);
        let (center_x, center_y) = center(rect);
        for run in self.fonts.runs(Role::of(style), text, vertical) {
            let (index, start, part, upright) = (run.face, run.start, run.text, run.upright);
            let Some(face) = self.fonts.get(index) else {
                continue;
            };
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
    fn together(&mut self, source: u32, text: &str, rect: &Rect, style: &ResolvedStyle) {
        if style.writing_mode == WritingMode::HorizontalTb {
            return self.run(source, text, rect, style);
        }
        // カーソルを一文字ずつ動かせるよう、行の向きの長さを文字の数で分ける。
        let count = text.chars().count().max(1);
        let each = rect.size.height / count as f32;
        let first = self.begin(source, text);
        for index in 0..count {
            let start = each * index as f32;
            self.spot(first + index..first + index + 1, rect, (start, each), style);
        }
        let half = (text.len() > 1).then_some(b"hwid");
        let mut glyphs = vec![];
        for run in self.fonts.runs(Role::of(style), text, false) {
            let Some(face) = self.fonts.get(run.face) else {
                continue;
            };
            let shaped = face.shape(run.text, false, half);
            glyphs.extend(shaped.into_iter().map(|glyph| (run.face, run.text, glyph)));
        }
        let width: f32 = glyphs.iter().map(|(.., glyph)| glyph.advance).sum();
        // 半角の字形がない書体では、行の幅からはみ出さない大きさに縮める。
        let size = style.font_size * (1.1 / width).min(1.);
        let (center_x, center_y) = center(rect);
        let mut x = center_x - width * size / 2.;
        for (face, text, glyph) in &glyphs {
            self.put(
                *face,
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
    fn emphasis(&mut self, rect: &Rect, vertical: bool) {
        let mark = if vertical { "﹅" } else { "•" };
        let fonts = self.fonts;
        let Some(run) = fonts.runs(Role::default(), mark, false).pop() else {
            return;
        };
        let face = run.face;
        let shape = fonts.get(face).map(|font| font.shape(mark, false, None));
        let shape = shape.unwrap_or_default();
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
                    && (0. ..cell.size.max(BODY) * 1.5).contains(&inside)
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
        let source = item.source().start;
        match item {
            DisplayItem::TextRun { text, style, .. } => self.run(source, text, rect, style),
            DisplayItem::TateChuYoko { text, style, .. } => {
                self.together(source, text, rect, style)
            }
            DisplayItem::RubyText {
                ruby_text,
                ruby_rect,
                style,
                ..
            } => self.ruby(ruby_text, ruby_rect, style),
            DisplayItem::Decoration { .. } => self.emphasis(rect, options.vertical),
            DisplayItem::Rule { .. } => {
                // 枠の中央に細い線を引く。
                let (x, y) = (self.origin.0 + x * scale, self.origin.1 + y * scale);
                let rect = if options.vertical {
                    let length = rect.size.height * scale;
                    [x - RULE / 2., y - length / 2., RULE, length]
                } else {
                    let length = rect.size.width * scale;
                    [x - length / 2., y - RULE / 2., length, RULE]
                };
                self.page.rules.push((rect, options.accent_ink()));
            }
            _ => {}
        }
    }

    /// 箇条書きの記号を、項目の一行目の文章の前に置く。`line` は一行目にある文字の枠。
    fn marker(&mut self, item: &markup::Item, line: &Rect, style: &ResolvedStyle, color: [u8; 3]) {
        let origins = self.origins.take();
        self.color = color;
        self.marker_glyphs(item, line, style);
        self.origins = origins;
    }

    fn marker_glyphs(&mut self, item: &markup::Item, line: &Rect, style: &ResolvedStyle) {
        let mut style = style.clone();
        style.font_weight = 400;
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        // 項目の最初の文字だけ書式が違っても、記号は本文の書式で、文字の下の線をそろえて置く。
        let size = BODY;
        let lowered = match vertical {
            true => 0.,
            false => BASELINE * (style.font_size - size),
        };
        style.font_size = size;
        style.font_family = Family::Body.name().into();
        let end = item.indent * size;
        let place = |start: f32, length: f32| {
            if vertical {
                Rect::new(line.origin.x, start, line.size.width, length)
            } else {
                Rect::new(start, line.origin.y + lowered, length, line.size.height)
            }
        };
        let Some(number) = item.number else {
            let mark = if item.level.is_multiple_of(2) {
                "・"
            } else {
                "◦"
            };
            let length = self.length(mark, &style);
            return self.run(0, mark, &place(end - (size + length) / 2., length), &style);
        };
        let digits = number.to_string();
        if vertical && digits.len() <= 2 {
            return self.together(0, &digits, &place(end - size * 1.4, size), &style);
        }
        let text = format!("{digits}.");
        let length = self.length(&text, &style);
        self.run(0, &text, &place(end - size * 0.4 - length, length), &style);
    }

    fn length(&self, text: &str, style: &ResolvedStyle) -> f32 {
        let vertical = style.writing_mode == WritingMode::VerticalRl;
        length(self.fonts, Role::of(style), text, vertical) * style.font_size
    }

    /// 画像を置く。見つからない画像の場所は、枠の線で示す。
    pub fn picture(&mut self, image: PlacedImage) {
        let [x, y, width, height] = image.rect;
        if image.key.is_none() && !image.chart {
            let edges = [
                [x, y, width, RULE],
                [x, y + height - RULE, width, RULE],
                [x, y, RULE, height],
                [x + width - RULE, y, RULE, height],
            ];
            self.page.rules.extend(edges.map(|edge| (edge, [0; 3])));
        }
        self.page.images.push(image);
    }

    /// 紙面の範囲 `clip` にあるリンクの場所を加える。
    fn urls(&mut self, layout: &LayoutResult, clip: &Rect) {
        let regions = layout.chunks.iter().flat_map(|chunk| &chunk.hit_regions);
        for region in regions.filter(|region| region.kind == HitKind::Link) {
            // 番号は、前から順に付いている。
            let index = region.action_id.and_then(|id| {
                let found = (layout.actions).binary_search_by_key(&id.0, |action| action.id().0);
                found.ok()
            });
            let Some(Action::Link { target, .. }) = index.map(|index| &layout.actions[index])
            else {
                continue;
            };
            for rect in &region.rects {
                let (x, y) = center(rect);
                let across = clip.origin.x..clip.right();
                let down = clip.origin.y..clip.bottom();
                if !across.contains(&x) || !down.contains(&y) {
                    continue;
                }
                let rect = [
                    self.origin.0 + rect.origin.x * self.scale,
                    self.origin.1 + rect.origin.y * self.scale,
                    rect.size.width * self.scale,
                    rect.size.height * self.scale,
                ];
                self.page.urls.push((rect, target.clone()));
            }
        }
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
        self.urls(&chapter.layout, &clip);
        (self.origin, self.scale, self.cells) = before;
    }
}

fn center(rect: &Rect) -> (f32, f32) {
    (
        rect.origin.x + rect.size.width / 2.,
        rect.origin.y + rect.size.height / 2.,
    )
}

/// 表のセルを組む書式。
pub(crate) fn cell_stylesheet(
    options: &Options,
    role: Role,
    color: [u8; 3],
    align: Align,
    body: &str,
) -> String {
    format!(
        "<html><head><style>\
         body{{writing-mode:{mode};font-family:{family};font-size:{BODY}px;line-height:1.5;color:{color};\
         font-weight:{weight};text-align:{align};text-autospace:normal;word-break:keep-all;\
         --kumi-first-bracket:flush;--kumi-wrap-bracket:flush}}\
         </style></head><body><p>{body}</p></body></html>",
        mode = writing_mode(options),
        family = role.family.name(),
        color = hex(color),
        weight = if role.bold { "bold" } else { "normal" },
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
         body{{writing-mode:{mode};font-family:body;font-size:{BODY}px;line-height:{line};color:{text};\
         text-align:{align};text-indent:{indent}em;hanging-punctuation:{hanging};\
         text-autospace:normal;word-break:keep-all;\
         --kumi-first-bracket:{bracket};--kumi-wrap-bracket:flush;\
         font-feature-settings:{features}}}\
         h1,h2,h3{{font-family:heading;font-weight:bold;color:{color};text-indent:0;text-align:start}}\
         h1{{font-size:1.7em;line-height:1.5;margin-block-start:1em;margin-block-end:1em}}\
         h2{{font-size:1.25em;margin-block-start:1.2em;margin-block-end:.4em}}\
         h3{{font-size:1em;margin-block-start:.8em}}\
         </style></head><body>{body}</body></html>",
        mode = writing_mode(options),
        text = hex(options.text_ink()),
        line = options.line_height,
        color = hex(options.heading_ink()),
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

/// 原稿の `at` より後の、最初の文章か画像があるページ。なければ最後のページとする。
fn page_of(chapter: &PaginatedChapter, at: u32, vertical: bool) -> usize {
    let mut items = chapter.layout.chunks.iter().flat_map(|chunk| &chunk.items);
    let next = items.find_map(|item| match item {
        DisplayItem::TextRun { rect, source, .. }
        | DisplayItem::TateChuYoko { rect, source, .. }
        | DisplayItem::Rule { rect, source }
        | DisplayItem::Image { rect, source, .. } => (source.start >= at).then(|| center(rect)),
        _ => None,
    });
    let page = next.and_then(|(x, y)| {
        chapter.pages.iter().position(|page| {
            if vertical {
                x >= page.clip.origin.x && x < page.clip.right()
            } else {
                y >= page.clip.origin.y && y < page.clip.bottom()
            }
        })
    });
    page.unwrap_or(chapter.pages.len().saturating_sub(1))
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

pub(crate) fn page_number_size(options: &Options) -> f32 {
    (options.font_size * 0.85).clamp(6., 12.)
}

/// 紙面の寸法と、文字を置く範囲。単位は pt。
pub(crate) struct Paper {
    pub width: f32,
    pub height: f32,
    pub top: f32,
    pub inner_width: f32,
    pub inner_height: f32,
    side: f32,
    gutter: f32,
    vertical: bool,
    facing: bool,
}

impl Paper {
    /// 余白のない、枠の中の紙面。
    pub fn inside(width: f32, height: f32, vertical: bool) -> Self {
        Self {
            width,
            height,
            top: 0.,
            inner_width: width,
            inner_height: height,
            side: 0.,
            gutter: 0.,
            vertical,
            facing: false,
        }
    }

    fn new(options: &Options) -> Result<Self, String> {
        let mm = |value: f32| value * POINTS_PER_MM;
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
        range(options.contents_depth as f32, 1., 3., "目次の段階")?;
        range(options.gutter, 0., 50., "とじしろ")?;
        for margin in [
            options.margin_top,
            options.margin_bottom,
            options.margin_side,
        ] {
            range(margin, 0., 200., "余白")?;
        }
        // 番号や柱が本文に重なったり、用紙の端で切れたりしない余白を求める。
        let needed = (page_number_size(options) * 1.5 / POINTS_PER_MM).ceil();
        if options.page_numbers && options.margin_bottom < needed {
            return Err(format!(
                "ページ番号を付けるには、下の余白を {needed} mm 以上にしてください。"
            ));
        }
        if options.running_head != RunningHead::None && options.margin_top < needed {
            return Err(format!(
                "柱を付けるには、上の余白を {needed} mm 以上にしてください。"
            ));
        }
        Ok(Self {
            width: mm(options.width),
            height: mm(options.height),
            top: mm(options.margin_top),
            inner_width: mm(options.width - options.margin_side * 2. - options.gutter),
            inner_height: mm(options.height - options.margin_top - options.margin_bottom),
            side: mm(options.margin_side),
            gutter: mm(options.gutter),
            vertical: options.vertical,
            facing: options.facing,
        })
    }

    /// とじる側が左か。見開きの一ページ目は、横書きでは右、縦書きでは左のページになる。
    pub fn bound_left(&self, number: usize) -> bool {
        let flipped = self.facing && number.is_multiple_of(2);
        self.vertical == flipped
    }

    /// 文字を置く範囲の左端。
    pub fn left(&self, number: usize) -> f32 {
        self.side
            + if self.bound_left(number) {
                self.gutter
            } else {
                0.
            }
    }
}

/// 本文を組むための、変わらない条件。
pub(crate) struct Flow<'a> {
    pub options: &'a Options,
    pub fonts: &'a Fonts<'a>,
    pub pictures: &'a Pictures,
    pub paper: &'a Paper,
    pub viewport: ViewportSpec,
    /// 段の行の長さと、段の間。組版の座標で表す。
    pub column: f32,
    pub gap: f32,
    pub scale: f32,
}

pub fn compose(options: &Options, faces: &Faces, pictures: &Pictures) -> Result<Composed, String> {
    let paper = Paper::new(options)?;
    let columns = options.columns as f32;
    let (along, across) = if options.vertical {
        (paper.inner_height, paper.inner_width)
    } else {
        (paper.inner_width, paper.inner_height)
    };
    // 一行に 5 字、ページに 3 行は入る大きさを求める。
    if (along - COLUMN_GAP * (columns - 1.) * options.font_size) / columns < 5. * options.font_size
        || across < 3. * options.font_size * options.line_height
    {
        return Err(
            "文字を置く場所が足りません。余白、文字の大きさ、段数を小さくしてください。".into(),
        );
    }
    let notation = options.notation();
    for (name, value) in [
        ("見出し", &options.heading_color),
        ("本文", &options.text_color),
        ("表と箇条書き", &options.accent_color),
    ] {
        if value
            .as_deref()
            .is_some_and(|value| notation.color(value).is_none())
        {
            return Err(format!(
                "{name}の色は、赤、青などの名前か #0b5d4e のような形で指定してください。"
            ));
        }
    }
    let fonts = &Fonts::new(faces, options);
    let scale = options.font_size / BODY;
    // 段の一つずつを、kumi-core には一ページとして組ませる。
    let gap = COLUMN_GAP * BODY;
    let column = (along / scale - gap * (columns - 1.)) / columns;
    let document = markup::parse(
        &options.text,
        &Reading {
            vertical: options.vertical,
            colors: &options.colors,
            link: notation.link,
            indented: options.indent,
            room: column / BODY,
            title: &options.title,
            cover: options.cover,
            chapter_breaks: options.chapter_breaks,
            caret: options
                .caret
                .and_then(|caret| place::byte_of(&options.text, caret)),
        },
    );
    let (width, height) = if options.vertical {
        (across / scale, column)
    } else {
        (column, across / scale)
    };
    let flow = Flow {
        options,
        fonts,
        pictures,
        paper: &paper,
        viewport: ViewportSpec { width, height },
        column,
        gap,
        scale,
    };
    let mut missing = Default::default();
    let mut pages = vec![];
    let (mut cover_frames, mut pinned) = (vec![], vec![]);
    for frame in &document.pinned {
        let ready = Ready::new(frame, &flow, &mut missing)?;
        match frame.placement.sheet {
            Some(Sheeted::Number(number)) => pinned.push((number, ready)),
            _ => cover_frames.push(ready),
        }
    }
    if options.cover {
        let frames = std::mem::take(&mut cover_frames);
        pages.push(front::cover(
            &document.cover,
            frames,
            options,
            fonts,
            &paper,
            &mut missing,
        )?);
        if options.facing {
            // 両面に印刷したとき、表紙の裏に本文が来ないようにする。
            pages.push(Page::default());
        }
    }
    let unnumbered = pages.len();

    // 目次のページ数は見出しだけで決まるので、本文のページ番号より先に求める。
    let headings = document.sections.iter().flat_map(|part| &part.headings);
    let headings: Vec<_> = headings
        .filter_map(|heading| Some((heading.text.as_str(), heading.depth?)))
        .collect();
    let contents = options
        .contents
        .then(|| Contents::new(&headings, options, fonts, &paper))
        .transpose()?;
    let before = contents.as_ref().map_or(0, Contents::pages);
    let mut body = vec![];
    let mut found = vec![];
    for section in &document.sections {
        let first = before + body.len() + 1;
        let (pages, places) = flow.section(section, first, &mut pinned, &mut missing)?;
        for (heading, (page, top, leads)) in section.headings.iter().zip(places) {
            if let Some(depth) = heading.depth {
                found.push(Landmark {
                    text: heading.text.clone(),
                    depth,
                    page: unnumbered + first - 1 + page,
                    top,
                    leads,
                });
            }
        }
        body.extend(pages);
    }
    // 置くはずのページがない枠も、なくさずに、最後に加えたページに置く。
    let lost = cover_frames.into_iter().map(|ready| {
        let message = "表紙がないので、最後に加えたページに枠を置きました。表紙を付けるか、page=表紙 を外してください。";
        (ready, message.to_owned())
    });
    let last = before + body.len();
    let lost: Vec<_> = lost
        .chain(pinned.into_iter().map(|(number, ready)| {
            let message = format!("本文を置く {number} ページがないので、最後に加えたページに枠を置きました。page を {}〜{last} にするか、page を外してください。", before + 1);
            (ready, message)
        }))
        .collect();
    for (ready, message) in lost {
        let mut page = Page {
            fill: 1.,
            ..Page::default()
        };
        page.troubles.push(Trouble {
            kind: "frame_page",
            chart: ready.frame.name.clone(),
            place: ready.frame.place,
            message,
        });
        let rect = ready.rect(&paper, before + body.len() + 1);
        ready.draw(&mut page, rect, &paper, &[]);
        body.push(page);
    }
    if let Some(contents) = &contents {
        let number = |index: usize| {
            let heading = found.get(index);
            heading.map_or(0, |heading| heading.page + 1 - unnumbered)
        };
        pages.extend(contents.draw(&number, options, fonts, &paper, &mut missing));
    }
    pages.extend(body);
    if pages.is_empty() {
        pages.push(Page::default());
    }
    for (index, page) in pages.iter_mut().enumerate().skip(unnumbered) {
        let number = index + 1 - unnumbered;
        page.number = Some(number);
        let mut sheet = Sheet::new(fonts, &mut missing);
        std::mem::swap(&mut sheet.page, page);
        let chapter = front::chapter(&found, index);
        let title = document.title.as_deref();
        front::running_head(&mut sheet, title, chapter, number, options, &paper);
        if options.page_numbers {
            front::page_number(&mut sheet, number, options, &paper);
        }
        std::mem::swap(&mut sheet.page, page);
    }
    Ok(Composed {
        width: paper.width,
        height: paper.height,
        empty_contents: options.contents && before == 0,
        untitled_cover: options.cover && document.title.is_none(),
        title: document.title,
        first: unnumbered + before,
        area: (0..pages.len())
            .map(|index| {
                let number = (index + 1).saturating_sub(unnumbered).max(1);
                let left = paper.left(number);
                [left, paper.top, paper.inner_width, paper.inner_height]
            })
            .collect(),
        pages,
        headings: found,
        missing: missing.into_iter().collect(),
    })
}

impl Flow<'_> {
    /// 一つの区切りを組み、ページと、見出しごとのページ、上からの距離、ページの最初にあるかを返す。
    /// `first` は、最初のページの番号。`pinned` はページの決まっている枠で、置いたものを取り除く。
    #[allow(clippy::type_complexity)]
    pub fn section<'b>(
        &self,
        section: &'b Section,
        first: usize,
        pinned: &mut Vec<(usize, Ready<'b>)>,
        missing: &mut std::collections::BTreeSet<char>,
    ) -> Result<(Vec<Page>, Vec<(usize, f32, bool)>), String> {
        let &Self {
            options,
            fonts,
            pictures,
            paper,
            viewport,
            column,
            gap,
            scale,
        } = self;
        let failed =
            |error: kumi_core::error::KumiCoreError| format!("組版できませんでした（{error}）。");
        let mut blocks = Blocks::new(&section.insets, fonts, options, pictures, viewport)?;
        let set = |blocks: &Blocks, obstacles: &[Vec<Rect>], known: &mut Vec<f32>| {
            let html = stylesheet(options, &blocks.fill(&section.body.html));
            let publication = XhtmlAdapter.import(&html).map_err(failed)?;
            let chapter = LayoutEngine::new(fonts)
                .layout_chapter_around(&publication, viewport, obstacles, known)
                .map_err(failed)?;
            Ok::<_, String>((chapter, html))
        };
        let mut obstacles: Vec<Vec<Rect>> = vec![];
        let avoid = |obstacles: &mut Vec<Vec<Rect>>, page: usize, ready: &Ready| {
            let rect = ready.rect(paper, first + page);
            let start = page * options.columns;
            obstacles.resize_with(obstacles.len().max(start + options.columns), Vec::new);
            for (column, found) in self.obstacles(rect, first + page).into_iter().enumerate() {
                obstacles[start + column].extend(found);
            }
        };
        for (number, ready) in pinned.iter() {
            if let Some(page) = number.checked_sub(first) {
                avoid(&mut obstacles, page, ready);
            }
        }
        let mut frames = vec![];
        let mut known = vec![];
        for (index, frame) in section.frames.iter().enumerate() {
            let ready = Ready::new(frame, self, missing)?;
            // 前の枠をよけて組んだときに、枠の次の文章があるページに置く。
            let (chapter, html) = set(&blocks, &obstacles, &mut known)?;
            let at = elements(&html, markup::FRAME, "-->")[index].start;
            let page = page_of(&chapter, at, options.vertical) / options.columns;
            avoid(&mut obstacles, page, &ready);
            // この枠より前のページは変わらないので、組み直さない。
            known.truncate(page * options.columns + 1);
            frames.push((page, ready));
        }
        let (chapter, html) = loop {
            let (chapter, html) = set(&blocks, &obstacles, &mut known)?;
            known.clear();
            // 見出しを繰り返すと後ろのページだけが変わるので、前から一か所ずつ決めれば必ず終わる。
            if !blocks.repeat_header(&chapter) {
                break (chapter, html);
            }
        };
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
        for (item, range) in section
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
        let title_of = |item: &DisplayItem| {
            let at = item.source().start;
            let next = titles.partition_point(|range| range.end <= at);
            titles
                .get(next)
                .is_some_and(|range| range.contains(&at))
                .then_some(next)
        };
        let origins = options
            .spots
            .then(|| Rc::new(Origins::new(&html, &section.body.places)));
        let mut places: Vec<Option<(usize, f32, bool)>> = vec![None; titles.len()];
        let mut pages = vec![];
        for (number, columns_of_page) in chapter.pages.chunks(options.columns).enumerate() {
            let left = paper.left(first + number);
            let mut sheet = Sheet::new(fonts, missing);
            sheet.scale = scale;
            sheet.origins = origins.clone();
            for (position, page) in columns_of_page.iter().enumerate() {
                let shift = (column + gap) * position as f32 * scale;
                // 縦書きは右端から、横書きは上端から詰める。
                sheet.page.fill += if options.vertical {
                    page.clip.size.width / viewport.width
                } else {
                    page.clip.size.height / viewport.height
                } / options.columns as f32;
                let last_column = number * options.columns + position + 1 == chapter.pages.len();
                let mut heading: Option<String> = None;
                sheet.origin = if options.vertical {
                    (
                        left + paper.inner_width - page.clip.right() * scale,
                        paper.top + shift - page.clip.origin.y * scale,
                    )
                } else {
                    (
                        left + shift - page.clip.origin.x * scale,
                        paper.top - page.clip.origin.y * scale,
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
                            sheet.marker(marker, rect, style, options.accent_ink());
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
                        let title = title_of(item);
                        if let Some(place) = title.and_then(|title| places.get_mut(title)) {
                            let top = sheet.origin.1 + rect.origin.y * scale;
                            let page = &sheet.page;
                            let leads = page.glyphs.is_empty()
                                && page.images.is_empty()
                                && page.rules.is_empty();
                            place.get_or_insert((number, (top - options.font_size).max(0.), leads));
                        }
                        heading = title.map(|_| heading.unwrap_or_default() + text);
                    }
                    match item {
                        DisplayItem::Image { rect, .. } => {
                            heading = None;
                            let index = images.iter().position(|image| std::ptr::eq(*image, *item));
                            if let Some(index) = index {
                                blocks.draw(index, &mut sheet, rect);
                                sheet.origins = origins.clone();
                            }
                        }
                        item => sheet.item(item, options),
                    }
                }
                sheet.urls(&chapter.layout, &page.clip);
                sheet.page.stranded.extend(heading.filter(|_| !last_column));
            }
            pages.push(sheet.page);
        }
        let needed = frames.iter().map(|(page, _)| page + 1).max().unwrap_or(0);
        pages.resize_with(pages.len().max(needed), Page::default);
        let (own, rest): (Vec<_>, Vec<_>) = std::mem::take(pinned)
            .into_iter()
            .partition(|(number, _)| (first..first + pages.len()).contains(number));
        *pinned = rest;
        let own = own
            .into_iter()
            .map(|(number, ready)| (number - first, ready));
        for (number, ready) in own.chain(frames) {
            let rect = ready.rect(paper, first + number);
            let page = &mut pages[number];
            let others: Vec<_> = page.boxes.iter().map(|other| other.rect).collect();
            page.fill =
                (page.fill + rect[2] * rect[3] / (paper.inner_width * paper.inner_height)).min(1.);
            ready.draw(page, rect, paper, &others);
        }
        let places = places.into_iter().map(Option::unwrap_or_default).collect();
        Ok((pages, places))
    }
}
