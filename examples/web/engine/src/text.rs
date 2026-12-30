//! 書体から字形と送りを求める。

use std::cell::RefCell;
use std::collections::HashMap;

use harfrust::{Buffer, Direction, Feature, Font, ShapeOptions, ShaperFont, Tag};
use pine_core::error::Result;
use pine_core::proportional::{FontTables, Trim};
use pine_core::shaping::{Glyph, ShapedRun, Shaper};
use pine_core::source::SourceRange;
use pine_core::style::{ResolvedStyle, WritingMode};
use pine_core::vertical::{form, Form};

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
    pub bytes: Vec<u8>,
    font: Font,
    upright: RefCell<HashMap<char, bool>>,
    trims: RefCell<HashMap<(char, bool), Trim>>,
}

impl Face {
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        FontTables::from_file(&bytes, 0)?;
        let font = Font::new(bytes.clone(), 0)?;
        Some(Self {
            bytes,
            font,
            upright: Default::default(),
            trims: Default::default(),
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
            // 和文の間隔は pine-core が決める。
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
    pub fn runs<'a>(&self, text: &'a str, vertical: bool) -> Vec<(usize, &'a str, bool)> {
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
                let tables = FontTables::from_file(&self.bytes, 0);
                glyph
                    .zip(tables)
                    .and_then(|(glyph, tables)| tables.trims(&[glyph], vertical).next())
                    .unwrap_or_default()
            })
    }
}

/// 書体の番号は、明朝とゴシックのそれぞれに、標準と太字を並べた順にする。
pub const FACES: usize = 4;

pub struct Faces(pub [Option<Face>; FACES]);

impl Faces {
    pub fn index(style: &ResolvedStyle) -> usize {
        let sans = style.font_family.contains("sans");
        2 * usize::from(sans) + usize::from(style.font_weight >= 600)
    }

    pub fn get(&self, index: usize) -> Option<&Face> {
        self.0.get(index)?.as_ref()
    }
}

impl Shaper for &Faces {
    fn shape(&self, text: &str, source: SourceRange, style: &ResolvedStyle) -> Result<ShapedRun> {
        let size = style.font_size;
        let face = self
            .get(Faces::index(style))
            .ok_or(pine_core::error::PineCoreError::Layout("font not loaded"))?;
        let mut glyphs = Vec::with_capacity(text.len() / 3);
        for (_, part, upright) in face.runs(text, style.writing_mode == WritingMode::VerticalRl) {
            let shaped = face.shape(part, upright, None);
            let mut next = shaped.iter().peekable();
            for (at, c) in part.char_indices() {
                let mut advance = 0.;
                while let Some(glyph) = next.next_if(|glyph| glyph.at <= at) {
                    advance += glyph.advance;
                }
                let trim = if style.proportional() {
                    face.trim(c, upright)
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
            ascent: size * 0.88,
            descent: size * 0.12,
            leading: (style.line_height - size).max(0.),
            writing_mode: style.writing_mode,
        })
    }
}
