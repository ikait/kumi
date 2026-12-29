//! 章のページ境界と、本全体の通しページ番号。
//!
//! 採寸のコールバックは組版の呼び出し中だけ使い、本には保持しない。組版と本の更新を
//! 分けることで、時間のかかる組版を背景で進めている間も、直前の本を参照できる。

use super::{
    free_prepared_buffer, read_utf8, source_format, transfer_vec, writing_mode_code, FfiShaper,
    PineHostShaper, PINE_FFI_ERROR_INVALID_ARGUMENT, PINE_FFI_ERROR_INVALID_UTF8,
    PINE_FFI_ERROR_LAYOUT, PINE_FFI_ERROR_PANIC, PINE_FFI_OK,
};
use pine_core::api::{LayoutSourceRequest, PineEngine};
use pine_core::layout::ViewportSpec;
use pine_core::pagination::{BookIndex, ChapterPages};
use pine_core::shaping::Shaper;
use pine_core::source::SourceRange;
use pine_core::style::WritingMode;
use std::panic::{catch_unwind, AssertUnwindSafe};

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PinePageRecord {
    pub source_start: u32,
    pub source_end: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PinePageLayout {
    pub records: *mut PinePageRecord,
    pub len: usize,
    pub writing_mode: u32,
    pub error_code: u32,
}

impl PinePageLayout {
    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            writing_mode: 0,
            error_code,
        }
    }
}

/// C 側には中身を公開しない。
#[derive(Default)]
pub struct PineBookIndex(BookIndex);

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PineBookPage {
    pub chapter: usize,
    pub chapter_page: usize,
    pub source_start: u32,
    pub source_end: u32,
    pub writing_mode: u32,
}

#[repr(C)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PineBookSpread {
    pub left: usize,
    pub right: usize,
    pub has_left: bool,
    pub has_right: bool,
}

#[no_mangle]
pub extern "C" fn pine_layout_pages_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: PineHostShaper,
) -> PinePageLayout {
    layout_pages(
        format,
        content_ptr,
        content_len,
        ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
        FfiShaper::new(host_shaper),
    )
}

fn layout_pages<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport: ViewportSpec,
    shaper: S,
) -> PinePageLayout {
    // 途中の状態は呼び出し内で破棄するので、パニック後に外から見えない。
    catch_unwind(AssertUnwindSafe(|| {
        let Some(format) = source_format(format) else {
            return PinePageLayout::error(PINE_FFI_ERROR_INVALID_ARGUMENT);
        };
        let Ok(content) = read_utf8(content_ptr, content_len) else {
            return PinePageLayout::error(PINE_FFI_ERROR_INVALID_UTF8);
        };
        let pages = PineEngine::new(shaper).layout_source_pages(LayoutSourceRequest {
            format,
            content: content.to_string(),
            viewport,
        });
        let Ok(pages) = pages else {
            return PinePageLayout::error(PINE_FFI_ERROR_LAYOUT);
        };
        let (records, len) = transfer_vec(
            pages
                .sources
                .iter()
                .map(|source| PinePageRecord {
                    source_start: source.start,
                    source_end: source.end,
                })
                .collect(),
        );
        PinePageLayout {
            records,
            len,
            writing_mode: writing_mode_code(pages.writing_mode),
            error_code: PINE_FFI_OK,
        }
    }))
    .unwrap_or_else(|_| PinePageLayout::error(PINE_FFI_ERROR_PANIC))
}

/// # Safety
///
/// `layout` must be a value returned by `pine_layout_pages_with_shaper`, and
/// must be freed at most once.
#[no_mangle]
pub unsafe extern "C" fn pine_page_layout_free(layout: PinePageLayout) {
    unsafe { free_prepared_buffer(layout.records, layout.len) }
}

#[no_mangle]
pub extern "C" fn pine_book_new() -> *mut PineBookIndex {
    Box::into_raw(Box::default())
}

/// # Safety
///
/// `book` must be null or a live pointer from `pine_book_new`. No other call
/// may be using it, and it must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn pine_book_free(book: *mut PineBookIndex) {
    if !book.is_null() {
        unsafe { drop(Box::from_raw(book)) }
    }
}

/// # Safety
///
/// `book` must be null or live, with no concurrent call using it. The records
/// of `layout` must be readable; they are copied and stay owned by the caller.
#[no_mangle]
pub unsafe extern "C" fn pine_book_set_chapter(
    book: *mut PineBookIndex,
    chapter: usize,
    layout: PinePageLayout,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        let writing_mode = match layout.writing_mode {
            0 => WritingMode::HorizontalTb,
            1 => WritingMode::VerticalRl,
            _ => return PINE_FFI_ERROR_INVALID_ARGUMENT,
        };
        if book.is_null()
            || layout.error_code != PINE_FFI_OK
            || (layout.records.is_null() && layout.len > 0)
            || layout.len > isize::MAX as usize / size_of::<PinePageRecord>()
        {
            return PINE_FFI_ERROR_INVALID_ARGUMENT;
        }
        let records = if layout.len == 0 {
            &[]
        } else {
            unsafe { std::slice::from_raw_parts(layout.records, layout.len) }
        };
        let pages = ChapterPages {
            writing_mode,
            sources: records
                .iter()
                .map(|record| SourceRange::new(record.source_start, record.source_end))
                .collect(),
        };
        if unsafe { &mut (*book).0 }.set_chapter(chapter, pages) {
            PINE_FFI_OK
        } else {
            PINE_FFI_ERROR_INVALID_ARGUMENT
        }
    }))
    .unwrap_or(PINE_FFI_ERROR_PANIC)
}

/// 該当するページがなければ出力を変更せず、引数の誤りとして返す。
unsafe fn query<T>(
    book: *const PineBookIndex,
    output: *mut T,
    find: impl FnOnce(&BookIndex) -> Option<T>,
) -> u32 {
    catch_unwind(AssertUnwindSafe(|| {
        if book.is_null() || output.is_null() {
            return PINE_FFI_ERROR_INVALID_ARGUMENT;
        }
        let Some(value) = find(unsafe { &(*book).0 }) else {
            return PINE_FFI_ERROR_INVALID_ARGUMENT;
        };
        unsafe { output.write(value) };
        PINE_FFI_OK
    }))
    .unwrap_or(PINE_FFI_ERROR_PANIC)
}

/// # Safety
///
/// `book` must be null or live and not being changed. `count` must be null or
/// writable.
#[no_mangle]
pub unsafe extern "C" fn pine_book_page_count(
    book: *const PineBookIndex,
    count: *mut usize,
) -> u32 {
    unsafe { query(book, count, |index| Some(index.page_count())) }
}

/// # Safety
///
/// Same requirements as `pine_book_page_count`, for `output`.
#[no_mangle]
pub unsafe extern "C" fn pine_book_page(
    book: *const PineBookIndex,
    page: usize,
    output: *mut PineBookPage,
) -> u32 {
    unsafe {
        query(book, output, |index| {
            let address = index.address(page)?;
            let chapter = index.chapter(address.chapter)?;
            let source = chapter.sources[address.page];
            Some(PineBookPage {
                chapter: address.chapter,
                chapter_page: address.page,
                source_start: source.start,
                source_end: source.end,
                writing_mode: writing_mode_code(chapter.writing_mode),
            })
        })
    }
}

/// # Safety
///
/// Same requirements as `pine_book_page_count`, for `page`.
#[no_mangle]
pub unsafe extern "C" fn pine_book_page_at(
    book: *const PineBookIndex,
    chapter: usize,
    source_offset: u32,
    page: *mut usize,
) -> u32 {
    unsafe { query(book, page, |index| index.page_at(chapter, source_offset)) }
}

/// # Safety
///
/// Same requirements as `pine_book_page_count`, for `output`.
#[no_mangle]
pub unsafe extern "C" fn pine_book_spread(
    book: *const PineBookIndex,
    page: usize,
    right_bound: bool,
    output: *mut PineBookSpread,
) -> u32 {
    unsafe {
        query(book, output, |index| {
            let [left, right] = index.spread(page, right_bound)?;
            Some(PineBookSpread {
                left: left.unwrap_or(0),
                right: right.unwrap_or(0),
                has_left: left.is_some(),
                has_right: right.is_some(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        build_drop_counts_for_test, reset_build_drop_counts_for_test, PineGlyphMetrics,
        PineShapeRunRequest,
    };
    use pine_core::shaping::{MockShaper, ShapedRun};
    use pine_core::style::ResolvedStyle;
    use std::ffi::c_void;

    /// 送り幅を user_data から読む。別のスレッドの値が混ざれば結果が変わる。
    unsafe extern "C" fn shape(
        request: PineShapeRunRequest,
        glyphs: *mut PineGlyphMetrics,
        capacity: usize,
        advance: *mut c_void,
    ) -> usize {
        let advance = unsafe { *advance.cast::<f32>() };
        if advance == 0. || request.char_count > capacity {
            return 0;
        }
        for cluster in 0..request.char_count {
            unsafe {
                glyphs.add(cluster).write(PineGlyphMetrics {
                    id: 1,
                    advance,
                    cluster: cluster as u32,
                    ..PineGlyphMetrics::default()
                })
            };
        }
        request.char_count
    }

    fn layout(source: &str, mut advance: f32) -> PinePageLayout {
        pine_layout_pages_with_shaper(
            2,
            source.as_ptr(),
            source.len(),
            64.,
            48.,
            PineHostShaper {
                shape_run: Some(shape),
                user_data: (&raw mut advance).cast(),
            },
        )
    }

    fn xhtml(lines: usize) -> String {
        format!("<body>{}</body>", "<p>雨の傘</p>".repeat(lines))
    }

    fn count(book: *const PineBookIndex) -> usize {
        let mut value = usize::MAX;
        assert_eq!(
            unsafe { pine_book_page_count(book, &mut value) },
            PINE_FFI_OK
        );
        value
    }

    #[test]
    fn book_maps_pages_positions_and_spreads() {
        reset_build_drop_counts_for_test();
        let book = pine_book_new();
        let vertical = xhtml(3).replace("<body>", "<body style='writing-mode:vertical-rl'>");
        unsafe {
            assert_eq!(count(book), 0);
            for (index, source) in [xhtml(4), "<body/>".into(), vertical].iter().enumerate() {
                let pages = layout(source, 16.);
                assert_eq!(pages.error_code, PINE_FFI_OK);
                assert_eq!(pine_book_set_chapter(book, index, pages), PINE_FFI_OK);
                pine_page_layout_free(pages);
            }
            // 空の章はページを持たない。縦書きは幅 64 に 2 列入る。
            assert_eq!(count(book), 4);
            for number in 0..4 {
                let mut page = PineBookPage::default();
                assert_eq!(pine_book_page(book, number, &mut page), PINE_FFI_OK);
                assert_eq!(page.chapter, if number < 2 { 0 } else { 2 });
                assert_eq!(page.chapter_page, number % 2);
                assert_eq!(page.writing_mode, u32::from(number >= 2));
                for offset in [page.source_start, page.source_end - 1] {
                    let mut found = usize::MAX;
                    assert_eq!(
                        pine_book_page_at(book, page.chapter, offset, &mut found),
                        PINE_FFI_OK
                    );
                    assert_eq!(found, number);
                }
            }
            let mut number = 77;
            for chapter in [1, 3] {
                assert_eq!(
                    pine_book_page_at(book, chapter, 0, &mut number),
                    PINE_FFI_ERROR_INVALID_ARGUMENT
                );
            }
            assert_eq!(number, 77);
            let mut spread = PineBookSpread::default();
            assert_eq!(pine_book_spread(book, 3, true, &mut spread), PINE_FFI_OK);
            assert_eq!((spread.left, spread.right), (3, 2));
            assert_eq!(pine_book_spread(book, 3, false, &mut spread), PINE_FFI_OK);
            assert_eq!((spread.left, spread.right), (2, 3));
            assert_eq!(
                pine_book_spread(book, 4, false, &mut spread),
                PINE_FFI_ERROR_INVALID_ARGUMENT
            );
            let single = layout(&xhtml(1), 16.);
            assert_eq!(pine_book_set_chapter(book, 0, single), PINE_FFI_OK);
            pine_page_layout_free(single);
            assert_eq!(pine_book_spread(book, 2, true, &mut spread), PINE_FFI_OK);
            assert_eq!((spread.has_left, spread.has_right), (false, true));
            pine_book_free(book);
        }
        let counts = build_drop_counts_for_test();
        assert_eq!((counts.transferred, counts.freed), (3, 3));
    }

    #[test]
    fn failed_replacement_keeps_the_previous_pages() {
        struct PanicShaper;
        impl Shaper for PanicShaper {
            fn shape(
                &self,
                _: &str,
                _: SourceRange,
                _: &ResolvedStyle,
            ) -> pine_core::error::Result<ShapedRun> {
                panic!("shaper failure")
            }
        }
        let book = pine_book_new();
        let first = layout(&xhtml(4), 16.);
        let source = xhtml(4);
        let viewport = ViewportSpec {
            width: 64.,
            height: 48.,
        };
        let pages = |format, bytes: &[u8]| {
            layout_pages(
                format,
                bytes.as_ptr(),
                bytes.len(),
                viewport,
                MockShaper::new(16.),
            )
        };
        let failures = [
            (layout(&source, 0.), PINE_FFI_ERROR_LAYOUT),
            (pages(2, b"<body><p>"), PINE_FFI_ERROR_LAYOUT),
            (pages(2, b"\xff"), PINE_FFI_ERROR_INVALID_UTF8),
            (pages(9, b"a"), PINE_FFI_ERROR_INVALID_ARGUMENT),
            (
                layout_pages(2, source.as_ptr(), source.len(), viewport, PanicShaper),
                PINE_FFI_ERROR_PANIC,
            ),
        ];
        unsafe {
            assert_eq!(pine_book_set_chapter(book, 0, first), PINE_FFI_OK);
            for (failed, code) in failures {
                assert_eq!(failed.error_code, code);
                assert!(failed.records.is_null());
                assert_eq!(
                    pine_book_set_chapter(book, 0, failed),
                    PINE_FFI_ERROR_INVALID_ARGUMENT
                );
                pine_page_layout_free(failed);
            }
            // 章を飛ばして追加すると、以降の章番号と原文の対応が崩れる。
            assert_eq!(
                pine_book_set_chapter(book, 2, first),
                PINE_FFI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                pine_book_set_chapter(
                    book,
                    0,
                    PinePageLayout {
                        records: std::ptr::null_mut(),
                        ..first
                    }
                ),
                PINE_FFI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                pine_book_set_chapter(std::ptr::null_mut(), 0, first),
                PINE_FFI_ERROR_INVALID_ARGUMENT
            );
            pine_page_layout_free(first);
            // 解放した組版結果を本が参照し続けていないことも確かめる。
            assert_eq!(count(book), 2);
            let mut page = PineBookPage::default();
            assert_eq!(pine_book_page(book, 1, &mut page), PINE_FFI_OK);
            assert!(page.source_end > page.source_start);
            pine_book_free(book);
            pine_book_free(std::ptr::null_mut());
            assert_eq!(
                pine_book_page_count(std::ptr::null(), &mut 0),
                PINE_FFI_ERROR_INVALID_ARGUMENT
            );
        }
    }

    #[test]
    fn chapters_can_be_laid_out_on_several_threads() {
        let expected: Vec<_> = (1..9).map(|n| if n < 5 { 4 } else { 8 }).collect();
        let actual = std::thread::scope(|scope| {
            let jobs: Vec<_> = (1..9)
                .map(|n| {
                    scope.spawn(move || {
                        // 3 文字が 64 に収まる送り幅と、2 行に折り返す送り幅を同時に使う。
                        let advance = if n < 5 { 16. } else { 32. };
                        let pages = layout(&xhtml(8), advance);
                        unsafe { pine_page_layout_free(pages) };
                        pages.len
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|job| job.join().unwrap())
                .collect::<Vec<_>>()
        });
        assert_eq!(actual, expected);
    }
}
