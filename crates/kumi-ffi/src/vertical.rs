use super::{KUMI_FFI_ERROR_INVALID_ARGUMENT, KUMI_FFI_ERROR_PANIC, KUMI_FFI_OK};
use kumi_core::vertical::{positions, segments, Metric, Placement};

#[repr(C)]
#[derive(Default, Copy, Clone)]
pub struct KumiVerticalSegment {
    pub end_utf16: u32,
    pub form: u32,
}

/// # Safety
/// For non-empty text, input and output must be disjoint and hold len elements
/// each. count must always be writable and disjoint from both buffers.
#[no_mangle]
pub unsafe extern "C" fn kumi_vertical_segments(
    text: *const u16,
    len: usize,
    output: *mut KumiVerticalSegment,
    count: *mut usize,
) -> u32 {
    std::panic::catch_unwind(|| {
        if count.is_null() {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        }
        unsafe { count.write(0) };
        if len == 0 {
            return KUMI_FFI_OK;
        }
        if text.is_null()
            || output.is_null()
            || len > u32::MAX as usize
            || len > isize::MAX as usize / size_of::<KumiVerticalSegment>()
        {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        }
        let Ok(text) = String::from_utf16(unsafe { std::slice::from_raw_parts(text, len) }) else {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        };
        let mut n = 0;
        for (end, form) in segments(&text) {
            unsafe {
                output.add(n).write(KumiVerticalSegment {
                    end_utf16: end as u32,
                    form: form as u32,
                })
            };
            n += 1;
        }
        unsafe { count.write(n) };
        KUMI_FFI_OK
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

/// # Safety
/// metrics and output must be disjoint arrays with len readable/writable
/// elements respectively. Both may be null if len is zero.
#[no_mangle]
pub unsafe extern "C" fn kumi_vertical_positions(
    metrics: *const Metric,
    len: usize,
    height: f32,
    em: f32,
    output: *mut Placement,
) -> u32 {
    std::panic::catch_unwind(|| {
        if len == 0 {
            return KUMI_FFI_OK;
        }
        if metrics.is_null()
            || output.is_null()
            || len > isize::MAX as usize / size_of::<Metric>().max(size_of::<Placement>())
        {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        }
        let metrics = unsafe { std::slice::from_raw_parts(metrics, len) };
        let Some(cells) = positions(metrics, height, em) else {
            return KUMI_FFI_ERROR_INVALID_ARGUMENT;
        };
        for (i, p) in cells.enumerate() {
            unsafe { output.add(i).write(p) };
        }
        KUMI_FFI_OK
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_buffers_and_invalid_input() {
        let mut count = 99;
        let mut cells = [KumiVerticalSegment::default(); 3];
        let mut output = [Placement::default(); 2];
        let text = [0xd83d, 0xde00, 0x3002];
        unsafe {
            assert_eq!(
                kumi_vertical_segments(text.as_ptr(), 3, cells.as_mut_ptr(), &mut count),
                KUMI_FFI_OK
            );
            assert_eq!((count, cells[0].end_utf16, cells[1].form), (2, 2, 2));
            assert_eq!(
                kumi_vertical_segments(text.as_ptr(), 1, cells.as_mut_ptr(), &mut count),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
            assert_eq!(count, 0);
            let metrics = [Metric {
                advance: 12.,
                ..Metric::default()
            }; 2];
            assert_eq!(
                kumi_vertical_positions(metrics.as_ptr(), 2, 24., 12., output.as_mut_ptr()),
                KUMI_FFI_OK
            );
            assert_eq!(output[1].start_y, 12.);
            assert_eq!(
                kumi_vertical_positions(metrics.as_ptr(), 2, -1., 12., output.as_mut_ptr()),
                KUMI_FFI_ERROR_INVALID_ARGUMENT
            );
        }
    }
}
