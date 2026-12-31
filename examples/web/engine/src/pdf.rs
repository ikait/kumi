//! 紙面に置いた字形を PDF に書き出す。

use std::num::NonZeroU32;

use krilla::annotation::{Annotation, LinkAnnotation, Target};
use krilla::color::rgb;
use krilla::destination::XyzDestination;
use krilla::geom::{PathBuilder, Point, Rect, Transform};
use krilla::metadata::Metadata;
use krilla::outline::{Outline, OutlineNode};
use krilla::page::{NumberingStyle, PageLabel, PageSettings};
use krilla::paint::{Fill, LineCap, LineJoin, Stroke};
use krilla::surface::Surface;
use krilla::text::{Font, GlyphId, KrillaGlyph, Tag};
use krilla::{Data, Document};

use crate::compose::{Composed, Landmark, Placed, Shape, Step};
use crate::picture::Pictures;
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

/// 続く字形を一つの命令にまとめる。位置は送りで表すので、一字ずつ置いた場合と変わらない。
fn paint(surface: &mut Surface, shape: &Shape) {
    let [red, green, blue] = shape.color;
    let color = rgb::Color::new(red, green, blue);
    surface.set_fill(shape.stroke.is_none().then(|| Fill {
        paint: color.into(),
        ..Fill::default()
    }));
    surface.set_stroke(shape.stroke.map(|width| Stroke {
        paint: color.into(),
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

fn draw(surface: &mut Surface<'_>, glyphs: &[Placed], font: &Font, vertical: bool) {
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
    let [red, green, blue] = first.color;
    surface.set_fill(Some(Fill {
        paint: rgb::Color::new(red, green, blue).into(),
        ..Fill::default()
    }));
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

fn destination(heading: &Landmark) -> XyzDestination {
    XyzDestination::new(heading.page, Point::from_xy(0., heading.top))
}

/// 見出しから、PDF の画面の横に出るしおりを作る。
fn outline(headings: &[Landmark]) -> Outline {
    fn children(headings: &[Landmark], push: &mut dyn FnMut(OutlineNode)) {
        let mut rest = headings;
        while let Some((first, tail)) = rest.split_first() {
            let inside = tail.iter().take_while(|h| h.depth > first.depth).count();
            let mut node = OutlineNode::new(first.text.clone(), destination(first));
            children(&tail[..inside], &mut |child| node.push_child(child));
            push(node);
            rest = &tail[inside..];
        }
    }
    let mut outline = Outline::new();
    children(headings, &mut |node| outline.push_child(node));
    outline
}

pub fn write(
    composed: &Composed,
    faces: &Faces,
    pictures: &Pictures,
    vertical: bool,
) -> Result<Vec<u8>, String> {
    let mut fonts: [Option<Font>; FACES] = Default::default();
    let mut document = Document::new();
    let mut metadata = Metadata::new().language("ja".into()).creator("Kumi".into());
    if let Some(title) = &composed.title {
        metadata = metadata.title(title.clone());
    }
    document.set_metadata(metadata);
    for content in &composed.pages {
        let settings = PageSettings::from_wh(composed.width, composed.height)
            .ok_or("用紙の寸法が正しくありません。")?
            .with_page_label(match content.number {
                Some(number) => PageLabel::new(
                    Some(NumberingStyle::Arabic),
                    None,
                    u32::try_from(number).ok().and_then(NonZeroU32::new),
                ),
                None => PageLabel::new(None, Some("表紙".into()), None),
            });
        let mut page = document.start_page_with(settings);
        let mut surface = page.surface();
        for image in &content.images {
            if let Some(picture) = image.key.as_ref().and_then(|key| pictures.get(key)) {
                picture.write(&mut surface, image.rect);
            }
        }
        for &([x, y, width, height], [red, green, blue]) in &content.rules {
            surface.set_fill(Some(Fill {
                paint: rgb::Color::new(red, green, blue).into(),
                ..Fill::default()
            }));
            if let Some(rect) = Rect::from_xywh(x, y, width, height) {
                let mut path = PathBuilder::new();
                path.push_rect(rect);
                if let Some(path) = path.finish() {
                    surface.draw_path(&path);
                }
            }
        }
        for shape in &content.shapes {
            paint(&mut surface, shape);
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
            draw(&mut surface, run, font, down);
            rest = next;
        }
        surface.finish();
        for &([x, y, width, height], heading) in &content.links {
            let target = composed.headings.get(heading).map(destination);
            let rect = Rect::from_xywh(x, y, width, height);
            if let (Some(rect), Some(target)) = (rect, target) {
                let link = LinkAnnotation::new(rect, Target::Destination(target.into()));
                page.add_annotation(Annotation::new_link(link, None));
            }
        }
        page.finish();
    }
    document.set_outline(outline(&composed.headings));
    document
        .finish()
        .map_err(|error| format!("PDF を作れませんでした（{error:?}）。"))
}
