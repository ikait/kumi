//! 印刷所に渡す PDF。色を CMYK に変え、塗り足しとトンボを付け、PDF/X-4 の決まりに合わせる。

use std::io::Write;
use std::sync::Arc;

use flate2::{write::ZlibEncoder, Compression};
use krilla::color::{cmyk, separation};
use krilla::geom::PathBuilder;
use krilla::image::{BitsPerComponent, CustomImage, Image, ImageColorspace};
use krilla::metadata::DateTime;
use krilla::num::NormalizedF32;
use krilla::paint::{Fill, Stroke};
use krilla::surface::Surface;
use krilla::Data;
use moxcms::{
    ColorProfile, DataColorSpace, Layout, ProfileText, RenderingIntent, Transform8BitExecutor,
    TransformOptions,
};
use serde::Deserialize;

use crate::chart::Trouble;
use crate::compose::{Composed, Page};
use crate::picture::{Pictures, Pixels};

const POINTS: f32 = 72. / 25.4;
/// 紙の端とみなす、端からのずれ。
const EDGE: f32 = 0.5;
/// トンボの線の長さと太さ、線の外側に残す余白。
const MARK: f32 = 10. * POINTS;
const MARK_WIDTH: f32 = 0.3;
const MARGIN: f32 = 2. * POINTS;
/// 写真の解像度。これを下回れば知らせ、目標の 2 倍以上あれば目標まで減らす。
const COARSE: f32 = 250.;
const FINE: f32 = 350.;
/// 断裁のずれで切れるおそれのある、端からの距離。
const SAFE: f32 = 3. * POINTS;
/// 墨だけの文字に付ける目印の不透明度。書き出した後で、重ね刷りの指定に置き換える。
const OVERPRINT: f32 = 0.998;

/// 入稿用の PDF の設定。
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    /// 塗り足しの幅（mm）。
    pub bleed: f32,
    /// トンボを付ける。
    pub marks: bool,
    /// 書き出した日時。協定世界時の年、月、日、時、分、秒。
    pub date: Option<[u16; 6]>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            bleed: 3.,
            marks: true,
            date: None,
        }
    }
}

/// 紙に刷る色への変換。
pub struct Press {
    profile: Vec<u8>,
    name: String,
    colors: Arc<Transform8BitExecutor>,
    target: ColorProfile,
    /// 灰色の明るさごとの、墨の量。
    black: [u8; 256],
    bleed: f32,
    marks: bool,
    /// 書き出した日時。
    date: [u16; 6],
}

fn options(intent: RenderingIntent) -> TransformOptions {
    TransformOptions {
        rendering_intent: intent,
        ..TransformOptions::default()
    }
}

fn name(profile: &ColorProfile) -> String {
    match &profile.description {
        Some(ProfileText::PlainString(text)) => text.clone(),
        Some(ProfileText::Localizable(texts)) => {
            let english = texts.iter().find(|text| text.language == "en");
            let text = english.or(texts.first());
            text.map(|text| text.value.clone()).unwrap_or_default()
        }
        Some(ProfileText::Description(text)) => text.ascii_string.clone(),
        None => String::new(),
    }
    .trim_matches(['\0', ' '])
    .to_owned()
}

/// ICC に登録された印刷条件の名前。
fn condition(name: &str) -> Option<&'static str> {
    let name = name.to_lowercase();
    [
        ("japan color 2011 coated", "JCS2011"),
        ("japancolor2011coated", "JCS2011"),
        ("japan color 2001 coated", "JC200103"),
        ("japan color 2001 uncoated", "JC200104"),
        ("iso coated v2", "FOGRA39"),
        ("coated fogra39", "FOGRA39"),
        ("pso coated v3", "FOGRA51"),
    ]
    .into_iter()
    .find(|(known, _)| name.starts_with(known))
    .map(|(_, condition)| condition)
}

/// 読み込んだ色の定義の名前。使えないものは、その理由を返す。
pub fn read(bytes: &[u8]) -> Result<String, String> {
    Press::new(bytes, Settings::default()).map(|press| press.name)
}

impl Press {
    pub fn new(profile: &[u8], settings: Settings) -> Result<Self, String> {
        let unusable = "色の定義ファイルを読み込めませんでした。CMYK の印刷用の ICC プロファイルを選んでください。";
        let target = ColorProfile::new_from_slice(profile).map_err(|_| unusable)?;
        if target.color_space != DataColorSpace::Cmyk {
            return Err(unusable.into());
        }
        if !(0. ..=20.).contains(&settings.bleed) {
            return Err("塗り足しは 0〜20 mm で指定してください。".into());
        }
        let screen = ColorProfile::new_srgb();
        let colors = screen
            .create_transform_8bit(
                Layout::Rgb,
                &target,
                Layout::Rgba,
                options(RenderingIntent::Perceptual),
            )
            .map_err(|_| unusable)?;
        // 灰色は墨だけで刷る。紙の白と墨の黒の間で、同じ明るさになる量を選ぶ。
        let shown = target
            .create_transform_8bit(
                Layout::Rgba,
                &screen,
                Layout::Rgb,
                options(RenderingIntent::RelativeColorimetric),
            )
            .map_err(|_| unusable)?;
        let inks: Vec<u8> = (0..=255).flat_map(|k| [0, 0, 0, k]).collect();
        let mut seen = vec![0; 256 * 3];
        shown
            .transform(&inks, &mut seen)
            .map_err(|_| unusable.to_owned())?;
        let linear = |value: u8| (f32::from(value) / 255.).powf(2.2);
        let light: Vec<f32> = seen
            .as_chunks::<3>()
            .0
            .iter()
            .map(|rgb| linear(rgb[1]))
            .collect();
        let (paper, solid) = (light[0], light[255]);
        if paper - solid < 0.1 {
            return Err(unusable.into());
        }
        let mut black = [0; 256];
        for (gray, amount) in black.iter_mut().enumerate() {
            let wanted = solid + linear(gray as u8) * (paper - solid);
            let distance = |k: &usize| (light[*k] - wanted).abs();
            let closest = (0..256).min_by(|a, b| distance(a).total_cmp(&distance(b)));
            *amount = closest.unwrap_or(0) as u8;
        }
        (black[0], black[255]) = (255, 0);
        Ok(Self {
            profile: profile.to_vec(),
            name: name(&target),
            colors,
            target,
            black,
            bleed: settings.bleed * POINTS,
            marks: settings.marks,
            date: settings.date.unwrap_or([2000, 1, 1, 0, 0, 0]),
        })
    }

    pub fn date(&self) -> DateTime {
        let [year, month, day, hour, minute, second] = self.date;
        let short = |value: u16| u8::try_from(value).unwrap_or(0);
        DateTime::new(year)
            .month(short(month))
            .day(short(day))
            .hour(short(hour))
            .minute(short(minute))
            .second(short(second))
            .utc_offset_hour(0)
            .utc_offset_minute(0)
    }

    pub fn bleed(&self) -> f32 {
        self.bleed
    }

    /// 仕上がりの左上から、紙面の左上までの距離。
    pub fn margin(&self) -> f32 {
        if self.marks {
            self.bleed + MARK + MARGIN
        } else {
            self.bleed
        }
    }

    pub fn ink(&self, color: [u8; 3]) -> [u8; 4] {
        if color == [255; 3] {
            return [0; 4];
        }
        if color[0] == color[1] && color[1] == color[2] {
            return [0, 0, 0, self.black[usize::from(color[0])]];
        }
        let mut ink = [0; 4];
        // 一色の変換は、寸法が合うので失敗しない。
        let _ = self.colors.transform(&color, &mut ink);
        ink
    }

    pub fn fill(&self, color: [u8; 3], text: bool) -> Fill {
        let ink @ [c, m, y, k] = self.ink(color);
        let over = text && ink == [0, 0, 0, 255];
        Fill {
            paint: cmyk::Color::new(c, m, y, k).into(),
            opacity: NormalizedF32::new(if over { OVERPRINT } else { 1. })
                .unwrap_or(NormalizedF32::ONE),
            ..Fill::default()
        }
    }

    /// 端に届く画像と塗りを、塗り足しの外側まで広げる。
    pub fn extend(&self, page: &mut Page, width: f32, height: f32) {
        let extended = |[x, y, across, down]: [f32; 4]| {
            let (mut left, mut top, mut right, mut bottom) = (x, y, x + across, y + down);
            if left <= EDGE {
                left = left.min(-self.bleed);
            }
            if top <= EDGE {
                top = top.min(-self.bleed);
            }
            if right >= width - EDGE {
                right = right.max(width + self.bleed);
            }
            if bottom >= height - EDGE {
                bottom = bottom.max(height + self.bleed);
            }
            [left, top, right - left, bottom - top]
        };
        for (rect, _) in &mut page.rules {
            *rect = extended(*rect);
        }
        for image in page.images.iter_mut().filter(|image| !image.chart) {
            let rect = extended(image.rect);
            image.cropped |= rect != image.rect;
            image.rect = rect;
        }
    }

    /// 断裁の位置を示すトンボを、仕上がりの左上を原点として描く。
    pub fn mark(&self, surface: &mut Surface, width: f32, height: f32) {
        if !self.marks {
            return;
        }
        // どの版にも出る色で描く。
        let space = separation::SeparationSpace::new(
            separation::SeparationColorant::AllColorants,
            cmyk::Color::new(255, 255, 255, 255).into(),
        );
        surface.set_fill(None);
        surface.set_stroke(Some(Stroke {
            paint: krilla::color::Color::from(separation::Color::new(255, space)).into(),
            width: MARK_WIDTH,
            ..Stroke::default()
        }));
        let far = self.bleed + MARK;
        let mut path = PathBuilder::new();
        let mut line = |points: &[(f32, f32)]| {
            for (index, &(x, y)) in points.iter().enumerate() {
                if index == 0 {
                    path.move_to(x, y);
                } else {
                    path.line_to(x, y);
                }
            }
        };
        for (x, right) in [(0., -1.), (width, 1.)] {
            for (y, down) in [(0., -1.), (height, 1.)] {
                // 仕上がりの線と塗り足しの線を、それぞれ角で折る。
                let (out_x, out_y) = (x + self.bleed * right, y + self.bleed * down);
                let (far_x, far_y) = (x + far * right, y + far * down);
                line(&[(far_x, y), (out_x, y), (out_x, far_y)]);
                line(&[(far_x, out_y), (x, out_y), (x, far_y)]);
            }
        }
        let half = MARK;
        for (y, down) in [(0., -1.), (height, 1.)] {
            let (x, near) = (width / 2., self.bleed + MARK * 0.3);
            line(&[(x, y + self.bleed * down), (x, y + far * down)]);
            line(&[(x - half, y + near * down), (x + half, y + near * down)]);
        }
        for (x, right) in [(0., -1.), (width, 1.)] {
            let (y, near) = (height / 2., self.bleed + MARK * 0.3);
            line(&[(x + self.bleed * right, y), (x + far * right, y)]);
            line(&[(x + near * right, y - half), (x + near * right, y + half)]);
        }
        if let Some(path) = path.finish() {
            surface.draw_path(&path);
        }
        surface.set_stroke(None);
    }

    /// 画像を印刷の色に変える。`across` は紙面での幅（pt）。
    pub fn image(&self, pixels: &Pixels, across: f32) -> Result<Image, String> {
        let failed = "画像の色を変えられませんでした。";
        let step = (pixels.size.0 as f32 / (across / 72.) / FINE)
            .floor()
            .max(1.) as usize;
        let shrunk = (step > 1).then(|| pixels.shrink(step));
        let pixels = shrunk.as_ref().unwrap_or(pixels);
        let (width, height) = pixels.size;
        let neutral = |rgb: &[u8; 3]| rgb[0] == rgb[1] && rgb[1] == rgb[2];
        let gray = pixels.color.as_chunks::<3>().0.iter().all(neutral);
        let color: Vec<u8> = if gray {
            let rgb = pixels.color.as_chunks::<3>().0.iter();
            rgb.map(|rgb| 255 - self.black[usize::from(rgb[0])])
                .collect()
        } else {
            let own = pixels.profile.as_deref().and_then(|profile| {
                let source = ColorProfile::new_from_slice(profile).ok()?;
                (source.color_space == DataColorSpace::Rgb).then_some(source)
            });
            let own = own.and_then(|source| {
                let options = options(RenderingIntent::Perceptual);
                source
                    .create_transform_8bit(Layout::Rgb, &self.target, Layout::Rgba, options)
                    .ok()
            });
            let mut inks = vec![0; width * height * 4];
            own.as_ref()
                .unwrap_or(&self.colors)
                .transform(&pixels.color, &mut inks)
                .map_err(|_| failed)?;
            inks
        };
        let small = u16::try_from(width).ok().zip(u16::try_from(height).ok());
        if let (true, Some((across, down))) = (pixels.photo, small) {
            let mut bytes = vec![];
            let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, 95);
            encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::F_1_1);
            let kind = if gray {
                jpeg_encoder::ColorType::Luma
            } else {
                jpeg_encoder::ColorType::Cmyk
            };
            encoder
                .encode(&color, across, down, kind)
                .map_err(|_| failed)?;
            return Image::from_jpeg(Data::from(bytes), true);
        }
        let raster = Raster(Arc::new(Channels {
            color,
            alpha: pixels.alpha.clone(),
            size: (width as u32, height as u32),
            gray,
        }));
        Image::from_custom(raster, true)
    }

    /// 書き出した PDF に、PDF/X-4 に必要な情報を加える。
    pub fn seal(&self, pdf: &[u8]) -> Result<Vec<u8>, String> {
        let failed = "入稿用の PDF を作れませんでした。";
        let mut file = File::read(pdf).ok_or(failed)?;
        let version = "PDF/X-4";
        let profile = file.next();
        let intent = profile + 1;
        file.edit(b"/Type/Catalog", |body| {
            insert(body, &format!("/OutputIntents[{intent} 0 R]"))
        })
        .ok_or(failed)?;
        file.edit_at(file.info, |body| {
            insert(body, &format!("/GTS_PDFXVersion({version})/Trapped/False"))
        })
        .ok_or(failed)?;
        file.edit(b"/Subtype/XML", |body| {
            let text = String::from_utf8(body.to_vec()).ok()?;
            let (_, xml) = text.split_once("stream\n")?;
            let (xml, _) = xml.rsplit_once("\nendstream")?;
            let (before, after) = xml.split_once("</rdf:RDF>")?;
            let [year, month, day, hour, minute, second] = self.date;
            let date = format!(
                "{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}+00:00"
            );
            let added = format!(
                "<rdf:Description rdf:about=\"\" xmlns:pdfxid=\"http://www.npes.org/pdfx/ns/id/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:xmpMM=\"http://ns.adobe.com/xap/1.0/mm/\"><pdfxid:GTS_PDFXVersion>{version}</pdfxid:GTS_PDFXVersion><pdf:Trapped>False</pdf:Trapped><xmp:MetadataDate>{date}</xmp:MetadataDate><xmpMM:VersionID>1</xmpMM:VersionID></rdf:Description>"
            );
            // 校正用ではなく、印刷に使う版であることを示す。
            let before = before.replace(
                "<xmpMM:RenditionClass>proof<",
                "<xmpMM:RenditionClass>default<",
            );
            let xml = format!("{before}{added}</rdf:RDF>{after}");
            let length = xml.len();
            Some(
                format!("<</Type/Metadata/Subtype/XML/Length {length}>>\nstream\n{xml}\nendstream")
                    .into_bytes(),
            )
        })
        .ok_or(failed)?;
        // 墨だけの文字は、下の色を抜かずに重ねて刷る。版がずれても、文字の周りに白い隙間が出ない。
        let mark = format!("/ca {OVERPRINT}");
        file.edit(mark.as_bytes(), |body| {
            let text = String::from_utf8(body.to_vec()).ok()?;
            Some(text.replace(&mark, "/OP true/op true/OPM 1").into_bytes())
        });
        let mut packed = ZlibEncoder::new(vec![], Compression::best());
        packed.write_all(&self.profile).map_err(|_| failed)?;
        let packed = packed.finish().map_err(|_| failed)?;
        let mut stream = format!(
            "<</N 4/Filter/FlateDecode/Length {}>>\nstream\n",
            packed.len()
        )
        .into_bytes();
        stream.extend(packed);
        stream.extend(b"\nendstream");
        file.objects.push((profile, stream));
        let known = condition(&self.name);
        let registry = known.map_or(String::new(), |_| {
            "/RegistryName(http://www.color.org)".into()
        });
        let label = text(&self.name);
        let identifier = known.map_or_else(|| "(Custom)".into(), |known| format!("({known})"));
        file.objects.push((intent, format!("<</Type/OutputIntent/S/GTS_PDFX/OutputConditionIdentifier{identifier}/OutputCondition{label}/Info{label}{registry}/DestOutputProfile {profile} 0 R>>").into_bytes()));
        Ok(file.write())
    }
}

/// 印刷に出す前に、直したほうがよい点。
pub fn check(composed: &Composed, pictures: &Pictures) -> Vec<(usize, Trouble)> {
    let mut found = vec![];
    let (width, height) = (composed.width, composed.height);
    for (index, page) in composed.pages.iter().enumerate() {
        let mut trouble = |kind, name: &str, place, message| {
            let chart = name.to_owned();
            let trouble = Trouble {
                kind,
                chart,
                place,
                message,
            };
            found.push((index, trouble));
        };
        for image in page.images.iter().filter(|image| !image.chart) {
            let picture = image.key.as_ref().and_then(|key| pictures.get(key));
            let Some(picture) = picture else {
                let message = "画像が見つからないので、枠だけになります。".into();
                trouble("missing_image", &image.name, image.place, message);
                continue;
            };
            let [_, _, across, _] = image.drawn(picture.width, picture.height);
            let fineness = picture.width / (across / 72.);
            if fineness < COARSE {
                let size = fineness.round();
                let needed = (across / 72. * FINE).ceil();
                let message = format!("解像度が {size} ppi なので、粗く見えるおそれがあります。目安は 350 ppi です。幅が {needed} 画素以上の画像に替えるか、小さく置いてください。");
                trouble("low_resolution", &image.name, image.place, message);
            }
        }
        let near = |x: f32, y: f32| x < SAFE || y < SAFE || x > width - SAFE || y > height - SAFE;
        let text: String = page
            .glyphs
            .iter()
            .filter(|glyph| near(glyph.x, glyph.y))
            .map(|glyph| glyph.text.as_str())
            .take(12)
            .collect();
        if !text.is_empty() {
            let message = format!("「{text}」が、紙の端から 3 mm より近くにあります。断裁のずれで切れるおそれがあります。");
            trouble("near_edge", &text, Default::default(), message);
        }
    }
    found
}

/// PDF の文字列にする。
fn text(value: &str) -> String {
    let units = value.encode_utf16().map(|unit| format!("{unit:04X}"));
    format!("<FEFF{}>", units.collect::<String>())
}

/// 辞書の最後に項目を加える。
fn insert(body: &[u8], added: &str) -> Option<Vec<u8>> {
    let end = body.windows(2).rposition(|two| two == b">>")?;
    Some([&body[..end], added.as_bytes(), &body[end..]].concat())
}

/// PDF の中身を、番号の付いた部品に分けたもの。
struct File {
    header: Vec<u8>,
    objects: Vec<(usize, Vec<u8>)>,
    info: usize,
    trailer: String,
}

impl File {
    /// 相互参照表を一つだけ持つ PDF を読む。
    fn read(pdf: &[u8]) -> Option<Self> {
        let find = |mark: &[u8]| pdf.windows(mark.len()).rposition(|part| part == mark);
        let table = find(b"\nxref\n")? + 1;
        let tail = std::str::from_utf8(&pdf[table..]).ok()?;
        let (rows, tail) = tail.split_once("trailer\n")?;
        let (trailer, _) = tail.split_once("startxref")?;
        let mut places: Vec<(usize, usize)> = vec![];
        for (number, row) in rows.lines().skip(2).enumerate() {
            let mut words = row.split_whitespace();
            let (at, _, kind) = (words.next()?, words.next()?, words.next()?);
            if kind == "n" {
                places.push((at.parse().ok()?, number));
            }
        }
        places.sort_unstable();
        let ends = places.iter().skip(1).map(|(at, _)| *at).chain([table]);
        let mut objects = vec![];
        for (&(start, number), end) in places.iter().zip(ends) {
            let whole = pdf.get(start..end)?;
            let head = format!("{number} 0 obj\n");
            let close = whole.windows(7).rposition(|part| part == b"\nendobj")?;
            objects.push((
                number,
                whole[..close].strip_prefix(head.as_bytes())?.to_vec(),
            ));
        }
        let (_, info) = trailer.split_once("/Info ")?;
        let info = info.split_whitespace().next()?.parse().ok()?;
        Some(Self {
            header: pdf[..places.first()?.0].to_vec(),
            objects,
            info,
            trailer: trailer.trim().into(),
        })
    }

    fn next(&self) -> usize {
        let numbers = self.objects.iter().map(|(number, _)| number + 1);
        numbers.max().unwrap_or(1)
    }

    /// `mark` を辞書に持つ部品を書き換える。圧縮したデータの中は調べない。
    fn edit(&mut self, mark: &[u8], change: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Option<()> {
        let mut found = None;
        for (_, body) in &mut self.objects {
            let dictionary = body
                .windows(7)
                .position(|part| part == b"\nstream")
                .unwrap_or(body.len());
            if body[..dictionary]
                .windows(mark.len())
                .any(|part| part == mark)
            {
                *body = change(body)?;
                found = Some(());
            }
        }
        found
    }

    fn edit_at(&mut self, number: usize, change: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Option<()> {
        let (_, body) = self.objects.iter_mut().find(|(at, _)| *at == number)?;
        *body = change(body)?;
        Some(())
    }

    fn write(mut self) -> Vec<u8> {
        self.objects.sort_unstable_by_key(|(number, _)| *number);
        let old = format!("/Size {}", self.trailer_size());
        let size = self.next();
        let mut out = self.header;
        let mut rows = format!("xref\n0 {size}\n0000000000 65535 f\r\n");
        for (number, body) in &self.objects {
            rows += &format!("{:010} 00000 n\r\n", out.len());
            out.extend(format!("{number} 0 obj\n").bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        let start = out.len();
        let trailer = self.trailer.replacen(&old, &format!("/Size {size}"), 1);
        out.extend(format!("{rows}trailer\n{trailer}\nstartxref\n{start}\n%%EOF").bytes());
        out
    }

    fn trailer_size(&self) -> &str {
        let size = self.trailer.split_once("/Size ").map(|(_, rest)| rest);
        size.and_then(|rest| rest.split(['/', '>', ' ']).next())
            .unwrap_or_default()
    }
}

#[derive(Hash)]
struct Channels {
    color: Vec<u8>,
    alpha: Option<Vec<u8>>,
    size: (u32, u32),
    gray: bool,
}

/// 圧縮で劣化させずに書き出す画像。
#[derive(Clone, Hash)]
struct Raster(Arc<Channels>);

impl CustomImage for Raster {
    fn color_channel(&self) -> &[u8] {
        &self.0.color
    }

    fn alpha_channel(&self) -> Option<&[u8]> {
        self.0.alpha.as_deref()
    }

    fn bits_per_component(&self) -> BitsPerComponent {
        BitsPerComponent::Eight
    }

    fn size(&self) -> (u32, u32) {
        self.0.size
    }

    fn icc_profile(&self) -> Option<&[u8]> {
        None
    }

    fn color_space(&self) -> ImageColorspace {
        if self.0.gray {
            ImageColorspace::Luma
        } else {
            ImageColorspace::Cmyk
        }
    }
}
