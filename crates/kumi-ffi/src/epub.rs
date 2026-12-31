//! EPUB の読み込み。書誌や章は項目の増減に構造体の配置が左右されないよう、JSON で渡す。

use super::{
    read_utf8, KumiFfiBuffer, KUMI_FFI_ERROR_INVALID_ARGUMENT, KUMI_FFI_ERROR_INVALID_UTF8,
    KUMI_FFI_ERROR_PANIC, KUMI_FFI_OK,
};
use kumi_core::epub::{Epub, EpubError, EpubMetadata, EpubTocEntry, PageProgression, SpineItem};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Cursor;
use std::panic::{catch_unwind, AssertUnwindSafe};

pub const KUMI_FFI_ERROR_EPUB_IO: u32 = 7;
pub const KUMI_FFI_ERROR_EPUB_INVALID: u32 = 8;
pub const KUMI_FFI_ERROR_EPUB_UNSUPPORTED: u32 = 9;
pub const KUMI_FFI_ERROR_EPUB_ENCRYPTED: u32 = 10;
pub const KUMI_FFI_ERROR_EPUB_TOO_LARGE: u32 = 11;
pub const KUMI_FFI_ERROR_EPUB_NOT_FOUND: u32 = 12;

/// C 側には中身を公開しない。
pub struct KumiEpub(Epub);

#[derive(Serialize)]
struct PackageJson<'a> {
    metadata: &'a EpubMetadata,
    spine: &'a [SpineItem],
    page_progression: PageProgression,
    toc: &'a [EpubTocEntry],
    cover: Option<&'a str>,
}

#[derive(Serialize)]
struct ChapterJson {
    xhtml: String,
    images: Vec<Option<String>>,
    anchors: BTreeMap<String, u32>,
}

type Result<T> = std::result::Result<T, u32>;

fn code(error: EpubError) -> u32 {
    match error {
        EpubError::Io(_) => KUMI_FFI_ERROR_EPUB_IO,
        EpubError::Invalid(_) => KUMI_FFI_ERROR_EPUB_INVALID,
        EpubError::Unsupported(_) => KUMI_FFI_ERROR_EPUB_UNSUPPORTED,
        EpubError::Encrypted(_) => KUMI_FFI_ERROR_EPUB_ENCRYPTED,
        EpubError::TooLarge(_) => KUMI_FFI_ERROR_EPUB_TOO_LARGE,
        EpubError::NotFound(_) => KUMI_FFI_ERROR_EPUB_NOT_FOUND,
    }
}

/// 失敗した場合は出力を変更しない。
unsafe fn write<T>(output: *mut T, make: impl FnOnce() -> Result<T>) -> u32 {
    if output.is_null() {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }
    // 途中の状態は呼び出し内で破棄するので、パニック後に外から見えない。
    match catch_unwind(AssertUnwindSafe(make)) {
        Ok(Ok(value)) => {
            unsafe { output.write(value) };
            KUMI_FFI_OK
        }
        Ok(Err(code)) => code,
        Err(_) => KUMI_FFI_ERROR_PANIC,
    }
}

fn buffer(bytes: Vec<u8>) -> KumiFfiBuffer {
    let bytes = bytes.into_boxed_slice();
    let len = bytes.len();
    KumiFfiBuffer {
        ptr: Box::into_raw(bytes).cast(),
        len,
    }
}

fn json(value: &impl Serialize) -> Result<KumiFfiBuffer> {
    serde_json::to_vec(value)
        .map(buffer)
        .map_err(|_| KUMI_FFI_ERROR_EPUB_INVALID)
}

fn text<'a>(ptr: *const u8, len: usize) -> Result<&'a str> {
    read_utf8(ptr, len).map_err(|_| KUMI_FFI_ERROR_INVALID_UTF8)
}

/// # Safety
///
/// `path` must be readable for `path_len` bytes. `output` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_open_path(
    path: *const u8,
    path_len: usize,
    output: *mut *mut KumiEpub,
) -> u32 {
    unsafe {
        write(output, || {
            let file = File::open(text(path, path_len)?).map_err(|_| KUMI_FFI_ERROR_EPUB_IO)?;
            let epub = Epub::open(file).map_err(code)?;
            Ok(Box::into_raw(Box::new(KumiEpub(epub))))
        })
    }
}

/// # Safety
///
/// `data` must be readable for `data_len` bytes. `output` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_open_bytes(
    data: *const u8,
    data_len: usize,
    output: *mut *mut KumiEpub,
) -> u32 {
    unsafe {
        write(output, || {
            if data.is_null() || data_len > isize::MAX as usize {
                return Err(KUMI_FFI_ERROR_INVALID_ARGUMENT);
            }
            // 開けない大きさのファイルを複製しない。
            if data_len as u64 > kumi_core::epub::limits::MAX_ARCHIVE {
                return Err(KUMI_FFI_ERROR_EPUB_TOO_LARGE);
            }
            let data = std::slice::from_raw_parts(data, data_len).to_vec();
            let epub = Epub::open(Cursor::new(data)).map_err(code)?;
            Ok(Box::into_raw(Box::new(KumiEpub(epub))))
        })
    }
}

/// # Safety
///
/// `epub` must be null or a live pointer from an open function. No other call
/// may be using it, and it must not be used afterwards.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_free(epub: *mut KumiEpub) {
    if !epub.is_null() {
        unsafe { drop(Box::from_raw(epub)) }
    }
}

unsafe fn query(
    epub: *const KumiEpub,
    output: *mut KumiFfiBuffer,
    make: impl FnOnce(&Epub) -> Result<KumiFfiBuffer>,
) -> u32 {
    if epub.is_null() {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }
    unsafe { write(output, || make(&(*epub).0)) }
}

/// # Safety
///
/// `epub` must be null or live. `output` must be null or writable.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_package(
    epub: *const KumiEpub,
    output: *mut KumiFfiBuffer,
) -> u32 {
    unsafe {
        query(epub, output, |epub| {
            json(&PackageJson {
                metadata: epub.metadata(),
                spine: epub.spine(),
                page_progression: epub.page_progression(),
                toc: epub.toc(),
                cover: epub.cover(),
            })
        })
    }
}

/// # Safety
///
/// Same requirements as `kumi_epub_package`, and `path` must be readable for
/// `path_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_chapter(
    epub: *const KumiEpub,
    path: *const u8,
    path_len: usize,
    output: *mut KumiFfiBuffer,
) -> u32 {
    unsafe {
        query(epub, output, |epub| {
            let chapter = epub.chapter(text(path, path_len)?).map_err(code)?;
            json(&ChapterJson {
                xhtml: chapter.xhtml,
                images: chapter.images,
                anchors: chapter.anchors,
            })
        })
    }
}

/// # Safety
///
/// Same requirements as `kumi_epub_chapter`.
#[no_mangle]
pub unsafe extern "C" fn kumi_epub_resource(
    epub: *const KumiEpub,
    path: *const u8,
    path_len: usize,
    output: *mut KumiFfiBuffer,
) -> u32 {
    unsafe {
        query(epub, output, |epub| {
            epub.resource(text(path, path_len)?)
                .map(buffer)
                .map_err(code)
        })
    }
}

#[cfg(test)]
#[path = "../../kumi-core/tests/support/epub.rs"]
mod support;

#[cfg(test)]
mod tests {
    use super::support::{Book, PNG, TWO};
    use super::*;
    use crate::kumi_ffi_buffer_free;
    use serde_json::Value;

    const COVER: &str = "OEBPS/image/cover.png";
    const TWO_PATH: &str = "OEBPS/text/two.xhtml";

    fn open(book: &Book) -> Result<*mut KumiEpub> {
        let zip = book.zip();
        let mut epub = std::ptr::dangling_mut();
        match unsafe { kumi_epub_open_bytes(zip.as_ptr(), zip.len(), &mut epub) } {
            KUMI_FFI_OK => Ok(epub),
            code => {
                assert_eq!(epub, std::ptr::dangling_mut(), "失敗時に出力を変えた");
                Err(code)
            }
        }
    }

    fn take(read: impl FnOnce(*mut KumiFfiBuffer) -> u32) -> Result<Vec<u8>> {
        let mut buffer = KumiFfiBuffer {
            ptr: std::ptr::null_mut(),
            len: 0,
        };
        match read(&mut buffer) {
            KUMI_FFI_OK => unsafe {
                let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len).to_vec();
                kumi_ffi_buffer_free(buffer);
                Ok(bytes)
            },
            code => {
                assert!(buffer.ptr.is_null());
                Err(code)
            }
        }
    }

    fn chapter(epub: *const KumiEpub, path: &str) -> Result<Value> {
        take(|output| unsafe { kumi_epub_chapter(epub, path.as_ptr(), path.len(), output) })
            .map(|bytes| serde_json::from_slice(&bytes).unwrap())
    }

    fn resource(epub: *const KumiEpub, path: &str) -> Result<Vec<u8>> {
        take(|output| unsafe { kumi_epub_resource(epub, path.as_ptr(), path.len(), output) })
    }

    #[test]
    fn package_chapters_and_images_cross_the_boundary() {
        let epub = open(&Book::default()).unwrap();
        let bytes = take(|output| unsafe { kumi_epub_package(epub, output) }).unwrap();
        let package: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(package["metadata"]["title"], "雨の 停車場");
        assert_eq!(package["page_progression"], "rtl");
        assert_eq!(package["spine"][1]["path"], TWO_PATH);
        assert_eq!(package["toc"][2]["fragment"], "station");
        assert_eq!(package["cover"], COVER);
        // 複数のスレッドから同じ本を読める。
        let shared = epub as usize;
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(move || {
                    let epub = shared as *const KumiEpub;
                    let two = chapter(epub, TWO_PATH).unwrap();
                    assert_eq!(two["images"][0], COVER);
                    assert_eq!(two["images"][1], Value::Null);
                    assert!(two["anchors"]["station"].as_u64().unwrap() > 0);
                    assert_eq!(resource(epub, COVER).unwrap(), PNG);
                });
            }
        });
        unsafe { kumi_epub_free(epub) };
    }

    #[test]
    fn failures_have_distinct_codes_and_leave_the_output_alone() {
        let opf = "OEBPS/book.opf";
        let mut encrypted = Book::default();
        encrypted.0[2].flags = 1;
        let mut large = Book::default();
        for n in 0..2 {
            large.set(&format!("bomb{n}"), "").declared = Some(1 << 30);
        }
        for (book, expected) in [
            (
                Book::default().with(opf, "<package"),
                KUMI_FFI_ERROR_EPUB_INVALID,
            ),
            (
                Book::default().replace(opf, "\"3.0\"", "\"2.0\""),
                KUMI_FFI_ERROR_EPUB_UNSUPPORTED,
            ),
            (encrypted, KUMI_FFI_ERROR_EPUB_ENCRYPTED),
            (large, KUMI_FFI_ERROR_EPUB_TOO_LARGE),
        ] {
            assert_eq!(open(&book), Err(expected));
        }
        let path = "/nonexistent/book.epub";
        let mut epub = std::ptr::null_mut();
        unsafe {
            assert_eq!(
                kumi_epub_open_path(path.as_ptr(), path.len(), &mut epub),
                KUMI_FFI_ERROR_EPUB_IO
            );
            assert_eq!(
                kumi_epub_open_bytes(std::ptr::null(), 0, &mut epub),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                kumi_epub_open_bytes(path.as_ptr(), path.len(), std::ptr::null_mut()),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
            kumi_epub_free(std::ptr::null_mut());
        }
        assert_eq!(
            chapter(std::ptr::null(), TWO_PATH),
            Err(KUMI_FFI_ERROR_INVALID_ARGUMENT)
        );
        let broken = Book::default().with(TWO_PATH, TWO.replace("</body>", ""));
        let epub = open(&broken).unwrap();
        assert_eq!(chapter(epub, TWO_PATH), Err(KUMI_FFI_ERROR_EPUB_INVALID));
        assert_eq!(resource(epub, "none"), Err(KUMI_FFI_ERROR_EPUB_NOT_FOUND));
        unsafe {
            let bytes = [0xff];
            assert_eq!(
                take(|output| kumi_epub_resource(epub, bytes.as_ptr(), 1, output)),
                Err(KUMI_FFI_ERROR_INVALID_UTF8)
            );
            kumi_epub_free(epub);
        }
    }

    #[test]
    fn books_can_be_read_from_a_file() {
        let path = std::env::temp_dir().join(format!("kumi-{}.epub", std::process::id()));
        std::fs::write(&path, Book::default().zip()).unwrap();
        let name = path.to_str().unwrap();
        let mut epub = std::ptr::null_mut();
        unsafe {
            assert_eq!(
                kumi_epub_open_path(name.as_ptr(), name.len(), &mut epub),
                KUMI_FFI_OK
            );
            assert!(chapter(epub, TWO_PATH).is_ok());
            kumi_epub_free(epub);
        }
        std::fs::remove_file(path).unwrap();
    }
}
