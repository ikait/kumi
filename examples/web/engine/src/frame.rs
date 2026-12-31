//! 囲み記事と写真のように、本文から離して紙面の好きな場所に置く枠。
//!
//! 中身は、枠の左上を原点として先に組む。置くページが決まってから、紙面の位置に移す。

use std::collections::BTreeSet;

use kumi_core::geometry::Rect;

use crate::block::{across, on, small, viewport, CAPTION_GAP, CAPTION_SCALE, UNKNOWN};
use crate::chart::Trouble;
use crate::compose::{
    hex, Flow, Options, Page, Paper, PlacedImage, Shape, Sheet, Step, BODY, POINTS_PER_MM,
};
use crate::markup::{Align, Frame, Framed, Measure, Placement, Position, Section, Shown};
use crate::text::Role;

/// 囲みの文字の、本文に対する大きさ。
const STORY_SCALE: f32 = 0.9;
/// 囲みの線と文字の間。囲みの文字の大きさに対する倍率。
const PADDING: f32 = 1.;
/// 囲みの線の太さ（pt）。
const BORDER: f32 = 0.6;
/// 大きさの指定がない枠の、行の向きの長さ。文字を置く範囲に対する割合。
const USUAL: f32 = 0.45;
/// 囲みの一行の最小の長さ。囲みの文字の大きさに対する倍率。
const SHORTEST: f32 = 6.;
/// 本文と枠の間の、行の向きと、行の進む向きの長さ。本文の文字の大きさに対する倍率。
const CLEARANCE: (f32, f32) = (1., 0.5);
/// 用紙の外に出ても、断ち落としとみなす長さ（pt）。
const BLEED: f32 = 15.;

/// 中身を組み、大きさを決めた枠。
pub(crate) struct Ready<'a> {
    pub frame: &'a Frame,
    width: f32,
    height: f32,
    page: Page,
}

fn sides<T>(vertical: bool, width: T, height: T) -> (T, T) {
    if vertical {
        (height, width)
    } else {
        (width, height)
    }
}

fn length(measure: Measure, inner: f32, paper: f32) -> f32 {
    match measure {
        Measure::Share(share) => share * inner,
        Measure::Millimetres(value) => value * POINTS_PER_MM,
        Measure::Paper => paper,
    }
}

fn start(position: Position, size: f32, (begin, inner): (f32, f32), paper: f32) -> f32 {
    match position {
        Position::At(measure) => begin + length(measure, inner, paper),
        Position::Start => begin,
        Position::Center => begin + (inner - size) / 2.,
        Position::End => begin + inner - size,
        Position::StartEdge => 0.,
        Position::EndEdge => paper - size,
    }
}

impl<'a> Ready<'a> {
    pub fn new(
        frame: &'a Frame,
        flow: &Flow,
        missing: &mut BTreeSet<char>,
    ) -> Result<Self, String> {
        let paper = flow.paper;
        let Placement { width, height, .. } = frame.placement;
        let width = width.map(|width| length(width, paper.inner_width, paper.width));
        let height = height.map(|height| length(height, paper.inner_height, paper.height));
        let mut ready = match &frame.content {
            Framed::Story(section) => Self::story(frame, section, (width, height), flow, missing),
            Framed::Photo(photo) => Self::photo(frame, photo, (width, height), flow, missing),
        }
        .map_err(|error| match frame.name.as_str() {
            "" => format!("囲みを組めませんでした。{error}"),
            name => format!("枠「{name}」を組めませんでした。{error}"),
        })?;
        let unread = frame.placement.unread.join(" ");
        if !unread.is_empty() {
            ready.trouble(
                "broken_frame",
                format!("枠の置き方の「{unread}」を読めません。x、y、width、height、page、background、border を、x=右 や width=40% のように書いてください。"),
            );
        }
        Ok(ready)
    }

    fn trouble(&mut self, kind: &'static str, message: impl Into<String>) {
        self.page.troubles.push(Trouble {
            kind,
            chart: self.frame.name.clone(),
            place: self.frame.place,
            message: message.into(),
        });
    }

    fn photo(
        frame: &'a Frame,
        photo: &Shown,
        (width, height): (Option<f32>, Option<f32>),
        flow: &Flow,
        missing: &mut BTreeSet<char>,
    ) -> Result<Self, String> {
        let options = flow.options;
        let vertical = options.vertical;
        let key = options.images.get(&photo.name);
        let known = key.and_then(|key| Some((key, flow.pictures.get(key)?)));
        let (own_width, own_height) =
            known.map_or(UNKNOWN, |(_, picture)| (picture.width, picture.height));
        let ratio = own_width / own_height;
        let (wide, tall) = match (width, height) {
            (Some(width), Some(height)) => (width, height),
            (Some(width), None) => (width, width / ratio),
            (None, Some(height)) => (height * ratio, height),
            (None, None) => {
                let width = flow.paper.inner_width * USUAL;
                (width, width / ratio)
            }
        };
        let mut sheet = Sheet::new(flow.fonts, missing);
        let mut size = (wide, tall);
        let mut left = 0.;
        if !photo.caption.html.is_empty() {
            let scale = flow.scale * CAPTION_SCALE;
            let along = if vertical { tall } else { wide };
            let room = (along / scale).max(BODY * 2.);
            let ink = options.text_ink();
            let caption = small(
                flow.fonts,
                options,
                &photo.caption,
                Role::default(),
                ink,
                Align::Start,
                room,
            )?;
            let gap = CAPTION_GAP * options.font_size;
            let used = across(&caption.chapter, vertical) * scale;
            sheet.origins = Some(caption.origins.clone());
            if vertical {
                left = used + gap;
                size.0 += left;
                sheet.place(&caption.chapter, (used, 0.), scale, options);
            } else {
                size.1 += used + gap;
                sheet.place(&caption.chapter, (0., tall + gap), scale, options);
            }
        }
        sheet.picture(PlacedImage {
            key: known.map(|(key, _)| key.clone()),
            name: photo.name.clone(),
            rect: [left, 0., wide, tall],
            place: photo.place,
            full: flow.paper.inner_width,
            chart: false,
            cropped: width.is_some() && height.is_some(),
            raised: false,
        });
        Ok(Self {
            frame,
            width: size.0,
            height: size.1,
            page: sheet.page,
        })
    }

    fn story(
        frame: &'a Frame,
        section: &Section,
        (width, height): (Option<f32>, Option<f32>),
        flow: &Flow,
        missing: &mut BTreeSet<char>,
    ) -> Result<Self, String> {
        let outer = flow.options;
        let vertical = outer.vertical;
        let mut unknown = vec![];
        let mut color = |value: &Option<String>| -> Option<[u8; 3]> {
            let value = value.as_ref().filter(|value| !value.is_empty())?;
            if outer.notation().color(value).is_none() {
                unknown.push(value.clone());
                return None;
            }
            Some(outer.color(&Some(value.clone())))
        };
        let background = color(&frame.placement.background);
        let border = match &frame.placement.border {
            None if background.is_some() => None,
            None => Some(outer.accent_ink()),
            border => color(border),
        };
        let mut options = Options {
            font_size: outer.font_size * STORY_SCALE,
            columns: 1,
            ..outer.clone()
        };
        if let Some([255, ..]) = background.map(on) {
            // 濃い地の上では、文字と線を白くする。
            let white = Some(hex([255; 3]));
            options.text_color = white.clone();
            options.heading_color = white.clone();
            options.accent_color = white;
        }
        let em = options.font_size;
        let padding = PADDING * em;
        let (along, across) = sides(vertical, width, height);
        let (inner_along, inner_across) =
            sides(vertical, flow.paper.inner_width, flow.paper.inner_height);
        let shortest = SHORTEST * em;
        // 組んだ紙面と、行の進む向きの長さ、一ページに収まらなかったかを返す。
        let mut set = |line: f32| -> Result<(Page, f32, bool), String> {
            let room = (inner_across - 2. * padding).max(shortest);
            let (inner_width, inner_height) = sides(vertical, line, room);
            let paper = Paper::inside(inner_width, inner_height, vertical);
            let scale = em / BODY;
            let flow = Flow {
                options: &options,
                paper: &paper,
                viewport: viewport(vertical, line / scale, room / scale),
                column: line / scale,
                gap: 0.,
                scale,
                ..*flow
            };
            let (mut pages, _) = flow.section(section, 1, &mut vec![], missing)?;
            let more = pages.len() > 1;
            let mut page = pages.drain(..).next().unwrap_or_default();
            let used = page.fill * room;
            if vertical {
                page.shift(used - inner_width, 0.);
            }
            Ok((page, used, more))
        };
        let line = |along: f32| (along - 2. * padding).max(shortest);
        let (mut page, used, more) = match (along, across) {
            (Some(along), _) => set(line(along))?,
            (None, None) => set(line(inner_along * USUAL))?,
            // 行の進む向きの長さだけが決まっているので、収まる範囲で最も短い行を探す。
            (None, Some(across)) => {
                let room = across - 2. * padding + 0.5;
                let (mut low, mut high) = (SHORTEST as usize, (line(inner_along) / em) as usize);
                let mut best = set(high.max(low) as f32 * em)?;
                while low < high {
                    let middle = (low + high) / 2;
                    let next = set(middle as f32 * em)?;
                    if next.1 <= room && !next.2 {
                        high = middle;
                        best = next;
                    } else {
                        low = middle + 1;
                    }
                }
                if best.1 <= room {
                    best = set(high as f32 * em)?;
                }
                let along = high.max(SHORTEST as usize) as f32 * em + 2. * padding;
                return Self::framed(
                    frame,
                    best,
                    (along, Some(across)),
                    (background, border, unknown),
                    padding,
                    vertical,
                );
            }
        };
        let along = line(along.unwrap_or(inner_along * USUAL)) + 2. * padding;
        page.number = None;
        Self::framed(
            frame,
            (page, used, more),
            (along, across),
            (background, border, unknown),
            padding,
            vertical,
        )
    }

    /// 組んだ中身に、地の色と線を付ける。
    #[allow(clippy::type_complexity)]
    fn framed(
        frame: &'a Frame,
        (mut page, used, more): (Page, f32, bool),
        (along, across): (f32, Option<f32>),
        (background, border, unknown): (Option<[u8; 3]>, Option<[u8; 3]>, Vec<String>),
        padding: f32,
        vertical: bool,
    ) -> Result<Self, String> {
        let needed = used + 2. * padding;
        let across = across.unwrap_or(0.).max(needed);
        let (width, height) = if vertical {
            (across, along)
        } else {
            (along, across)
        };
        let left = if vertical {
            across - needed + padding
        } else {
            padding
        };
        page.shift(left, padding);
        for image in &mut page.images {
            image.raised = true;
        }
        if let Some(color) = background {
            page.rules.insert(0, ([0., 0., width, height], color));
        }
        if let Some(color) = border {
            let (near, right, bottom) = (BORDER / 2., width - BORDER / 2., height - BORDER / 2.);
            page.shapes.push(Shape {
                steps: vec![
                    Step::Move(near, near),
                    Step::Line(right, near),
                    Step::Line(right, bottom),
                    Step::Line(near, bottom),
                    Step::Close,
                ],
                color,
                stroke: Some(BORDER),
            });
        }
        let mut ready = Self {
            frame,
            width,
            height,
            page,
        };
        if more {
            ready.trouble("frame_overflow", "囲みの文章が長く、一ページに収まりません。文章を短くするか、囲みを大きくするか、囲みを分けてください。");
        }
        for name in unknown {
            ready.trouble("broken_frame", format!("囲みの色「{name}」を読めません。赤、青などの名前か #0b5d4e のような形で指定してください。"));
        }
        Ok(ready)
    }

    /// `number` ページに置いたときの、左、上、幅、高さ。
    pub fn rect(&self, paper: &Paper, number: usize) -> [f32; 4] {
        let placement = &self.frame.placement;
        let x = placement.x.unwrap_or(Position::End);
        let y = placement.y.unwrap_or(Position::Start);
        let across = (paper.left(number), paper.inner_width);
        [
            start(x, self.width, across, paper.width),
            start(
                y,
                self.height,
                (paper.top, paper.inner_height),
                paper.height,
            ),
            self.width,
            self.height,
        ]
    }

    /// 紙面に描く。`others` は、同じページに先に置いた枠の場所。
    pub fn draw(
        mut self,
        page: &mut Page,
        [x, y, width, height]: [f32; 4],
        paper: &Paper,
        others: &[[f32; 4]],
    ) {
        if x < -BLEED
            || y < -BLEED
            || x + width > paper.width + BLEED
            || y + height > paper.height + BLEED
        {
            self.trouble(
                "frame_outside",
                "枠が用紙からはみ出しています。x と y を変えるか、width を小さくしてください。",
            );
        }
        if others
            .iter()
            .any(|other| overlap(other, &[x, y, width, height]))
        {
            self.trouble(
                "frame_overlap",
                "枠がほかの枠に重なっています。どちらかの x か y を変えてください。",
            );
        }
        self.page.shift(x, y);
        page.boxes.push(Boxed {
            place: self.frame.place,
            rect: [x, y, width, height],
            story: matches!(self.frame.content, Framed::Story(_)),
        });
        page.absorb(self.page);
    }
}

pub(crate) fn overlap(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a[0] < b[0] + b[2] - 1.
        && b[0] < a[0] + a[2] - 1.
        && a[1] < b[1] + b[3] - 1.
        && b[1] < a[1] + a[3] - 1.
}

/// 紙面に置いた枠。
#[derive(Clone, Debug, PartialEq)]
pub struct Boxed {
    pub place: crate::markup::Place,
    /// 左、上、幅、高さ。
    pub rect: [f32; 4],
    /// 写真ではなく、文章の囲み。
    pub story: bool,
}

impl Flow<'_> {
    /// 紙面の長方形を、段ごとの、本文がよける場所に直す。
    pub fn obstacles(&self, [x, y, width, height]: [f32; 4], number: usize) -> Vec<Vec<Rect>> {
        let (vertical, scale) = (self.options.vertical, self.scale);
        let (across, down) = sides(vertical, CLEARANCE.0 * BODY, CLEARANCE.1 * BODY);
        (0..self.options.columns)
            .map(|column| {
                let shift = (self.column + self.gap) * column as f32 * scale;
                let (dx, dy) = if vertical { (0., shift) } else { (shift, 0.) };
                let left = (x - self.paper.left(number) - dx) / scale - across;
                let top = (y - self.paper.top - dy) / scale - down;
                let rect = Rect::new(
                    left,
                    top,
                    width / scale + 2. * across,
                    height / scale + 2. * down,
                );
                let inside = rect.right() > 0.
                    && rect.bottom() > 0.
                    && rect.origin.x < self.viewport.width
                    && rect.origin.y < self.viewport.height;
                inside.then_some(rect).into_iter().collect()
            })
            .collect()
    }
}
