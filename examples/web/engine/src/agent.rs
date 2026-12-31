//! AI エージェントが紙面を確かめるための、検査と PNG の書き出し。

use serde_json::{json, Value};
use skrifa::instance::Size;
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::MetadataProvider;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::compose::{Composed, Placed, Shape, Step};
use crate::picture::{self, Pictures};
use crate::text::Faces;
use crate::Engine;

struct Pen(PathBuilder);

impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.0.quad_to(x1, y1, x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.0.cubic_to(x1, y1, x2, y2, x, y);
    }
    fn close(&mut self) {
        self.0.close();
    }
}

fn outline(faces: &Faces, glyph: &Placed) -> Option<tiny_skia::Path> {
    let (font, location) = faces.get(glyph.face)?.outlines()?;
    let shape = font
        .outline_glyphs()
        .get(skrifa::GlyphId::new(glyph.glyph))?;
    let mut pen = Pen(PathBuilder::new());
    let settings = DrawSettings::unhinted(Size::new(1.), &location);
    shape.draw(settings, &mut pen).ok()?;
    pen.0.finish()
}

fn contour(shape: &Shape) -> Option<tiny_skia::Path> {
    let mut path = PathBuilder::new();
    for step in &shape.steps {
        match *step {
            Step::Move(x, y) => path.move_to(x, y),
            Step::Line(x, y) => path.line_to(x, y),
            Step::Curve([a, b, c, d, x, y]) => path.cubic_to(a, b, c, d, x, y),
            Step::Close => path.close(),
        }
    }
    path.finish()
}

fn draw(
    composed: &Composed,
    faces: &Faces,
    pictures: &Pictures,
    page: usize,
    width: u32,
) -> Result<Vec<u8>, String> {
    let count = composed.pages.len();
    let content = page
        .checked_sub(1)
        .and_then(|index| composed.pages.get(index))
        .ok_or_else(|| format!("{page} ページ目はありません。全 {count} ページです。"))?;
    let scale = width as f32 / composed.width;
    let mut image = Pixmap::new(width, (composed.height * scale).round() as u32)
        .ok_or("画像の幅が正しくありません。")?;
    image.fill(Color::WHITE);
    picture::paint(pictures, &mut image, content, scale, false);
    let mut paint = Paint::default();
    for &([x, y, width, height], [red, green, blue]) in &content.rules {
        paint.set_color_rgba8(red, green, blue, 255);
        if let Some(rect) = Rect::from_xywh(x, y, width, height) {
            image.fill_rect(rect, &paint, Transform::from_scale(scale, scale), None);
        }
    }
    picture::paint(pictures, &mut image, content, scale, true);
    for shape in &content.shapes {
        let [red, green, blue] = shape.color;
        paint.set_color_rgba8(red, green, blue, 255);
        let Some(path) = contour(shape) else {
            continue;
        };
        let place = Transform::from_scale(scale, scale);
        match shape.stroke {
            Some(width) => {
                let stroke = Stroke {
                    width,
                    line_cap: LineCap::Round,
                    line_join: LineJoin::Round,
                    ..Stroke::default()
                };
                image.stroke_path(&path, &paint, &stroke, place, None);
            }
            None => image.fill_path(&path, &paint, FillRule::Winding, place, None),
        }
    }
    for glyph in &content.glyphs {
        let Some(path) = outline(faces, glyph) else {
            continue;
        };
        let (unit, x, y) = (glyph.size * scale, glyph.x * scale, glyph.y * scale);
        let [red, green, blue] = glyph.color;
        paint.set_color_rgba8(red, green, blue, 255);
        // 輪郭は上向きを正とする。
        let place = if glyph.sideways {
            Transform::from_row(0., unit, unit, 0., x, y)
        } else {
            Transform::from_row(unit, 0., 0., -unit, x, y)
        };
        image.fill_path(&path, &paint, FillRule::Winding, place, None);
    }
    image
        .encode_png()
        .map_err(|error| format!("画像を作れませんでした（{error}）。"))
}

/// 直すべき点を、ページと対象の文字とともに挙げる。
fn issues(composed: &Composed, pictures: &Pictures) -> Vec<Value> {
    let mut issues = vec![];
    if !composed.missing.is_empty() {
        let text: String = composed.missing.iter().collect();
        issues.push(json!({
            "kind": "missing_glyph", "text": text,
            "message": "書体に字形がなく、紙面に出ない文字です。別の文字に替えてください。",
        }));
    }
    if composed.untitled_cover {
        issues.push(json!({
            "kind": "untitled_cover", "page": 1,
            "message": "表紙に題名がありません。設定の title に題名を入れるか、原稿の最初に「# 題名」を書いてください。",
        }));
    }
    if composed.empty_contents {
        issues.push(json!({
            "kind": "empty_contents",
            "message": "見出しがないので、目次を付けていません。原稿に見出しを加えるか、目次の設定を外してください。",
        }));
    }
    for (index, page) in composed.pages.iter().enumerate() {
        for trouble in &page.troubles {
            issues.push(json!({
                "kind": trouble.kind, "page": index + 1, "text": trouble.chart,
                "message": trouble.message,
            }));
        }
        for image in page.images.iter().filter(|image| !image.chart) {
            let Some(picture) = image.key.as_ref().and_then(|key| pictures.get(key)) else {
                issues.push(json!({
                    "kind": "missing_image", "page": index + 1, "text": image.name,
                    "message": "画像が見つからず、枠だけを置いています。画像を加えるか、名前を直してください。",
                }));
                continue;
            };
            let density = picture.width / (image.rect[2] / 72.);
            if density < 120. {
                issues.push(json!({
                    "kind": "coarse_image", "page": index + 1, "text": image.name,
                    "message": format!(
                        "印刷すると粗く見えます（{} dpi）。150 dpi 以上になるように、小さく置くか、大きな画像に替えてください。",
                        density.round()
                    ),
                }));
            }
        }
        if page.narrow_table {
            issues.push(json!({
                "kind": "narrow_table", "page": index + 1,
                "message": "表の列が狭く、語の途中で改行しています。列を減らすか、段数を減らすか、用紙を横にしてください。列の幅を指定しているなら、その列を広げてください。",
            }));
        }
        if page.broken_table {
            issues.push(json!({
                "kind": "broken_merge", "page": index + 1,
                "message": "表の「<」か「^」で、セルを結合できません。左か上につなぐセルがあり、結合した全体が長方形になるように直してください。見出しと本文の行はつなげません。文字として出すなら「\\<」「\\^」と書いてください。",
            }));
        }
        for text in &page.overflow {
            issues.push(json!({
                "kind": "overflow", "page": index + 1, "text": text,
                "message": "行に収まらず、余白にはみ出しています。語を短くするか、文字を小さくしてください。",
            }));
        }
        for text in &page.stranded {
            issues.push(json!({
                "kind": "stranded_heading", "page": index + 1, "text": text,
                "message": "見出しが段の最後に残り、本文と離れています。前後の文章の量か余白を変えてください。",
            }));
        }
    }
    let count = composed.pages.len();
    if let Some(page) = composed
        .pages
        .last()
        .filter(|page| count > 1 && page.fill < 0.2)
    {
        issues.push(json!({
            "kind": "short_last_page", "page": count,
            "message": format!(
                "最後のページは {}% しか埋まっていません。文章を減らすか、余白や行送りを詰めると前のページに収まることがあります。",
                (page.fill * 100.).round()
            ),
        }));
    }
    issues
}

impl Engine {
    pub fn check(&self) -> Result<String, String> {
        let (composed, _) = self.composed.as_ref().ok_or("先に紙面を組んでください。")?;
        Ok(json!({
            "pages": composed.pages.len(),
            "lastPageFill": composed.pages.last().map(|page| (f64::from(page.fill) * 100.).round() / 100.),
            "headings": composed.headings.iter().map(|heading| json!({
                "text": heading.text, "depth": heading.depth, "page": heading.page + 1,
            })).collect::<Vec<_>>(),
            "issues": issues(composed, &self.pictures),
        })
        .to_string())
    }

    /// 1 から数えたページを、指定した画素数の幅で描く。
    pub fn png(&self, page: usize, width: u32) -> Result<Vec<u8>, String> {
        let (composed, _) = self.composed.as_ref().ok_or("先に紙面を組んでください。")?;
        let faces = self
            .faces
            .as_ref()
            .ok_or("書体がまだ読み込まれていません。")?;
        draw(
            composed,
            faces,
            &self.pictures,
            page,
            width.clamp(200, 2400),
        )
    }
}
