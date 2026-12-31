//! 書体の表から palt / vpal の空きを読む入口。表の探し方だけがホストによって違う。
use kumi_core::proportional::{FontTables, Trim};

use crate::{KumiFontTables, KUMI_FFI_ERROR_INVALID_ARGUMENT, KUMI_FFI_ERROR_PANIC, KUMI_FFI_OK};

unsafe fn slice<'a, T>(ptr: *const T, len: usize) -> Option<&'a [T]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize / size_of::<T>() {
        return None;
    }
    Some(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// # Safety
/// file must be readable for len bytes and must outlive the returned pointers.
/// output must be writable.
#[no_mangle]
pub unsafe extern "C" fn kumi_font_tables(
    file: *const u8,
    len: usize,
    index: u32,
    output: *mut KumiFontTables,
) -> u32 {
    std::panic::catch_unwind(|| {
        let Some(tables) = (unsafe { slice(file, len) })
            .filter(|_| !output.is_null())
            .and_then(|file| FontTables::from_file(file, index))
        else {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        };
        unsafe {
            output.write(KumiFontTables {
                gpos_ptr: tables.gpos.as_ptr(),
                gpos_len: tables.gpos.len(),
                gsub_ptr: tables.gsub.as_ptr(),
                gsub_len: tables.gsub.len(),
                units_per_em: tables.units_per_em,
            });
        }
        KUMI_FFI_OK
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

/// # Safety
/// The tables must be readable for their lengths. glyphs and output must be disjoint
/// arrays with len readable/writable elements. Both may be null if len is zero.
#[no_mangle]
pub unsafe extern "C" fn kumi_proportional_trims(
    tables: KumiFontTables,
    vertical: bool,
    glyphs: *const u32,
    len: usize,
    output: *mut Trim,
) -> u32 {
    std::panic::catch_unwind(|| {
        let (Some(gpos), Some(gsub), Some(glyphs)) = (unsafe {
            (
                slice(tables.gpos_ptr, tables.gpos_len),
                slice(tables.gsub_ptr, tables.gsub_len),
                slice(glyphs, len),
            )
        }) else {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        };
        if output.is_null() && len > 0 {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        }
        let font = FontTables {
            gpos,
            gsub,
            units_per_em: tables.units_per_em,
        };
        for (i, trim) in font.trims(glyphs, vertical).enumerate() {
            unsafe { output.add(i).write(trim) };
        }
        KUMI_FFI_OK
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_input_is_reported() {
        let none = KumiFontTables {
            gpos_ptr: std::ptr::null(),
            gpos_len: 0,
            gsub_ptr: std::ptr::null(),
            gsub_len: 0,
            units_per_em: 1000,
        };
        let mut tables = none;
        let mut trim = [Trim { start: 1., end: 1. }];
        unsafe {
            assert_eq!(
                kumi_font_tables(b"broken".as_ptr(), 6, 0, &mut tables),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(
                kumi_proportional_trims(none, true, &7, 1, std::ptr::null_mut()),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
            // 詰める情報のない書体は誤りではない。
            assert_eq!(
                kumi_proportional_trims(none, true, &7, 1, trim.as_mut_ptr()),
                KUMI_FFI_OK
            );
        }
        assert_eq!(trim, [Trim::default()]);
    }
}
