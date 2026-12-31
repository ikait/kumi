//! 書体から字形と送りを求める。

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use harfrust::{Buffer, Direction, Feature, Font, ShapeOptions, ShaperFont, Tag};
use kumi_core::error::Result;
use kumi_core::proportional::{FontTables, Trim};
use kumi_core::shaping::{Glyph, ShapedRun, Shaper};
use kumi_core::source::SourceRange;
use kumi_core::style::{ResolvedStyle, WritingMode};
use kumi_core::vertical::{form, Form};
use skrifa::instance::{Location, Size};
use skrifa::MetadataProvider;

use crate::compose::Options;

/// 文字の大きさに対する、字形の送りと位置。
#[derive(Clone, Copy)]
pub struct Shaped {
    pub id: u32,
    pub advance: f32,
    pub x: f32,
    pub y: f32,
    /// 渡した文字列の先頭からのバイト数。
    pub at: usize,
    /// この字形に結び付ける文字の終わり。一つの文字が複数の字形になるときは、最初の字形だけに結び付ける。
    pub end: usize,
}

pub struct Face {
    pub bytes: Arc<Vec<u8>>,
    /// 一つのファイルに複数の書体があるときの番号。
    pub index: u32,
    /// 太さを変えられる書体で使う太さ。
    pub weight: Option<f32>,
    font: Font,
    /// 仮名がない書体。欧文だけに使う。
    latin: bool,
    covered: RefCell<HashMap<char, bool>>,
    upright: RefCell<HashMap<char, bool>>,
    trims: RefCell<HashMap<(char, bool), Trim>>,
}

/// 全角の枠の上端から、欧文の下端の線までの距離。
const ASCENT: f32 = 0.88;
const WEIGHT: [u8; 4] = *b"wght";

impl Face {
    pub fn new(bytes: Vec<u8>, index: u32, weight: Option<f32>) -> Option<Self> {
        FontTables::from_file(&bytes, index)?;
        let bytes = Arc::new(bytes);
        let mut font = Font::new(bytes.clone() as Arc<dyn AsRef<[u8]> + Send + Sync>, index)?;
        let axes = skrifa::FontRef::from_index(&bytes, index).ok()?.axes();
        let axis = axes.get_by_tag(skrifa::Tag::new(&WEIGHT));
        let weight = axis
            .zip(weight)
            .map(|(axis, weight)| weight.clamp(axis.min_value(), axis.max_value()));
        if let Some(weight) = weight {
            let place = (Tag::new(&WEIGHT), weight);
            font = font.instance_builder().variations([place]).build();
        }
        let mut face = Self {
            bytes,
            index,
            weight,
            font,
            latin: false,
            covered: Default::default(),
            upright: Default::default(),
            trims: Default::default(),
        };
        face.latin = !face.covers('あ');
        Some(face)
    }

    /// 輪郭を読むための、書体と太さ。
    pub fn outlines(&self) -> Option<(skrifa::FontRef<'_>, Location)> {
        let font = skrifa::FontRef::from_index(&self.bytes, self.index).ok()?;
        let weight = self
            .weight
            .map(|weight| (skrifa::Tag::new(&WEIGHT), weight));
        let location = font.axes().location(weight);
        Some((font, location))
    }

    fn covers(&self, c: char) -> bool {
        *self.covered.borrow_mut().entry(c).or_insert_with(|| {
            let font = skrifa::FontRef::from_index(&self.bytes, self.index);
            font.is_ok_and(|font| font.charmap().map(c).is_some_and(|id| id.to_u32() != 0))
        })
    }

    pub fn shape(&self, text: &str, vertical: bool, extra: Option<&[u8; 4]>) -> Vec<Shaped> {
        let mut buffer = Buffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        buffer.set_direction(if vertical {
            Direction::TopToBottom
        } else {
            Direction::LeftToRight
        });
        let feature = |tag: &[u8; 4], value| Feature::new(Tag::new(tag), value, ..);
        // 組版は一文字ごとの送りで行を分けるので、文字をまたぐ字形を使わない。
        let mut features = vec![feature(b"liga", 0), feature(b"clig", 0)];
        if !text.is_ascii() {
            // 和文の間隔は kumi-core が決める。
            features.push(feature(b"kern", 0));
            features.push(feature(b"vkrn", 0));
        }
        if vertical {
            features.push(feature(b"vert", 1));
        }
        features.extend(extra.map(|tag| feature(tag, 1)));
        let options = ShapeOptions::new().features(&features);
        if harfrust::shape(&ShaperFont::new(&self.font), &mut buffer, options).is_err() {
            return vec![];
        }
        let em = f32::from(self.font.units_per_em().max(1));
        let glyphs = buffer.glyph_infos().iter().zip(buffer.glyph_positions());
        let mut shaped: Vec<_> = glyphs
            .map(|(info, position)| Shaped {
                id: info.glyph_id,
                advance: if vertical {
                    -position.y_advance as f32
                } else {
                    position.x_advance as f32
                } / em,
                x: position.x_offset as f32 / em,
                y: position.y_offset as f32 / em,
                at: info.cluster as usize,
                end: text.len(),
            })
            .collect();
        if vertical {
            shaped.iter_mut().for_each(|glyph| self.correct(glyph));
        }
        // 濁点を結合した文字などは、複数の文字が一つの字形になる。
        for i in 1..shaped.len() {
            shaped[i - 1].end = shaped[i].at;
        }
        for i in (1..shaped.len()).rev() {
            if shaped[i - 1].at == shaped[i].at {
                shaped[i - 1].end = shaped[i].end;
                shaped[i].end = shaped[i].at;
            }
        }
        shaped
    }

    /// 縦書きの送りの情報がないか壊れている書体では、全角の字形を全角の枠の中央に置く。
    fn correct(&self, glyph: &mut Shaped) {
        if (0.9..=1.1).contains(&glyph.advance) {
            return;
        }
        let Some((font, location)) = self.outlines() else {
            return;
        };
        let metrics = font.glyph_metrics(Size::new(1.), &location);
        let width = metrics.advance_width(skrifa::GlyphId::new(glyph.id));
        if width.is_some_and(|width| (width - 1.).abs() < 0.02) {
            (glyph.advance, glyph.x, glyph.y) = (1., -0.5, -ASCENT);
        }
    }

    /// 縦書きで立てて置く文字か。横倒しの文字でも、縦組み用の字形があれば立てて置く。
    fn stands(&self, c: char) -> bool {
        if c.is_ascii() {
            return false;
        }
        if form(c) != Form::Rotated {
            return true;
        }
        *self.upright.borrow_mut().entry(c).or_insert_with(|| {
            let id = |vertical| {
                self.shape(&c.to_string(), vertical, None)
                    .first()
                    .map(|g| g.id)
            };
            id(true) != id(false)
        })
    }

    /// 向きが同じ部分に分ける。
    fn runs<'a>(&self, text: &'a str, vertical: bool) -> Vec<(usize, &'a str, bool)> {
        let mut runs = vec![];
        let mut start = 0;
        let mut last = None;
        for (at, c) in text.char_indices() {
            // 横書きでも、欧文だけにカーニングを使うために分ける。
            let kind = if vertical {
                self.stands(c)
            } else {
                !c.is_ascii()
            };
            if let Some(last) = last.filter(|&last| last != kind) {
                runs.push((start, &text[start..at], vertical && last));
                start = at;
            }
            last = Some(kind);
        }
        if let Some(last) = last {
            runs.push((start, &text[start..], vertical && last));
        }
        runs
    }

    fn trim(&self, c: char, vertical: bool) -> Trim {
        *self
            .trims
            .borrow_mut()
            .entry((c, vertical))
            .or_insert_with(|| {
                let glyph = self
                    .shape(&c.to_string(), false, None)
                    .first()
                    .map(|g| g.id);
                let tables = FontTables::from_file(&self.bytes, self.index);
                glyph
                    .zip(tables)
                    .and_then(|(glyph, tables)| tables.trims(&[glyph], vertical).next())
                    .unwrap_or_default()
            })
    }
}

/// 同梱する書体の番号は、明朝とゴシックのそれぞれに、標準と太字を並べた順にする。
/// 続く番号は、利用者の書体に使う。
pub const FACES: usize = 9;
const OWN_BODY: usize = 4;
const OWN_HEADING: usize = 6;
const OWN_LATIN: usize = 7;

/// 読み込んだ書体。
#[derive(Default)]
pub struct Faces(pub [Option<Face>; FACES]);

impl Faces {
    pub fn get(&self, index: usize) -> Option<&Face> {
        self.0.get(index)?.as_ref()
    }
}

/// 文字に使う書体の種類。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Family {
    #[default]
    Body,
    Heading,
    /// 設定によらず、同梱する書体を使う。
    Mincho,
    Gothic,
}

impl Family {
    const ALL: [Self; 4] = [Self::Body, Self::Heading, Self::Mincho, Self::Gothic];

    /// CSS に書く名前。
    pub fn name(self) -> &'static str {
        match self {
            Self::Body => "body",
            Self::Heading => "heading",
            Self::Mincho => "mincho",
            Self::Gothic => "gothic",
        }
    }
}

/// 書体を使い分ける役割。
#[derive(Clone, Copy, Debug, Default)]
pub struct Role {
    pub family: Family,
    pub bold: bool,
}

impl Role {
    pub fn of(style: &ResolvedStyle) -> Self {
        Self {
            family: Family::ALL
                .into_iter()
                .find(|family| family.name() == style.font_family)
                .unwrap_or_default(),
            bold: style.font_weight >= 600,
        }
    }
}

/// 一つの書体で、同じ向きに置く部分。
pub struct Run<'a> {
    /// 渡した文字列の先頭からのバイト数。
    pub start: usize,
    pub text: &'a str,
    pub upright: bool,
    pub face: usize,
}

/// 役割ごとに、先に試す順に並べた書体。
pub struct Fonts<'a> {
    faces: &'a Faces,
    chains: [Vec<usize>; 8],
}

/// 欧文の書体で組む文字。和文と欧文のどちらにもある記号は、和文の書体で組む。
pub(crate) fn latin(c: char) -> bool {
    c.is_ascii() || (c.is_alphabetic() && matches!(c, 'À'..='ɏ' | 'Ḁ'..='ỿ'))
}

/// 前の文字に付き、別の書体に分けられない文字。
fn attached(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{3099}' | '\u{309a}' | '\u{200d}'
        | '\u{20d0}'..='\u{20ff}' | '\u{fe00}'..='\u{fe0f}' | '\u{e0100}'..='\u{e01ef}')
}

impl<'a> Fonts<'a> {
    pub fn new(faces: &'a Faces, options: &Options) -> Self {
        let own = |slot: usize| {
            let used = options.own_fonts.contains(&slot);
            faces.get(slot).filter(|_| used).map(|face| (slot, face))
        };
        let latin = |bold: usize| own(OWN_LATIN + bold).map(|(slot, _)| slot);
        let chain = |family: Family, bold: usize| -> Vec<usize> {
            let heading = match family {
                Family::Body => false,
                Family::Heading => true,
                Family::Mincho => return latin(bold).into_iter().chain([bold]).collect(),
                Family::Gothic => return latin(bold).into_iter().chain([2 + bold]).collect(),
            };
            // 見出しの書体を決めていなければ、本文と同じにする。
            let same = !heading || options.sans_headings.is_none();
            let sans = options.sans_headings.filter(|_| heading);
            let main = own(OWN_HEADING)
                .filter(|_| heading)
                .or_else(|| own(OWN_BODY + bold).filter(|_| same));
            let (before, after) = match main {
                Some((slot, face)) if face.latin => (Some(slot), None),
                main => (None, main.map(|(slot, _)| slot)),
            };
            let last = 2 * usize::from(sans.unwrap_or(options.sans)) + bold;
            let own = [before, latin(bold), after].into_iter().flatten();
            own.chain([last]).collect()
        };
        Self {
            faces,
            chains: std::array::from_fn(|index| chain(Family::ALL[index / 2], index % 2)),
        }
    }

    pub fn get(&self, index: usize) -> Option<&'a Face> {
        self.faces.get(index)
    }

    /// 同じ書体で、同じ向きに置く部分に分ける。
    pub fn runs<'t>(&self, role: Role, text: &'t str, vertical: bool) -> Vec<Run<'t>> {
        let chain = &self.chains[2 * role.family as usize + usize::from(role.bold)];
        let (&last, own) = chain.split_last().expect("最後に、同梱する書体を必ず置く");
        let choose = |c: char| {
            let fits = |&&slot: &&usize| {
                // 欧文に選んだ書体に仮名があっても、和文には使わない。
                let only_latin = |face: &Face| face.latin || slot >= OWN_LATIN;
                self.get(slot)
                    .is_some_and(|face| (latin(c) || !only_latin(face)) && face.covers(c))
            };
            own.iter().find(fits).copied().unwrap_or(last)
        };
        let mut parts: Vec<(usize, usize)> = vec![];
        if own.is_empty() {
            parts.push((0, last));
        } else {
            for (at, c) in text.char_indices() {
                let before = parts.last().map(|part| part.1);
                if before.is_some() && attached(c) {
                    continue;
                }
                let slot = choose(c);
                if before != Some(slot) {
                    parts.push((at, slot));
                }
            }
        }
        let ends = parts.iter().skip(1).map(|part| part.0).chain([text.len()]);
        let mut runs = vec![];
        for (&(start, slot), end) in parts.iter().zip(ends) {
            let Some(face) = self.get(slot) else { continue };
            for (at, text, upright) in face.runs(&text[start..end], vertical) {
                runs.push(Run {
                    start: start + at,
                    text,
                    upright,
                    face: slot,
                });
            }
        }
        runs
    }
}

impl Shaper for &Fonts<'_> {
    fn shape(&self, text: &str, source: SourceRange, style: &ResolvedStyle) -> Result<ShapedRun> {
        let size = style.font_size;
        let mut glyphs = Vec::with_capacity(text.len() / 3);
        let runs = self.runs(
            Role::of(style),
            text,
            style.writing_mode == WritingMode::VerticalRl,
        );
        if runs.is_empty() && !text.is_empty() {
            return Err(kumi_core::error::KumiCoreError::Layout("font not loaded"));
        }
        for run in runs {
            let Some(face) = self.get(run.face) else {
                continue;
            };
            let shaped = face.shape(run.text, run.upright, None);
            let mut next = shaped.iter().peekable();
            for (at, c) in run.text.char_indices() {
                let mut advance = 0.;
                while let Some(glyph) = next.next_if(|glyph| glyph.at <= at) {
                    advance += glyph.advance;
                }
                let trim = if style.proportional() {
                    face.trim(c, run.upright)
                } else {
                    Trim::default()
                };
                glyphs.push(Glyph {
                    advance: advance * size,
                    cluster: source.start + glyphs.len() as u32,
                    trim_start: trim.start * size,
                    trim_end: trim.end * size,
                    ..Glyph::default()
                });
            }
        }
        Ok(ShapedRun {
            text: text.into(),
            source,
            glyphs,
            ascent: size * ASCENT,
            descent: size * (1. - ASCENT),
            leading: (style.line_height - size).max(0.),
            writing_mode: style.writing_mode,
        })
    }
}
