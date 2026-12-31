//! 組版デモのエンジン。ブラウザーからは WebAssembly の関数として呼ぶ。

#[cfg(feature = "agent")]
pub mod agent;
mod block;
pub mod chart;
pub mod compose;
pub mod font;
pub mod frame;
mod front;
pub mod markup;
pub mod pdf;
pub mod picture;
pub mod place;
pub mod press;
pub mod text;

use std::collections::HashSet;

use compose::{Composed, Options};
use picture::{Picture, Pictures};
use press::Press;
use serde_json::json;
use skrifa::instance::Size;
use skrifa::outline::{pen::SvgPen, DrawSettings};
use skrifa::MetadataProvider;
use text::{Face, Faces};

/// 組版の結果と、渡し済みの字形を覚えておく。
#[derive(Default)]
pub struct Engine {
    faces: Option<Faces>,
    sent: HashSet<(usize, u32)>,
    pictures: Pictures,
    composed: Option<(Composed, bool)>,
    /// 印刷の色の定義。
    profile: Option<Vec<u8>>,
}

impl Engine {
    /// `slot` は `text::Faces` の番号、`index` はファイルの中の書体の番号。`weight` は、太さを変えられる書体だけに効く。
    pub fn add_font(
        &mut self,
        slot: usize,
        bytes: Vec<u8>,
        index: u32,
        weight: Option<f32>,
    ) -> Result<(), String> {
        let faces = self.faces.get_or_insert_with(Faces::default);
        let face = Face::new(bytes, index, weight).ok_or("書体を読み込めませんでした。")?;
        *faces
            .0
            .get_mut(slot)
            .ok_or("書体の番号が正しくありません。")? = Some(face);
        self.sent.retain(|(face, _)| *face != slot);
        Ok(())
    }

    /// 画像を読み込み、`compose` の設定から識別子で使えるようにする。
    pub fn add_image(&mut self, key: &str, bytes: Vec<u8>) -> Result<(), String> {
        self.pictures.insert(key.into(), Picture::new(bytes)?);
        Ok(())
    }

    pub fn remove_image(&mut self, key: &str) {
        self.pictures.remove(key);
    }

    /// ページごとの字形の位置と、まだ渡していない字形の輪郭を JSON で返す。
    pub fn compose(&mut self, options: &str) -> Result<String, String> {
        let options: Options = serde_json::from_str(options)
            .map_err(|error| format!("設定を読めませんでした（{error}）。"))?;
        let faces = self
            .faces
            .as_ref()
            .ok_or("書体がまだ読み込まれていません。")?;
        let composed = compose::compose(&options, faces, &self.pictures)?;
        let round = |value: f32| (f64::from(value) * 1000.).round() / 1000.;
        let units = options.spots.then(|| place::units(&options.text));
        let mut outlines = vec![];
        for (index, face) in faces.0.iter().enumerate() {
            let Some((font, location)) = face.as_ref().and_then(Face::outlines) else {
                continue;
            };
            let glyphs = font.outline_glyphs();
            let placed = composed.pages.iter().flat_map(|page| &page.glyphs);
            for glyph in placed.filter(|glyph| glyph.face == index) {
                if !self.sent.insert((index, glyph.glyph)) {
                    continue;
                }
                let mut pen = SvgPen::new();
                if let Some(outline) = glyphs.get(skrifa::GlyphId::new(glyph.glyph)) {
                    let settings = DrawSettings::unhinted(Size::new(1000.), &location);
                    let _ = outline.draw(settings, &mut pen);
                }
                outlines.push(json!([index, glyph.glyph, pen.to_string()]));
            }
        }
        let pages: Vec<_> = composed
            .pages
            .iter()
            .map(|page| {
                // 一つの字形を、書体、番号、x、y、大きさ、向きの 6 個の数で表す。
                let glyphs: Vec<f64> = page
                    .glyphs
                    .iter()
                    .flat_map(|glyph| {
                        [
                            glyph.face as f64,
                            f64::from(glyph.glyph),
                            round(glyph.x),
                            round(glyph.y),
                            round(glyph.size),
                            f64::from(u8::from(glyph.sideways)),
                        ]
                    })
                    .collect();
                let images: Vec<_> = page
                    .images
                    .iter()
                    .filter_map(|image| {
                        let key = image.key.as_ref()?;
                        let picture = self.pictures.get(key)?;
                        let drawn = image.drawn(picture.width, picture.height);
                        // 切り取る枠と、線より後に描くかを添える。
                        let crop = image.cropped.then_some(image.rect);
                        Some(json!([key, drawn, crop, image.raised]))
                    })
                    .collect();
                let text: String = page
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.text.as_str())
                    .collect();
                // 色は、変わる位置の字形の番号とともに渡す。
                let mut colors = vec![];
                let mut last = [0; 3];
                for (index, glyph) in page.glyphs.iter().enumerate() {
                    if glyph.color != last {
                        let [red, green, blue] = glyph.color;
                        colors.push(json!([index, format!("#{red:02x}{green:02x}{blue:02x}")]));
                        last = glyph.color;
                    }
                }
                let rules: Vec<_> = page
                    .rules
                    .iter()
                    .map(|&([x, y, width, height], [red, green, blue])| {
                        json!([
                            x,
                            y,
                            width,
                            height,
                            format!("#{red:02x}{green:02x}{blue:02x}")
                        ])
                    })
                    .collect();
                // グラフの図形。輪郭、色、線の太さで表し、塗りつぶす図形の太さは 0 とする。
                let shapes: Vec<_> = page
                    .shapes
                    .iter()
                    .map(|shape| {
                        let color = compose::hex(shape.color);
                        json!([shape.outline(), color, shape.stroke.unwrap_or(0.)])
                    })
                    .collect();
                // 目次の行の場所と、行き先のページ。
                let links: Vec<_> = page
                    .links
                    .iter()
                    .filter_map(|(rect, heading)| {
                        Some(json!([rect, composed.headings.get(*heading)?.page]))
                    })
                    .collect();
                let mut result = json!({
                    "number": page.number,
                    "glyphs": glyphs, "colors": colors, "rules": rules, "shapes": shapes, "links": links,
                    "images": images, "text": text,
                });
                if let Some(units) = &units {
                    let unit = |at: u32| units.get(at as usize).copied().unwrap_or(0);
                    // 一つの文字を、原稿の中の始まりと終わり、左、上、幅、高さの 6 個の数で表す。
                    let spots: Vec<f64> = page
                        .spots
                        .iter()
                        .flat_map(|spot| {
                            let [x, y, width, height] = spot
                                .rect
                                .map(|value| (f64::from(value) * 100.).round() / 100.);
                            let places = [spot.start, spot.end].map(|at| f64::from(unit(at)));
                            [places[0], places[1], x, y, width, height]
                        })
                        .collect();
                    let frames: Vec<_> = page
                        .images
                        .iter()
                        .map(|image| {
                            // グラフには、直したほうがよい点を添える。画像では null とする。
                            let troubles = image.chart.then(|| -> Vec<_> {
                                let own = page.troubles.iter();
                                own.filter(|trouble| trouble.place == image.place)
                                    .map(|trouble| trouble.message.as_str())
                                    .collect()
                            });
                            json!([
                                unit(image.place.0),
                                unit(image.place.1),
                                image.rect,
                                image.full,
                                troubles
                            ])
                        })
                        .collect();
                    result["spots"] = json!(spots);
                    result["frames"] = json!(frames);
                    let boxes = page.boxes.iter().map(|frame| {
                        let own = page.troubles.iter();
                        let troubles: Vec<_> = own
                            .filter(|trouble| trouble.place == frame.place)
                            .map(|trouble| trouble.message.as_str())
                            .collect();
                        let (start, end) = (unit(frame.place.0), unit(frame.place.1));
                        json!([start, end, frame.rect, frame.story, troubles])
                    });
                    result["boxes"] = boxes.collect();
                    let tables = page.tables.iter();
                    let tables = tables.map(|table| {
                        json!([unit(table.start), table.rect, table.edges, table.full])
                    });
                    result["tables"] = tables.collect();
                }
                result
            })
            .collect();
        let result = json!({
            "width": composed.width,
            "height": composed.height,
            "title": composed.title,
            // 文字を置く範囲の、ページごとの左端と、上、幅、高さ。
            "area": composed.area,
            // 枠を置ける、本文の最初のページ。
            "first": composed.first,
            "missing": composed.missing,
            "missingImages": composed.missing_images(),
            "pages": pages,
            "outlines": outlines,
        });
        self.composed = Some((composed, options.vertical));
        Ok(result.to_string())
    }

    /// 最後に組んだ紙面を PDF にする。組み直さないので、画面と PDF は必ず一致する。
    pub fn pdf(&self) -> Result<Vec<u8>, String> {
        let (composed, vertical) = self.composed.as_ref().ok_or("先に紙面を組んでください。")?;
        let faces = self
            .faces
            .as_ref()
            .ok_or("書体がまだ読み込まれていません。")?;
        pdf::write(composed, faces, &self.pictures, *vertical, None)
    }

    /// 印刷の色の定義（ICC プロファイル）を読み込み、その名前を返す。
    pub fn add_profile(&mut self, bytes: Vec<u8>) -> Result<String, String> {
        let name = press::read(&bytes)?;
        self.profile = Some(bytes);
        Ok(name)
    }

    fn press(&self, settings: &str) -> Result<(&Composed, bool, Press), String> {
        let (composed, vertical) = self.composed.as_ref().ok_or("先に紙面を組んでください。")?;
        let settings = serde_json::from_str(settings)
            .map_err(|error| format!("設定を読めませんでした（{error}）。"))?;
        let profile = self
            .profile
            .as_ref()
            .ok_or("印刷の色の定義がまだ読み込まれていません。")?;
        Ok((composed, *vertical, Press::new(profile, settings)?))
    }

    /// 最後に組んだ紙面を、入稿用の PDF にする。
    pub fn press_pdf(&self, settings: &str) -> Result<Vec<u8>, String> {
        let (composed, vertical, press) = self.press(settings)?;
        let faces = self
            .faces
            .as_ref()
            .ok_or("書体がまだ読み込まれていません。")?;
        pdf::write(composed, faces, &self.pictures, vertical, Some(&press))
    }

    /// 入稿の前に直したほうがよい点を JSON で返す。
    pub fn press_check(&self) -> Result<String, String> {
        let (composed, _) = self.composed.as_ref().ok_or("先に紙面を組んでください。")?;
        let found: Vec<_> = press::check(composed, &self.pictures)
            .iter()
            .map(|(page, trouble)| json!({ "kind": trouble.kind, "page": page + 1, "text": trouble.chart, "message": trouble.message }))
            .collect();
        Ok(json!(found).to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use super::Engine;
    use std::cell::RefCell;

    thread_local! {
        static ENGINE: RefCell<Engine> = RefCell::default();
        static OUTPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    #[no_mangle]
    pub extern "C" fn kumi_alloc(length: usize) -> *mut u8 {
        Box::into_raw(vec![0u8; length].into_boxed_slice()).cast()
    }

    /// # Safety
    /// `pointer` と `length` は `kumi_alloc` に対応し、一度だけ渡す。
    unsafe fn take(pointer: *mut u8, length: usize) -> Vec<u8> {
        Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)).into_vec()
    }

    /// 成功なら 1、失敗なら 0 を返す。結果または失敗の理由は `kumi_output` で読む。
    fn finish(result: Result<Vec<u8>, String>) -> u32 {
        let ok = result.is_ok();
        let bytes = result.unwrap_or_else(String::into_bytes);
        OUTPUT.with(|output| *output.borrow_mut() = bytes);
        ok.into()
    }

    #[no_mangle]
    pub extern "C" fn kumi_output() -> *const u8 {
        OUTPUT.with(|output| output.borrow().as_ptr())
    }

    #[no_mangle]
    pub extern "C" fn kumi_output_length() -> usize {
        OUTPUT.with(|output| output.borrow().len())
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_add_font(
        slot: usize,
        index: u32,
        weight: f32,
        pointer: *mut u8,
        length: usize,
    ) -> u32 {
        let bytes = take(pointer, length);
        let weight = (weight > 0.).then_some(weight);
        let add = |engine: &mut Engine| engine.add_font(slot, bytes, index, weight);
        ENGINE.with(|engine| finish(add(&mut engine.borrow_mut()).map(|()| vec![])))
    }

    /// ファイルに入っている書体の名前や太さを JSON で返す。
    ///
    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_read_font(pointer: *mut u8, length: usize) -> u32 {
        finish(crate::font::read(&take(pointer, length)).map(String::into_bytes))
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_compose(pointer: *mut u8, length: usize) -> u32 {
        let bytes = take(pointer, length);
        let options = String::from_utf8_lossy(&bytes);
        ENGINE.with(|engine| {
            finish(
                engine
                    .borrow_mut()
                    .compose(&options)
                    .map(String::into_bytes),
            )
        })
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_add_image(
        key: *mut u8,
        key_length: usize,
        pointer: *mut u8,
        length: usize,
    ) -> u32 {
        let (key, bytes) = (take(key, key_length), take(pointer, length));
        let key = String::from_utf8_lossy(&key);
        let add = |engine: &mut Engine| engine.add_image(&key, bytes).map(|()| vec![]);
        ENGINE.with(|engine| finish(add(&mut engine.borrow_mut())))
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_remove_image(key: *mut u8, length: usize) {
        let key = take(key, length);
        ENGINE.with(|engine| {
            engine
                .borrow_mut()
                .remove_image(&String::from_utf8_lossy(&key))
        });
    }

    #[no_mangle]
    pub extern "C" fn kumi_pdf() -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().pdf()))
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_add_profile(pointer: *mut u8, length: usize) -> u32 {
        let bytes = take(pointer, length);
        let add = |engine: &mut Engine| engine.add_profile(bytes).map(String::into_bytes);
        ENGINE.with(|engine| finish(add(&mut engine.borrow_mut())))
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn kumi_press_pdf(pointer: *mut u8, length: usize) -> u32 {
        let bytes = take(pointer, length);
        let settings = String::from_utf8_lossy(&bytes);
        ENGINE.with(|engine| finish(engine.borrow().press_pdf(&settings)))
    }

    #[no_mangle]
    pub extern "C" fn kumi_press_check() -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().press_check().map(String::into_bytes)))
    }

    /// 最後に組んだ紙面の検査結果を JSON で返す。
    #[cfg(feature = "agent")]
    #[no_mangle]
    pub extern "C" fn kumi_check() -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().check().map(String::into_bytes)))
    }

    #[cfg(feature = "agent")]
    #[no_mangle]
    pub extern "C" fn kumi_png(page: usize, width: u32) -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().png(page, width)))
    }
}
