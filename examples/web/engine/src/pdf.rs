//! 紙面に置いた字形を PDF に書き出す。

use std::collections::HashMap;
use std::num::NonZeroU32;

use krilla::action::{Action, LinkAction};
use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::configure::{ConfigurationBuilder, PdfVersion};
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Transform};
use krilla::image::Image;
use krilla::metadata::Metadata;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::{NumberingStyle, PageLabel, PageSettings};
use krilla::paint::{Fill, FillRule, LineCap, LineJoin, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use krilla::{Data, Document, SerializeSettings};

use crate::compose::{Composed, Landmark, Placed, Shape, Step};
use crate::picture::{self, Picture, Pictures};
use crate::press::Press;
use crate::text::{Faces, FACES};

/// 同じ行に続く字形か。
fn follows(before: &Placed, after: &Placed, vertical: bool) -> bool {
    let level = if vertical {
        (before.x, after.x)
    } else {
        (before.y, after.y)
    };
    let ahead = if vertical {
        after.y - before.y
    } else {
        after.x - before.x
    };
    before.face == after.face
        && before.color == after.color
        && before.size == after.size
        && before.sideways == after.sideways
        && (level.0 - level.1).abs() < 0.001
        && (0. ..before.size * 4.).contains(&ahead)
}

/// 塗りの色。`press` があれば印刷の色にする。
fn fill(color: [u8; 3], text: bool, press: Option<&Press>) -> Fill {
    if let Some(press) = press {
        return press.fill(color, text);
    }
    let [red, green, blue] = color;
    Fill {
        paint: rgb::Color::new(red, green, blue).into(),
        ..Fill::default()
    }
}

/// 続く字形を一つの命令にまとめる。位置は送りで表すので、一字ずつ置いた場合と変わらない。
fn paint(surface: &mut Surface, shape: &Shape, press: Option<&Press>) {
    let fill = fill(shape.color, false, press);
    let color = fill.paint.clone();
    surface.set_fill(shape.stroke.is_none().then_some(fill));
    surface.set_stroke(shape.stroke.map(|width| Stroke {
        paint: color,
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }));
    let mut path = PathBuilder::new();
    for step in &shape.steps {
        match *step {
            Step::Move(x, y) => path.move_to(x, y),
            Step::Line(x, y) => path.line_to(x, y),
            Step::Curve([a, b, c, d, x, y]) => path.cubic_to(a, b, c, d, x, y),
            Step::Close => path.close(),
        }
    }
    if let Some(path) = path.finish() {
        surface.draw_path(&path);
    }
}

fn draw(
    surface: &mut Surface<'_>,
    glyphs: &[Placed],
    font: &Font,
    vertical: bool,
    press: Option<&Press>,
) {
    let Some(first) = glyphs.first() else { return };
    let mut text = String::new();
    let run: Vec<_> = glyphs
        .iter()
        .enumerate()
        .map(|(i, glyph)| {
            let start = text.len();
            text.push_str(&glyph.text);
            let ahead = glyphs.get(i + 1).map_or(1., |next| {
                let ahead = if vertical {
                    next.y - glyph.y
                } else {
                    next.x - glyph.x
                };
                ahead / glyph.size
            });
            // 倒した文字は、座標ごと回してから横書きとして置く。
            let (x, y) = if vertical && !glyph.sideways {
                (0., -ahead)
            } else {
                (ahead, 0.)
            };
            KrillaGlyph::new(
                GlyphId::new(glyph.glyph),
                x,
                0.,
                0.,
                y,
                start..text.len(),
                None,
            )
        })
        .collect();
    surface.set_fill(Some(fill(first.color, true, press)));
    let mut at = Point::from_xy(first.x, first.y);
    if first.sideways {
        surface.push_transform(&Transform::from_row(0., 1., -1., 0., first.x, first.y));
        at = Point::from_xy(0., 0.);
    }
    surface.draw_glyphs(at, &run, font.clone(), &text, first.size, false);
    if first.sideways {
        surface.pop();
    }
}

fn destination(heading: &Landmark, margin: f32) -> XyzDestination {
    XyzDestination::new(heading.page, Point::from_xy(0., heading.top + margin))
}

/// 見出しから、PDF の画面の横に出るしおりを作る。
fn outline(headings: &[Landmark], margin: f32) -> Outline {
    fn children(headings: &[Landmark], margin: f32, push: &mut dyn FnMut(OutlineNode)) {
        let mut rest = headings;
        while let Some((first, tail)) = rest.split_first() {
            let inside = tail.iter().take_while(|h| h.depth > first.depth).count();
            let mut node = OutlineNode::new(first.text.clone(), destination(first, margin));
            children(&tail[..inside], margin, &mut |child| node.push_child(child));
            push(node);
            rest = &tail[inside..];
        }
    }
    let mut outline = Outline::new();
    children(headings, margin, &mut |node| outline.push_child(node));
    outline
}

pub fn write(
    composed: &Composed,
    faces: &Faces,
    pictures: &Pictures,
    vertical: bool,
    press: Option<&Press>,
) -> Result<Vec<u8>, String> {
    let mut fonts: [Option<Font>; FACES] = Default::default();
    let mut document = match press {
        // PDF/X-4 は PDF 1.6 をもとにしている。
        Some(_) => Document::new_with(SerializeSettings {
            configuration: ConfigurationBuilder::new()
                .with_version(PdfVersion::Pdf16)
                .finish()
                .map_err(|error| format!("{error:?}"))?,
            ..SerializeSettings::default()
        }),
        None => Document::new(),
    };
    let margin = press.map_or(0., Press::margin);
    let mut metadata = Metadata::new().language("ja".into()).creator("Kumi".into());
    let untitled = press.map(|_| "無題");
    if let Some(title) = composed.title.as_deref().or(untitled) {
        metadata = metadata.title(title.into());
    }
    if let Some(press) = press {
        metadata = metadata.creation_date(press.date());
    }
    document.set_metadata(metadata);
    // 同じ画像を何度も使っても、同じ細かさなら一度だけ書き出す。
    let mut images: HashMap<(usize, u32), Image> = HashMap::new();
    let mut convert = |picture: &Picture, across: f32| {
        let Some(press) = press else {
            return Ok(picture.image.clone());
        };
        let key = (std::ptr::from_ref(picture) as usize, across.to_bits());
        if let Some(image) = images.get(&key) {
            return Ok(image.clone());
        }
        let image = match picture.decode()? {
            Some(pixels) => press.image(&pixels, across * picture.scale())?,
            None => picture.image.clone(),
        };
        images.insert(key, image.clone());
        Ok(image)
    };
    let (width, height) = (composed.width, composed.height);
    for content in &composed.pages {
        let mut extended = None;
        let content = match press {
            Some(press) => {
                let page = extended.insert(content.clone());
                press.extend(page, width, height);
                &*page
            }
            None => content,
        };
        let mut settings = PageSettings::from_wh(width + margin * 2., height + margin * 2.)
            .ok_or("用紙の寸法が正しくありません。")?;
        let around = |out: f32| {
            let (at, more) = (margin - out, out * 2.);
            Rect::from_xywh(at, at, width + more, height + more)
        };
        if let Some(press) = press {
            settings = settings
                .with_trim_box(around(0.))
                .with_bleed_box(around(press.bleed()));
        }
        let settings = settings.with_page_label(match content.number {
            Some(number) => PageLabel::new(
                Some(NumberingStyle::Arabic),
                None,
                u32::try_from(number).ok().and_then(NonZeroU32::new),
            ),
            None => PageLabel::new(None, Some("表紙".into()), None),
        });
        let mut page = document.start_page_with(settings);
        let mut surface = page.surface();
        if let Some(press) = press {
            surface.push_transform(&Transform::from_translate(margin, margin));
            press.mark(&mut surface, width, height);
            let bleed = press.bleed();
            let mut path = PathBuilder::new();
            let rect = Rect::from_xywh(-bleed, -bleed, width + bleed * 2., height + bleed * 2.);
            path.push_rect(rect.ok_or("用紙の寸法が正しくありません。")?);
            let path = path.finish().ok_or("用紙の寸法が正しくありません。")?;
            surface.push_clip_path(&path, &FillRule::NonZero);
        }
        picture::write(pictures, &mut surface, content, false, &mut convert)?;
        for &([x, y, width, height], color) in &content.rules {
            surface.set_fill(Some(fill(color, false, press)));
            if let Some(rect) = Rect::from_xywh(x, y, width, height) {
                let mut path = PathBuilder::new();
                path.push_rect(rect);
                if let Some(path) = path.finish() {
                    surface.draw_path(&path);
                }
            }
        }
        picture::write(pictures, &mut surface, content, true, &mut convert)?;
        for shape in &content.shapes {
            paint(&mut surface, shape, press);
        }
        surface.set_stroke(None);
        // 縦に続く字形と横に続く字形が混ざるので、縦書きでも縦中横とページ番号は横にまとめる。
        let mut rest = content.glyphs.as_slice();
        while let Some(first) = rest.first() {
            let down =
                vertical && (first.sideways || rest.get(1).is_none_or(|next| next.y != first.y));
            let count = 1 + rest
                .windows(2)
                .take_while(|pair| follows(&pair[0], &pair[1], down))
                .count();
            let (run, next) = rest.split_at(count);
            let slot = fonts
                .get_mut(first.face)
                .ok_or("書体の番号が正しくありません。")?;
            if slot.is_none() {
                *slot = faces.get(first.face).and_then(|face| {
                    let weight = face.weight.map(|weight| (Tag::new(b"wght"), weight));
                    let data = Data::from(face.bytes.clone());
                    Font::new_variable(data, face.index, weight.as_slice())
                });
            }
            let font = slot.as_ref().ok_or("書体を読み込めませんでした。")?;
            draw(&mut surface, run, font, down, press);
            rest = next;
        }
        if press.is_some() {
            surface.pop();
            surface.pop();
        }
        surface.finish();
        // 紙に刷らないリンクは、PDF/X では紙面に置けない。
        let links = content.links.iter().filter(|_| press.is_none());
        for &([x, y, width, height], heading) in links {
            let target = composed.headings.get(heading).map(|to| destination(to, 0.));
            let rect = Rect::from_xywh(x, y, width, height);
            if let (Some(rect), Some(target)) = (rect, target) {
                let link = LinkAnnotation::new(rect, Target::Destination(target.into()));
                page.add_annotation(Annotation::new_link(link, None));
            }
        }
        let urls = content.urls.iter().filter(|_| press.is_none());
        for ([x, y, width, height], url) in urls {
            if let Some(rect) = Rect::from_xywh(*x, *y, *width, *height) {
                let target = Target::Action(Action::from(LinkAction::new(url.clone())));
                page.add_annotation(Annotation::new_link(
                    LinkAnnotation::new(rect, target),
                    None,
                ));
            }
        }
        page.finish();
    }
    document.set_outline(outline(&composed.headings, margin));
    let bytes = document
        .finish()
        .map_err(|error| format!("PDF を作れませんでした（{error:?}）。"))?;
    match press {
        Some(press) => press.seal(&bytes),
        None => Ok(bytes),
    }
}
