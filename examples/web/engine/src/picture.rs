//! 画像の読み込み。JPEG と PNG を扱い、写真の向きの情報も読む。

use std::collections::HashMap;

use krilla::geom::{PathBuilder, Rect, Size, Transform};
use krilla::image::Image;
use krilla::paint::FillRule;
use krilla::surface::Surface;
use krilla::Data;
use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};

use crate::compose::Page;

pub struct Picture {
    pub(crate) image: Image,
    /// 向きを直した後の画素数。
    pub width: f32,
    pub height: f32,
    orientation: u8,
    bytes: Data,
}

/// 色の値に戻した画像。向きは直していない。
pub struct Pixels {
    pub size: (usize, usize),
    /// 赤、緑、青の順に並べた値。
    pub color: Vec<u8>,
    pub alpha: Option<Vec<u8>>,
    /// 画像に付いている色の定義。
    pub profile: Option<Vec<u8>>,
    /// 元が JPEG の写真。
    pub photo: bool,
}

impl Pixels {
    /// 縦横をおよそ `step` 分の一にし、一つの画素にまとめる範囲の色を平均する。
    pub fn shrink(&self, step: usize) -> Self {
        let (width, height) = self.size;
        let size = ((width / step).max(1), (height / step).max(1));
        let mut color = Vec::with_capacity(size.0 * size.1 * 3);
        let mut alpha = vec![];
        for y in 0..size.1 {
            for x in 0..size.0 {
                let mut sums = [0_u64; 3];
                let (mut weight, mut count) = (0, 0);
                for row in y * height / size.1..(y + 1) * height / size.1 {
                    for at in x * width / size.0..(x + 1) * width / size.0 {
                        let at = row * width + at;
                        // 透けた画素の色が輪郭ににじまないよう、不透明なほど重く数える。
                        let opaque = self.alpha.as_ref().map_or(255, |alpha| alpha[at]);
                        for (sum, value) in sums.iter_mut().zip(&self.color[at * 3..]) {
                            *sum += u64::from(*value) * u64::from(opaque);
                        }
                        weight += u64::from(opaque);
                        count += 1;
                    }
                }
                let half = weight / 2;
                color.extend(sums.map(|sum| (sum + half).checked_div(weight).unwrap_or(255) as u8));
                alpha.push(((weight + count / 2) / count) as u8);
            }
        }
        Self {
            size,
            color,
            alpha: self.alpha.is_some().then_some(alpha),
            profile: self.profile.clone(),
            photo: self.photo,
        }
    }
}

/// 利用する側が付けた識別子で画像を引く。
pub type Pictures = HashMap<String, Picture>;

/// 紙面の画像と、それを描く場所。`raised` は、線より後に描く画像を選ぶ。
fn shown<'a>(
    pictures: &'a Pictures,
    page: &'a Page,
    raised: bool,
) -> impl Iterator<Item = (&'a Picture, [f32; 4], Option<[f32; 4]>)> {
    let images = page.images.iter().filter(move |i| i.raised == raised);
    images.filter_map(|image| {
        let picture = pictures.get(image.key.as_ref()?)?;
        let drawn = image.drawn(picture.width, picture.height);
        Some((picture, drawn, image.cropped.then_some(image.rect)))
    })
}

/// `convert` は、画像を紙面での幅に応じて書き出す形に変える。
pub(crate) fn write(
    pictures: &Pictures,
    surface: &mut Surface,
    page: &Page,
    raised: bool,
    convert: &mut dyn FnMut(&Picture, f32) -> Result<Image, String>,
) -> Result<(), String> {
    for (picture, rect, crop) in shown(pictures, page, raised) {
        let crop = crop.and_then(|[x, y, width, height]| {
            let mut path = PathBuilder::new();
            path.push_rect(Rect::from_xywh(x, y, width, height)?);
            path.finish()
        });
        if let Some(crop) = &crop {
            surface.push_clip_path(crop, &FillRule::NonZero);
        }
        picture.write(surface, rect, convert(picture, rect[2])?);
        if crop.is_some() {
            surface.pop();
        }
    }
    Ok(())
}

/// 確認用の画像に描く。
#[cfg(feature = "agent")]
pub(crate) fn paint(
    pictures: &Pictures,
    target: &mut tiny_skia::Pixmap,
    page: &Page,
    scale: f32,
    raised: bool,
) {
    for (picture, rect, crop) in shown(pictures, page, raised) {
        let crop = crop.and_then(|rect| {
            let [x, y, width, height] = rect.map(|value| value * scale);
            let rect = tiny_skia::Rect::from_xywh(x, y, width, height)?;
            let mut mask = tiny_skia::Mask::new(target.width(), target.height())?;
            mask.fill_path(
                &tiny_skia::PathBuilder::from_rect(rect),
                tiny_skia::FillRule::Winding,
                true,
                tiny_skia::Transform::identity(),
            );
            Some(mask)
        });
        picture.paint(target, rect.map(|value| value * scale), crop.as_ref());
    }
}

/// JPEG の Exif から、撮影したときの向き（1〜8）を読む。
fn orientation(jpeg: &[u8]) -> Option<u8> {
    let mut at = 2;
    loop {
        let [0xff, marker, high, low] = *jpeg.get(at..at + 4)? else {
            return None;
        };
        let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));
        let body = jpeg.get(at + 4..end)?;
        match (marker, body.strip_prefix(b"Exif\0\0")) {
            (0xe1, Some(tiff)) => return tiff_orientation(tiff),
            // 画像の本体より前にだけ現れる。
            (0xda, _) => return None,
            _ => at = end,
        }
    }
}

fn tiff_orientation(tiff: &[u8]) -> Option<u8> {
    let little = tiff.starts_with(b"II");
    let number = |at: usize, length: usize| -> Option<usize> {
        let bytes = tiff.get(at..at.checked_add(length)?)?;
        let join = |sum: usize, byte: &u8| sum << 8 | usize::from(*byte);
        Some(if little {
            bytes.iter().rev().fold(0, join)
        } else {
            bytes.iter().fold(0, join)
        })
    };
    let table = number(4, 4)?;
    for entry in 0..number(table, 2)? {
        let at = table + 2 + entry * 12;
        if number(at, 2)? == 0x112 {
            return u8::try_from(number(at + 8, 2)?).ok();
        }
    }
    None
}

impl Picture {
    pub fn new(bytes: Vec<u8>) -> Result<Self, String> {
        let png = bytes.starts_with(b"\x89PNG");
        if !png && !bytes.starts_with(&[0xff, 0xd8]) {
            return Err("使える画像は JPEG と PNG です。".into());
        }
        let orientation = (!png)
            .then(|| orientation(bytes.as_ref()))
            .flatten()
            .filter(|value| (1..=8).contains(value))
            .unwrap_or(1);
        let bytes = Data::from(bytes);
        let data = bytes.clone();
        let image = if png {
            Image::from_png(data, true)
        } else {
            Image::from_jpeg(data, true)
        }
        .map_err(|error| format!("画像を読み込めませんでした（{error}）。"))?;
        let (mut width, mut height) = image.size();
        if width == 0 || height == 0 {
            return Err("大きさのない画像は使えません。".into());
        }
        if orientation >= 5 {
            (width, height) = (height, width);
        }
        Ok(Self {
            image,
            width: width as f32,
            height: height as f32,
            orientation,
            bytes,
        })
    }

    /// 紙面での幅に掛けると、向きを直す前の画像の幅になる値。
    pub fn scale(&self) -> f32 {
        self.image.size().0 as f32 / self.width
    }

    /// 色の値に戻す。すでに印刷の色で書かれた画像は None とし、そのまま使う。
    pub fn decode(&self) -> Result<Option<Pixels>, String> {
        let failed = |_| "画像を読み込めませんでした。".to_owned();
        let bytes = self.bytes.as_ref();
        let count = |channels: usize, values: Vec<u8>| -> (Vec<u8>, Option<Vec<u8>>) {
            let alpha = (channels.is_multiple_of(2)).then(|| {
                let pixels = values.chunks_exact(channels);
                pixels.map(|pixel| pixel[channels - 1]).collect()
            });
            let color = match channels {
                1 | 2 => {
                    let pixels = values.chunks_exact(channels);
                    pixels.flat_map(|pixel| [pixel[0]; 3]).collect()
                }
                4 => {
                    let pixels = values.as_chunks::<4>().0.iter();
                    pixels
                        .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                        .collect()
                }
                _ => values,
            };
            (color, alpha)
        };
        if bytes.starts_with(b"\x89PNG") {
            let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
            decoder.set_transformations(png::Transformations::normalize_to_color8());
            let mut reader = decoder
                .read_info()
                .map_err(|error| failed(error.to_string()))?;
            let length = reader.output_buffer_size().ok_or("画像が大きすぎます。")?;
            let mut values = vec![0; length];
            let frame = reader
                .next_frame(&mut values)
                .map_err(|error| failed(error.to_string()))?;
            values.truncate(frame.buffer_size());
            let (color, alpha) = count(frame.color_type.samples(), values);
            let profile = reader.info().icc_profile.as_ref().map(|icc| icc.to_vec());
            return Ok(Some(Pixels {
                size: (frame.width as usize, frame.height as usize),
                color,
                alpha: alpha.filter(|alpha| alpha.iter().any(|value| *value < 255)),
                profile,
                photo: false,
            }));
        }
        let mut decoder = zune_jpeg::JpegDecoder::new(ZCursor::new(bytes));
        decoder
            .decode_headers()
            .map_err(|error| failed(error.to_string()))?;
        let input = decoder.input_colorspace();
        if matches!(input, Some(ColorSpace::CMYK | ColorSpace::YCCK)) {
            return Ok(None);
        }
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        let color = decoder
            .decode()
            .map_err(|error| failed(error.to_string()))?;
        let (width, height) = self.image.size();
        Ok(Some(Pixels {
            size: (width as usize, height as usize),
            color,
            alpha: None,
            profile: decoder.icc_profile(),
            photo: true,
        }))
    }

    /// 元の画像を 1×1 とみなし、向きを直して指定した枠に合わせる変換。
    fn matrix(&self, [x, y, width, height]: [f32; 4]) -> [f32; 6] {
        let [a, b, c, d, e, f] = match self.orientation {
            2 => [-1., 0., 0., 1., 1., 0.],
            3 => [-1., 0., 0., -1., 1., 1.],
            4 => [1., 0., 0., -1., 0., 1.],
            5 => [0., 1., 1., 0., 0., 0.],
            6 => [0., 1., -1., 0., 1., 0.],
            7 => [0., -1., -1., 0., 1., 1.],
            8 => [0., -1., 1., 0., 0., 1.],
            _ => [1., 0., 0., 1., 0., 0.],
        };
        [
            a * width,
            b * height,
            c * width,
            d * height,
            x + e * width,
            y + f * height,
        ]
    }

    fn write(&self, surface: &mut Surface, rect: [f32; 4], image: Image) {
        let [a, b, c, d, e, f] = self.matrix(rect);
        let Some(unit) = Size::from_wh(1., 1.) else {
            return;
        };
        surface.push_transform(&Transform::from_row(a, b, c, d, e, f));
        surface.draw_image(image, unit);
        surface.pop();
    }

    #[cfg(feature = "agent")]
    fn pixels(&self) -> Option<tiny_skia::Pixmap> {
        use tiny_skia::{IntSize, Pixmap};
        let bytes = self.bytes.as_ref();
        if bytes.starts_with(b"\x89PNG") {
            return Pixmap::decode_png(bytes).ok();
        }
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
        let pixels = decoder.decode().ok()?;
        let (width, height) = self.image.size();
        Pixmap::from_vec(pixels, IntSize::from_wh(width, height)?)
    }

    /// 確認用の画像に描く。
    #[cfg(feature = "agent")]
    fn paint(
        &self,
        target: &mut tiny_skia::Pixmap,
        rect: [f32; 4],
        mask: Option<&tiny_skia::Mask>,
    ) {
        let Some(source) = self.pixels() else {
            return;
        };
        // 大きく縮めるとき、細い線が消えないよう、先に整数分の一の大きさに平均する。
        let step = (self.width / rect[2].max(1.)).floor().clamp(1., 64.) as u32;
        let source = shrink(&source, step).unwrap_or(source);
        let (width, height) = (source.width() as f32, source.height() as f32);
        let [a, b, c, d, e, f] = self.matrix(rect);
        let place =
            tiny_skia::Transform::from_row(a / width, b / width, c / height, d / height, e, f);
        let paint = tiny_skia::PixmapPaint {
            quality: tiny_skia::FilterQuality::Bilinear,
            ..Default::default()
        };
        target.draw_pixmap(0, 0, source.as_ref(), &paint, place, mask);
    }
}

#[cfg(feature = "agent")]
fn shrink(source: &tiny_skia::Pixmap, step: u32) -> Option<tiny_skia::Pixmap> {
    if step < 2 {
        return None;
    }
    let (width, height) = (source.width() / step, source.height() / step);
    let mut small = tiny_skia::Pixmap::new(width, height)?;
    let (from, stride) = (source.data(), source.width() as usize * 4);
    let step = step as usize;
    for (index, pixel) in small
        .data_mut()
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .enumerate()
    {
        let (x, y) = (index % width as usize * step, index / width as usize * step);
        for (channel, value) in pixel.iter_mut().enumerate() {
            let sum: usize = (0..step * step)
                .map(|i| from[(y + i / step) * stride + (x + i % step) * 4 + channel] as usize)
                .sum();
            *value = (sum / (step * step)) as u8;
        }
    }
    Some(small)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orientation_is_read_in_both_byte_orders() {
        for little in [true, false] {
            let number = |value: u32, length: usize| -> Vec<u8> {
                if little {
                    value.to_le_bytes()[..length].to_vec()
                } else {
                    value.to_be_bytes()[4 - length..].to_vec()
                }
            };
            let mut tiff = if little { b"II" } else { b"MM" }.to_vec();
            for (value, length) in [
                (42, 2),
                (8, 4),
                (1, 2),
                (0x112, 2),
                (3, 2),
                (1, 4),
                (6, 2),
                (0, 2),
            ] {
                tiff.extend(number(value, length));
            }
            let body = [b"Exif\0\0".to_vec(), tiff].concat();
            let length = (body.len() as u16 + 2).to_be_bytes();
            let jpeg = [
                &[0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xe1][..],
                &length,
                &body,
            ]
            .concat();
            assert_eq!(orientation(&jpeg), Some(6));
            for end in 0..jpeg.len() {
                assert_eq!(orientation(&jpeg[..end]), None);
            }
        }
    }

    fn pixels(size: (usize, usize), color: Vec<u8>, alpha: Option<Vec<u8>>) -> Pixels {
        Pixels {
            size,
            color,
            alpha,
            profile: None,
            photo: false,
        }
    }

    #[test]
    fn thin_pictures_keep_a_pixel() {
        let small = pixels((100, 3), [9; 900].into(), None).shrink(7);
        assert_eq!((small.size, small.color), ((14, 1), vec![9; 42]));
    }

    #[test]
    fn hidden_colors_do_not_bleed() {
        let color = vec![255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let small = pixels((2, 2), color, Some(vec![255, 0, 0, 0])).shrink(2);
        assert_eq!(
            (small.color, small.alpha),
            (vec![255, 0, 0], Some(vec![64]))
        );
    }
}
