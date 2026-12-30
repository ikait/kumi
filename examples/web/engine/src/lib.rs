//! 組版デモのエンジン。ブラウザーからは WebAssembly の関数として呼ぶ。

#[cfg(feature = "agent")]
pub mod agent;
pub mod compose;
pub mod markup;
pub mod pdf;
pub mod text;

use std::collections::HashSet;

use compose::{Composed, Options};
use serde_json::json;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{pen::SvgPen, DrawSettings};
use skrifa::MetadataProvider;
use text::{Face, Faces, FACES};

/// 組版の結果と、渡し済みの字形を覚えておく。
#[derive(Default)]
pub struct Engine {
    faces: Option<Faces>,
    sent: HashSet<(usize, u32)>,
    composed: Option<(Composed, bool)>,
}

impl Engine {
    pub fn add_font(&mut self, slot: usize, bytes: Vec<u8>) -> Result<(), String> {
        let faces = self
            .faces
            .get_or_insert_with(|| Faces([const { None }; FACES]));
        let face = Face::new(bytes).ok_or("書体を読み込めませんでした。")?;
        *faces
            .0
            .get_mut(slot)
            .ok_or("書体の番号が正しくありません。")? = Some(face);
        self.sent.retain(|(face, _)| *face != slot);
        Ok(())
    }

    /// ページごとの字形の位置と、まだ渡していない字形の輪郭を JSON で返す。
    pub fn compose(&mut self, options: &str) -> Result<String, String> {
        let options: Options = serde_json::from_str(options)
            .map_err(|error| format!("設定を読めませんでした（{error}）。"))?;
        let faces = self
            .faces
            .as_ref()
            .ok_or("書体がまだ読み込まれていません。")?;
        let composed = compose::compose(&options, faces)?;
        let round = |value: f32| (f64::from(value) * 1000.).round() / 1000.;
        let mut outlines = vec![];
        for (index, face) in faces.0.iter().enumerate() {
            let Some(font) = face
                .as_ref()
                .and_then(|face| skrifa::FontRef::new(&face.bytes).ok())
            else {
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
                    let settings = DrawSettings::unhinted(Size::new(1000.), LocationRef::default());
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
                let text: String = page
                    .glyphs
                    .iter()
                    .map(|glyph| glyph.text.as_str())
                    .collect();
                json!({ "glyphs": glyphs, "rules": page.rules, "text": text })
            })
            .collect();
        let result = json!({
            "width": composed.width,
            "height": composed.height,
            "title": composed.title,
            "missing": composed.missing,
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
        pdf::write(composed, faces, *vertical)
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
    pub extern "C" fn pine_alloc(length: usize) -> *mut u8 {
        Box::into_raw(vec![0u8; length].into_boxed_slice()).cast()
    }

    /// # Safety
    /// `pointer` と `length` は `pine_alloc` に対応し、一度だけ渡す。
    unsafe fn take(pointer: *mut u8, length: usize) -> Vec<u8> {
        Box::from_raw(std::ptr::slice_from_raw_parts_mut(pointer, length)).into_vec()
    }

    /// 成功なら 1、失敗なら 0 を返す。結果または失敗の理由は `pine_output` で読む。
    fn finish(result: Result<Vec<u8>, String>) -> u32 {
        let ok = result.is_ok();
        let bytes = result.unwrap_or_else(String::into_bytes);
        OUTPUT.with(|output| *output.borrow_mut() = bytes);
        ok.into()
    }

    #[no_mangle]
    pub extern "C" fn pine_output() -> *const u8 {
        OUTPUT.with(|output| output.borrow().as_ptr())
    }

    #[no_mangle]
    pub extern "C" fn pine_output_length() -> usize {
        OUTPUT.with(|output| output.borrow().len())
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn pine_add_font(slot: usize, pointer: *mut u8, length: usize) -> u32 {
        let bytes = take(pointer, length);
        ENGINE.with(|engine| finish(engine.borrow_mut().add_font(slot, bytes).map(|()| vec![])))
    }

    /// # Safety
    /// `take` と同じ。
    #[no_mangle]
    pub unsafe extern "C" fn pine_compose(pointer: *mut u8, length: usize) -> u32 {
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

    #[no_mangle]
    pub extern "C" fn pine_pdf() -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().pdf()))
    }

    /// 最後に組んだ紙面の検査結果を JSON で返す。
    #[cfg(feature = "agent")]
    #[no_mangle]
    pub extern "C" fn pine_check() -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().check().map(String::into_bytes)))
    }

    #[cfg(feature = "agent")]
    #[no_mangle]
    pub extern "C" fn pine_png(page: usize, width: u32) -> u32 {
        ENGINE.with(|engine| finish(engine.borrow().png(page, width)))
    }
}
