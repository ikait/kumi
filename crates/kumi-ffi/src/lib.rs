mod book;
mod epub;
mod font;
mod vertical;

use kumi_core::action::{Action, ActionId};
use kumi_core::api::{KumiEngine, LayoutSourceRequest, SourceFormat};
use kumi_core::chunk::{Chunk, ChunkDependencies};
use kumi_core::display_list::{
    AccessibilityRole, DecorationKind, DisplayItem, HitKind, LayoutResult,
};
use kumi_core::error::{KumiCoreError, Result as KumiResult};
use kumi_core::layout::ViewportSpec;
use kumi_core::scheduler::{LayoutScheduler, SchedulerViewport, ScrollDirection};
use kumi_core::selection::selection_fragments;
use kumi_core::shaping::{Glyph, MockShaper, ShapedRun, Shaper};
use kumi_core::source::{ChunkId, FontVersion, SectionId, SourceRange, StyleVersion};
use kumi_core::style::{ResolvedStyle, WritingMode};
use serde::Serialize;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

const KUMI_FFI_ABI_VERSION: u32 = 12;
const KUMI_FFI_OK: u32 = 0;
const KUMI_FFI_ERROR_INVALID_ARGUMENT: u32 = 1;
const KUMI_FFI_ERROR_INVALID_UTF8: u32 = 2;
const KUMI_FFI_ERROR_PANIC: u32 = 3;
const KUMI_FFI_ERROR_LAYOUT: u32 = 4;
const KUMI_FFI_ERROR_BUFFER_TOO_SMALL: u32 = 5;
const KUMI_FFI_ERROR_OVERFLOW: u32 = 6;

const KUMI_ACTION_NONE: u32 = 0;
const KUMI_ACTION_LINK: u32 = 1;
const KUMI_ACTION_NOTE: u32 = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FfiBuildError {
    Overflow,
    InconsistentAction,
}

impl FfiBuildError {
    fn code(self) -> u32 {
        match self {
            Self::Overflow => KUMI_FFI_ERROR_OVERFLOW,
            Self::InconsistentAction => KUMI_FFI_ERROR_LAYOUT,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct FfiBuildLimits {
    max_index: usize,
    max_bytes: usize,
}

impl FfiBuildLimits {
    const PRODUCTION: Self = Self {
        max_index: u32::MAX as usize,
        max_bytes: usize::MAX,
    };
}

fn checked_u32(value: usize, limits: FfiBuildLimits) -> Result<u32, FfiBuildError> {
    if value > limits.max_index {
        return Err(FfiBuildError::Overflow);
    }
    u32::try_from(value).map_err(|_| FfiBuildError::Overflow)
}

fn checked_add(left: usize, right: usize, limits: FfiBuildLimits) -> Result<usize, FfiBuildError> {
    let value = left.checked_add(right).ok_or(FfiBuildError::Overflow)?;
    if value > limits.max_bytes {
        return Err(FfiBuildError::Overflow);
    }
    Ok(value)
}

fn append_bytes(
    bytes: &mut Vec<u8>,
    value: &[u8],
    limits: FfiBuildLimits,
) -> Result<(usize, usize), FfiBuildError> {
    let offset = bytes.len();
    let end = checked_add(offset, value.len(), limits)?;
    bytes.extend_from_slice(value);
    debug_assert_eq!(bytes.len(), end);
    Ok((offset, value.len()))
}

fn checked_count<T>(
    mut values: impl Iterator<Item = T>,
    limits: FfiBuildLimits,
) -> Result<usize, FfiBuildError> {
    values.try_fold(0usize, |count, _| checked_add(count, 1, limits))
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, Default)]
struct BuildDropCounts {
    prepared: usize,
    rolled_back: usize,
    transferred: usize,
    freed: usize,
}

#[cfg(test)]
thread_local! {
    static BUILD_DROP_COUNTS: RefCell<BuildDropCounts> = RefCell::new(BuildDropCounts::default());
}

#[cfg(test)]
fn reset_build_drop_counts_for_test() {
    BUILD_DROP_COUNTS.with(|counts| *counts.borrow_mut() = BuildDropCounts::default());
}

#[cfg(test)]
fn build_drop_counts_for_test() -> BuildDropCounts {
    BUILD_DROP_COUNTS.with(|counts| *counts.borrow())
}

#[cfg(test)]
fn record_prepared_for_test() {
    BUILD_DROP_COUNTS.with(|counts| counts.borrow_mut().prepared += 1);
}

#[cfg(test)]
fn record_rolled_back_for_test() {
    BUILD_DROP_COUNTS.with(|counts| counts.borrow_mut().rolled_back += 1);
}

#[cfg(test)]
fn record_transferred_for_test() {
    BUILD_DROP_COUNTS.with(|counts| counts.borrow_mut().transferred += 1);
}

#[cfg(test)]
fn record_freed_for_test() {
    BUILD_DROP_COUNTS.with(|counts| counts.borrow_mut().freed += 1);
}

struct PreparedBuffer<T> {
    values: Option<Box<[T]>>,
}

impl<T> PreparedBuffer<T> {
    fn new(values: Vec<T>) -> Self {
        let values = if values.is_empty() {
            None
        } else {
            #[cfg(test)]
            record_prepared_for_test();
            Some(values.into_boxed_slice())
        };
        Self { values }
    }

    fn into_raw_parts(mut self) -> (*mut T, usize) {
        let Some(mut values) = self.values.take() else {
            return (std::ptr::null_mut(), 0);
        };
        let len = values.len();
        let ptr = values.as_mut_ptr();
        std::mem::forget(values);
        #[cfg(test)]
        record_transferred_for_test();
        (ptr, len)
    }
}

impl<T> Drop for PreparedBuffer<T> {
    fn drop(&mut self) {
        #[cfg(test)]
        if self.values.is_some() {
            record_rolled_back_for_test();
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiFfiBuffer {
    pub ptr: *mut u8,
    pub len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiShapeRunRequest {
    pub text_ptr: *const u8,
    pub text_len: usize,
    pub char_count: usize,
    pub glyph_capacity: usize,
    pub font_family_ptr: *const u8,
    pub font_family_len: usize,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub writing_mode: u32,
    pub proportional: bool,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KumiGlyphMetrics {
    pub id: u32,
    pub advance: f32,
    pub x_offset: f32,
    pub y_offset: f32,
    pub cluster: u32,
    pub trim_start: f32,
    pub trim_end: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiFontTables {
    pub gpos_ptr: *const u8,
    pub gpos_len: usize,
    pub gsub_ptr: *const u8,
    pub gsub_len: usize,
    pub units_per_em: u16,
}

pub type KumiShapeRunFn = unsafe extern "C" fn(
    request: KumiShapeRunRequest,
    glyphs_ptr: *mut KumiGlyphMetrics,
    glyphs_capacity: usize,
    user_data: *mut c_void,
) -> usize;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiHostShaper {
    pub shape_run: Option<KumiShapeRunFn>,
    pub user_data: *mut c_void,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiTextRunRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub text_offset: usize,
    pub text_len: usize,
    pub font_family_offset: usize,
    pub font_family_len: usize,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub baseline: f32,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub color_rgba: u32,
    pub writing_mode: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiTextRunLayout {
    pub runs: *mut KumiTextRunRecord,
    pub len: usize,
    pub text_ptr: *mut u8,
    pub text_len: usize,
    pub font_family_ptr: *mut u8,
    pub font_family_len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiChunkRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiChunkLayout {
    pub records: *mut KumiChunkRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiChunkPayloadRecord {
    pub section_id: u32,
    pub chunk_id: u32,
    pub text_run_offset: usize,
    pub text_run_len: usize,
    pub image_offset: usize,
    pub image_len: usize,
    pub ruby_offset: usize,
    pub ruby_len: usize,
    pub visual_offset: usize,
    pub visual_len: usize,
    pub inline_atom_offset: usize,
    pub inline_atom_len: usize,
    pub accessibility_offset: usize,
    pub accessibility_len: usize,
    pub hit_region_offset: usize,
    pub hit_region_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiChunkPayloadLayout {
    pub records: *mut KumiChunkPayloadRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiVisibleChunkRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub chunk_index: usize,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiVisibleChunkLayout {
    pub records: *mut KumiVisibleChunkRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiLayoutTaskRecord {
    pub section_id: u32,
    pub chunk_id: u32,
    pub priority: u32,
    pub distance: u32,
    pub order: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiLayoutTaskLayout {
    pub records: *mut KumiLayoutTaskRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiImageRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub asset_id: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub intrinsic_width: f32,
    pub intrinsic_height: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiImageLayout {
    pub images: *mut KumiImageRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiRubyRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub base_x: f32,
    pub base_y: f32,
    pub base_width: f32,
    pub base_height: f32,
    pub ruby_x: f32,
    pub ruby_y: f32,
    pub ruby_width: f32,
    pub ruby_height: f32,
    pub font_family_offset: usize,
    pub font_family_len: usize,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub color_rgba: u32,
    pub writing_mode: u32,
    pub text_offset: usize,
    pub text_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiRubyLayout {
    pub records: *mut KumiRubyRecord,
    pub len: usize,
    pub text_ptr: *mut u8,
    pub text_len: usize,
    pub font_family_ptr: *mut u8,
    pub font_family_len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiVisualRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub kind: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiVisualLayout {
    pub records: *mut KumiVisualRecord,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiInlineAtomRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub kind: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub font_family_offset: usize,
    pub font_family_len: usize,
    pub font_size: f32,
    pub font_weight: u16,
    pub line_height: f32,
    pub color_rgba: u32,
    pub writing_mode: u32,
    pub text_offset: usize,
    pub text_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiInlineAtomLayout {
    pub records: *mut KumiInlineAtomRecord,
    pub len: usize,
    pub text_ptr: *mut u8,
    pub text_len: usize,
    pub font_family_ptr: *mut u8,
    pub font_family_len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiSelectionFragment {
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiSelectionLayout {
    pub fragments: *mut KumiSelectionFragment,
    pub len: usize,
    pub error_code: u32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiAccessibilityRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub range_index: u32,
    pub rect_index: u32,
    pub role: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub label_offset: usize,
    pub label_len: usize,
    pub action_id: u64,
    pub action_kind: u32,
    pub action_offset: usize,
    pub action_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiAccessibilityLayout {
    pub records: *mut KumiAccessibilityRecord,
    pub len: usize,
    pub label_ptr: *mut u8,
    pub label_len: usize,
    pub error_code: u32,
    pub action_ptr: *mut u8,
    pub action_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct KumiHitRegionRecord {
    pub chunk_id: u32,
    pub section_id: u32,
    pub region_index: u32,
    pub rect_index: u32,
    pub kind: u32,
    pub source_start: u32,
    pub source_end: u32,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub action_id: u64,
    pub action_kind: u32,
    pub action_offset: usize,
    pub action_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiHitRegionLayout {
    pub records: *mut KumiHitRegionRecord,
    pub len: usize,
    pub error_code: u32,
    pub action_ptr: *mut u8,
    pub action_len: usize,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct KumiNativeLayout {
    pub document_version: u64,
    pub viewport_width: f32,
    pub viewport_height: f32,
    pub chunks: KumiChunkLayout,
    pub chunk_payloads: KumiChunkPayloadLayout,
    pub text_runs: KumiTextRunLayout,
    pub images: KumiImageLayout,
    pub ruby: KumiRubyLayout,
    pub visuals: KumiVisualLayout,
    pub inline_atoms: KumiInlineAtomLayout,
    pub accessibility: KumiAccessibilityLayout,
    pub hit_regions: KumiHitRegionLayout,
    pub error_code: u32,
}

#[derive(Debug, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
enum FfiResponse {
    Ok { layout: LayoutResult },
    Error { message: String },
}

#[no_mangle]
pub extern "C" fn kumi_ffi_abi_version() -> u32 {
    KUMI_FFI_ABI_VERSION
}

#[no_mangle]
pub extern "C" fn kumi_layout_source_json(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
) -> KumiFfiBuffer {
    let response = std::panic::catch_unwind(|| {
        layout_source_response(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
        )
    })
    .unwrap_or_else(|_| FfiResponse::Error {
        message: "panic while laying out source".to_string(),
    });

    response_to_buffer(&response)
}

#[no_mangle]
pub extern "C" fn kumi_layout_source_json_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiFfiBuffer {
    let response = std::panic::catch_unwind(|| {
        layout_source_response_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| FfiResponse::Error {
        message: "panic while laying out source".to_string(),
    });

    response_to_buffer(&response)
}

#[no_mangle]
pub extern "C" fn kumi_layout_text_runs_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiTextRunLayout {
    std::panic::catch_unwind(|| {
        layout_text_run_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiTextRunLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_chunks_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiChunkLayout {
    std::panic::catch_unwind(|| {
        layout_chunk_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiChunkLayout::error(KUMI_FFI_ERROR_PANIC))
}

/// # Safety
///
/// If `chunks_len` is nonzero, `chunks_ptr` must point to a readable array of
/// `KumiChunkRecord` values with at least `chunks_len` elements.
#[no_mangle]
pub unsafe extern "C" fn kumi_visible_chunks_from_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    viewport_x: f32,
    viewport_y: f32,
    viewport_width: f32,
    viewport_height: f32,
) -> KumiVisibleChunkLayout {
    std::panic::catch_unwind(|| unsafe {
        visible_chunks_from_records(
            chunks_ptr,
            chunks_len,
            viewport_x,
            viewport_y,
            viewport_width,
            viewport_height,
        )
    })
    .unwrap_or_else(|_| KumiVisibleChunkLayout::error(KUMI_FFI_ERROR_PANIC))
}

/// # Safety
///
/// If `chunks_len` is nonzero, `chunks_ptr` must point to a readable array of
/// `KumiChunkRecord` values with at least `chunks_len` elements. `records_len_out`
/// must point to writable memory for one `usize`. If the function returns
/// `KUMI_FFI_OK`, `records_out` must point to writable memory for at least the
/// returned number of `KumiVisibleChunkRecord` values.
#[no_mangle]
pub unsafe extern "C" fn kumi_visible_chunks_write_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    viewport_x: f32,
    viewport_y: f32,
    viewport_width: f32,
    viewport_height: f32,
    records_out: *mut KumiVisibleChunkRecord,
    records_capacity: usize,
    records_len_out: *mut usize,
) -> u32 {
    std::panic::catch_unwind(|| unsafe {
        visible_chunks_write_records(VisibleChunksWriteRequest {
            chunks_ptr,
            chunks_len,
            viewport_x,
            viewport_y,
            viewport_width,
            viewport_height,
            records_out,
            records_capacity,
            records_len_out,
        })
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

/// # Safety
///
/// If `chunks_len` is nonzero, `chunks_ptr` must point to a readable array of
/// `KumiChunkRecord` values with at least `chunks_len` elements.
#[no_mangle]
pub unsafe extern "C" fn kumi_schedule_chunks_from_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: u32,
) -> KumiLayoutTaskLayout {
    std::panic::catch_unwind(|| unsafe {
        schedule_chunks_from_records(
            chunks_ptr,
            chunks_len,
            current_section_id,
            current_chunk_id,
            near_chunk_radius,
            scroll_direction,
        )
    })
    .unwrap_or_else(|_| KumiLayoutTaskLayout::error(KUMI_FFI_ERROR_PANIC))
}

/// # Safety
///
/// If `chunks_len` is nonzero, `chunks_ptr` must point to a readable array of
/// `KumiChunkRecord` values with at least `chunks_len` elements. `records_len_out`
/// must point to writable memory for one `usize`. If the function returns
/// `KUMI_FFI_OK`, `records_out` must point to writable memory for at least the
/// returned number of `KumiLayoutTaskRecord` values.
#[no_mangle]
pub unsafe extern "C" fn kumi_schedule_chunks_write_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: u32,
    records_out: *mut KumiLayoutTaskRecord,
    records_capacity: usize,
    records_len_out: *mut usize,
) -> u32 {
    std::panic::catch_unwind(|| unsafe {
        schedule_chunks_write_records(ScheduleChunksWriteRequest {
            chunks_ptr,
            chunks_len,
            current_section_id,
            current_chunk_id,
            near_chunk_radius,
            scroll_direction,
            records_out,
            records_capacity,
            records_len_out,
        })
    })
    .unwrap_or(KUMI_FFI_ERROR_PANIC)
}

#[no_mangle]
pub extern "C" fn kumi_layout_images_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiImageLayout {
    std::panic::catch_unwind(|| {
        layout_image_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiImageLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_ruby_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiRubyLayout {
    std::panic::catch_unwind(|| {
        layout_ruby_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiRubyLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_visuals_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiVisualLayout {
    std::panic::catch_unwind(|| {
        layout_visual_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiVisualLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_inline_atoms_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiInlineAtomLayout {
    std::panic::catch_unwind(|| {
        layout_inline_atom_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiInlineAtomLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_selection_fragments_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    selection_start: u32,
    selection_end: u32,
    host_shaper: KumiHostShaper,
) -> KumiSelectionLayout {
    std::panic::catch_unwind(|| {
        layout_selection_fragments_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            SourceRange::new(selection_start, selection_end),
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiSelectionLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_accessibility_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiAccessibilityLayout {
    std::panic::catch_unwind(|| {
        layout_accessibility_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiAccessibilityLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_hit_regions_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiHitRegionLayout {
    std::panic::catch_unwind(|| {
        layout_hit_region_records_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiHitRegionLayout::error(KUMI_FFI_ERROR_PANIC))
}

#[no_mangle]
pub extern "C" fn kumi_layout_native_with_shaper(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    host_shaper: KumiHostShaper,
) -> KumiNativeLayout {
    std::panic::catch_unwind(|| {
        layout_native_with_shaper(
            format,
            content_ptr,
            content_len,
            viewport_width,
            viewport_height,
            FfiShaper::new(host_shaper),
        )
    })
    .unwrap_or_else(|_| KumiNativeLayout::error(KUMI_FFI_ERROR_PANIC))
}

/// # Safety
///
/// `buffer` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same buffer more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_ffi_buffer_free(buffer: KumiFfiBuffer) {
    if buffer.ptr.is_null() {
        return;
    }

    let slice = std::ptr::slice_from_raw_parts_mut(buffer.ptr, buffer.len);
    unsafe {
        drop(Box::from_raw(slice));
    }
}

unsafe fn free_prepared_buffer<T>(ptr: *mut T, len: usize) {
    if ptr.is_null() {
        return;
    }
    let values = std::ptr::slice_from_raw_parts_mut(ptr, len);
    unsafe {
        drop(Box::from_raw(values));
    }
    #[cfg(test)]
    record_freed_for_test();
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_text_run_layout_free(layout: KumiTextRunLayout) {
    unsafe {
        free_prepared_buffer(layout.runs, layout.len);
        free_prepared_buffer(layout.text_ptr, layout.text_len);
        free_prepared_buffer(layout.font_family_ptr, layout.font_family_len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_chunk_layout_free(layout: KumiChunkLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_chunk_payload_layout_free(layout: KumiChunkPayloadLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_visible_chunk_layout_free(layout: KumiVisibleChunkLayout) {
    if layout.records.is_null() {
        return;
    }

    let records = std::ptr::slice_from_raw_parts_mut(layout.records, layout.len);
    unsafe {
        drop(Box::from_raw(records));
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_layout_task_layout_free(layout: KumiLayoutTaskLayout) {
    if layout.records.is_null() {
        return;
    }

    let records = std::ptr::slice_from_raw_parts_mut(layout.records, layout.len);
    unsafe {
        drop(Box::from_raw(records));
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_image_layout_free(layout: KumiImageLayout) {
    unsafe {
        free_prepared_buffer(layout.images, layout.len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_ruby_layout_free(layout: KumiRubyLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
        free_prepared_buffer(layout.text_ptr, layout.text_len);
        free_prepared_buffer(layout.font_family_ptr, layout.font_family_len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_visual_layout_free(layout: KumiVisualLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_inline_atom_layout_free(layout: KumiInlineAtomLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
        free_prepared_buffer(layout.text_ptr, layout.text_len);
        free_prepared_buffer(layout.font_family_ptr, layout.font_family_len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_selection_layout_free(layout: KumiSelectionLayout) {
    if layout.fragments.is_null() {
        return;
    }

    let fragments = std::ptr::slice_from_raw_parts_mut(layout.fragments, layout.len);
    unsafe {
        drop(Box::from_raw(fragments));
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_accessibility_layout_free(layout: KumiAccessibilityLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
        free_prepared_buffer(layout.label_ptr, layout.label_len);
        free_prepared_buffer(layout.action_ptr, layout.action_len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_hit_region_layout_free(layout: KumiHitRegionLayout) {
    unsafe {
        free_prepared_buffer(layout.records, layout.len);
        free_prepared_buffer(layout.action_ptr, layout.action_len);
    }
}

/// # Safety
///
/// `layout` must be a value previously returned by this crate. Passing any
/// other pointer, or freeing the same layout more than once, is undefined
/// behavior.
#[no_mangle]
pub unsafe extern "C" fn kumi_native_layout_free(layout: KumiNativeLayout) {
    unsafe {
        kumi_chunk_layout_free(layout.chunks);
        kumi_chunk_payload_layout_free(layout.chunk_payloads);
        kumi_text_run_layout_free(layout.text_runs);
        kumi_image_layout_free(layout.images);
        kumi_ruby_layout_free(layout.ruby);
        kumi_visual_layout_free(layout.visuals);
        kumi_inline_atom_layout_free(layout.inline_atoms);
        kumi_accessibility_layout_free(layout.accessibility);
        kumi_hit_region_layout_free(layout.hit_regions);
    }
}

fn layout_source_response(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
) -> FfiResponse {
    let Some(format) = source_format(format) else {
        return FfiResponse::Error {
            message: format!("unsupported source format: {format}"),
        };
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(message) => return FfiResponse::Error { message },
    };

    let engine = KumiEngine::new(MockShaper::new(10.0));
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => FfiResponse::Ok { layout },
        Err(error) => FfiResponse::Error {
            message: error.to_string(),
        },
    }
}

fn layout_source_response_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> FfiResponse {
    let Some(format) = source_format(format) else {
        return FfiResponse::Error {
            message: format!("unsupported source format: {format}"),
        };
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(message) => return FfiResponse::Error { message },
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => FfiResponse::Ok { layout },
        Err(error) => FfiResponse::Error {
            message: error.to_string(),
        },
    }
}

fn layout_text_run_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiTextRunLayout {
    let Some(format) = source_format(format) else {
        return KumiTextRunLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiTextRunLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => match text_run_records(&layout, FfiBuildLimits::PRODUCTION) {
            Ok(parts) => KumiTextRunLayout::from_parts(parts),
            Err(error) => KumiTextRunLayout::error(error.code()),
        },
        Err(_) => KumiTextRunLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

type TextRunRecordParts = (Vec<KumiTextRunRecord>, Vec<u8>, Vec<u8>);

fn text_run_records(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<TextRunRecordParts, FfiBuildError> {
    let mut records = Vec::new();
    let mut text_bytes = Vec::new();
    let mut font_family_bytes = Vec::new();

    for chunk in &layout.chunks {
        for item in &chunk.items {
            if let DisplayItem::TextRun {
                source,
                text,
                rect,
                baseline,
                style,
            } = item
            {
                let (text_offset, text_len) =
                    append_bytes(&mut text_bytes, text.as_bytes(), limits)?;
                let (font_family_offset, font_family_len) =
                    append_bytes(&mut font_family_bytes, style.font_family.as_bytes(), limits)?;
                records.push(KumiTextRunRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    source_start: source.start,
                    source_end: source.end,
                    text_offset,
                    text_len,
                    font_family_offset,
                    font_family_len,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                    baseline: *baseline,
                    font_size: style.font_size,
                    font_weight: style.font_weight,
                    line_height: style.line_height,
                    color_rgba: style.color_rgba,
                    writing_mode: writing_mode_code(style.writing_mode),
                });
            }
        }
    }

    Ok((records, text_bytes, font_family_bytes))
}

fn layout_chunk_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiChunkLayout {
    let Some(format) = source_format(format) else {
        return KumiChunkLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiChunkLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => KumiChunkLayout::from_records(chunk_records(&layout)),
        Err(_) => KumiChunkLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn chunk_records(layout: &LayoutResult) -> Vec<KumiChunkRecord> {
    layout
        .chunks
        .iter()
        .map(|chunk| KumiChunkRecord {
            chunk_id: chunk.chunk_id.0,
            section_id: chunk.section_id.0,
            source_start: chunk.source.start,
            source_end: chunk.source.end,
            x: chunk.bounds.origin.x,
            y: chunk.bounds.origin.y,
            width: chunk.bounds.size.width,
            height: chunk.bounds.size.height,
        })
        .collect()
}

fn chunk_payload_records(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<Vec<KumiChunkPayloadRecord>, FfiBuildError> {
    let mut text_run_offset = 0usize;
    let mut image_offset = 0usize;
    let mut ruby_offset = 0usize;
    let mut visual_offset = 0usize;
    let mut inline_atom_offset = 0usize;
    let mut accessibility_offset = 0usize;
    let mut hit_region_offset = 0usize;

    layout
        .chunks
        .iter()
        .map(|chunk| -> Result<_, FfiBuildError> {
            let text_run_len = checked_count(
                chunk
                    .items
                    .iter()
                    .filter(|item| matches!(item, DisplayItem::TextRun { .. })),
                limits,
            )?;
            let image_len = checked_count(
                chunk
                    .items
                    .iter()
                    .filter(|item| matches!(item, DisplayItem::Image { .. })),
                limits,
            )?;
            let ruby_len = checked_count(
                chunk
                    .items
                    .iter()
                    .filter(|item| matches!(item, DisplayItem::RubyText { .. })),
                limits,
            )?;
            let visual_len = checked_count(
                chunk.items.iter().filter(|item| {
                    matches!(
                        item,
                        DisplayItem::Decoration { .. } | DisplayItem::Rule { .. }
                    )
                }),
                limits,
            )?;
            let inline_atom_len = checked_count(
                chunk.items.iter().filter(|item| {
                    matches!(
                        item,
                        DisplayItem::TateChuYoko { .. }
                            | DisplayItem::NoteRef { .. }
                            | DisplayItem::ListMarker { .. }
                    )
                }),
                limits,
            )?;
            let accessibility_len = checked_count(
                chunk
                    .accessibility_ranges
                    .iter()
                    .flat_map(|range| range.rects.iter()),
                limits,
            )?;
            let hit_region_len = checked_count(
                chunk
                    .hit_regions
                    .iter()
                    .flat_map(|region| region.rects.iter()),
                limits,
            )?;

            let record = KumiChunkPayloadRecord {
                section_id: chunk.section_id.0,
                chunk_id: chunk.chunk_id.0,
                text_run_offset,
                text_run_len,
                image_offset,
                image_len,
                ruby_offset,
                ruby_len,
                visual_offset,
                visual_len,
                inline_atom_offset,
                inline_atom_len,
                accessibility_offset,
                accessibility_len,
                hit_region_offset,
                hit_region_len,
            };

            text_run_offset = checked_add(text_run_offset, text_run_len, limits)?;
            image_offset = checked_add(image_offset, image_len, limits)?;
            ruby_offset = checked_add(ruby_offset, ruby_len, limits)?;
            visual_offset = checked_add(visual_offset, visual_len, limits)?;
            inline_atom_offset = checked_add(inline_atom_offset, inline_atom_len, limits)?;
            accessibility_offset = checked_add(accessibility_offset, accessibility_len, limits)?;
            hit_region_offset = checked_add(hit_region_offset, hit_region_len, limits)?;

            Ok(record)
        })
        .collect()
}

unsafe fn visible_chunks_from_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    viewport_x: f32,
    viewport_y: f32,
    viewport_width: f32,
    viewport_height: f32,
) -> KumiVisibleChunkLayout {
    if chunks_len > 0 && chunks_ptr.is_null() {
        return KumiVisibleChunkLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    }

    let chunks = if chunks_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(chunks_ptr, chunks_len) }
    };

    let viewport = FfiRect {
        x: viewport_x,
        y: viewport_y,
        width: viewport_width,
        height: viewport_height,
    };

    let records = visible_chunk_records(chunks, viewport);

    KumiVisibleChunkLayout::from_records(records)
}

struct VisibleChunksWriteRequest {
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    viewport_x: f32,
    viewport_y: f32,
    viewport_width: f32,
    viewport_height: f32,
    records_out: *mut KumiVisibleChunkRecord,
    records_capacity: usize,
    records_len_out: *mut usize,
}

unsafe fn visible_chunks_write_records(request: VisibleChunksWriteRequest) -> u32 {
    if request.records_len_out.is_null() || (request.chunks_len > 0 && request.chunks_ptr.is_null())
    {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }

    let chunks = if request.chunks_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(request.chunks_ptr, request.chunks_len) }
    };

    let viewport = FfiRect {
        x: request.viewport_x,
        y: request.viewport_y,
        width: request.viewport_width,
        height: request.viewport_height,
    };
    let required_len = chunks
        .iter()
        .filter(|chunk| chunk_rect(chunk).intersects(viewport))
        .count();
    unsafe {
        *request.records_len_out = required_len;
    }

    if request.records_capacity < required_len {
        return KUMI_FFI_ERROR_BUFFER_TOO_SMALL;
    }
    if required_len == 0 {
        return KUMI_FFI_OK;
    }
    if request.records_out.is_null() {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }

    let output = unsafe { std::slice::from_raw_parts_mut(request.records_out, required_len) };
    let mut written = 0usize;
    for (chunk_index, chunk) in chunks.iter().enumerate() {
        if chunk_rect(chunk).intersects(viewport) {
            output[written] = visible_chunk_record(chunk, chunk_index);
            written += 1;
        }
    }
    sort_visible_chunk_records(output);

    KUMI_FFI_OK
}

fn visible_chunk_records(
    chunks: &[KumiChunkRecord],
    viewport: FfiRect,
) -> Vec<KumiVisibleChunkRecord> {
    let mut records = chunks
        .iter()
        .enumerate()
        .filter(|(_, chunk)| chunk_rect(chunk).intersects(viewport))
        .map(|(chunk_index, chunk)| visible_chunk_record(chunk, chunk_index))
        .collect::<Vec<_>>();
    sort_visible_chunk_records(&mut records);
    records
}

fn sort_visible_chunk_records(records: &mut [KumiVisibleChunkRecord]) {
    records.sort_by(|left, right| {
        left.y
            .total_cmp(&right.y)
            .then_with(|| left.x.total_cmp(&right.x))
            .then_with(|| left.section_id.cmp(&right.section_id))
            .then_with(|| left.chunk_id.cmp(&right.chunk_id))
    });
}

fn visible_chunk_record(chunk: &KumiChunkRecord, chunk_index: usize) -> KumiVisibleChunkRecord {
    KumiVisibleChunkRecord {
        chunk_id: chunk.chunk_id,
        section_id: chunk.section_id,
        chunk_index,
        source_start: chunk.source_start,
        source_end: chunk.source_end,
        x: chunk.x,
        y: chunk.y,
        width: chunk.width,
        height: chunk.height,
    }
}

fn chunk_rect(chunk: &KumiChunkRecord) -> FfiRect {
    FfiRect {
        x: chunk.x,
        y: chunk.y,
        width: chunk.width,
        height: chunk.height,
    }
}

#[derive(Clone, Copy)]
struct FfiRect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl FfiRect {
    fn intersects(self, other: Self) -> bool {
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }
}

unsafe fn schedule_chunks_from_records(
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: u32,
) -> KumiLayoutTaskLayout {
    if chunks_len > 0 && chunks_ptr.is_null() {
        return KumiLayoutTaskLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    }

    let records = if chunks_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(chunks_ptr, chunks_len) }
    };
    let scroll_direction = match ffi_scroll_direction(scroll_direction) {
        Some(scroll_direction) => scroll_direction,
        None => return KumiLayoutTaskLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT),
    };

    let records = schedule_task_records(
        records,
        current_section_id,
        current_chunk_id,
        near_chunk_radius,
        scroll_direction,
    );

    KumiLayoutTaskLayout::from_records(records)
}

struct ScheduleChunksWriteRequest {
    chunks_ptr: *const KumiChunkRecord,
    chunks_len: usize,
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: u32,
    records_out: *mut KumiLayoutTaskRecord,
    records_capacity: usize,
    records_len_out: *mut usize,
}

unsafe fn schedule_chunks_write_records(request: ScheduleChunksWriteRequest) -> u32 {
    if request.records_len_out.is_null() || (request.chunks_len > 0 && request.chunks_ptr.is_null())
    {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }

    let scroll_direction = match ffi_scroll_direction(request.scroll_direction) {
        Some(scroll_direction) => scroll_direction,
        None => return KUMI_FFI_ERROR_INVALID_ARGUMENT,
    };
    let records = if request.chunks_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(request.chunks_ptr, request.chunks_len) }
    };
    let required_len = records.len();
    unsafe {
        *request.records_len_out = required_len;
    }

    if request.records_capacity < required_len {
        return KUMI_FFI_ERROR_BUFFER_TOO_SMALL;
    }
    if required_len == 0 {
        return KUMI_FFI_OK;
    }
    if request.records_out.is_null() {
        return KUMI_FFI_ERROR_INVALID_ARGUMENT;
    }

    let output = unsafe { std::slice::from_raw_parts_mut(request.records_out, required_len) };
    write_scheduled_task_records(
        records,
        request.current_section_id,
        request.current_chunk_id,
        request.near_chunk_radius,
        scroll_direction,
        output,
    );

    KUMI_FFI_OK
}

fn ffi_scroll_direction(value: u32) -> Option<ScrollDirection> {
    match value {
        0 => Some(ScrollDirection::Forward),
        1 => Some(ScrollDirection::Backward),
        _ => None,
    }
}

fn schedule_task_records(
    records: &[KumiChunkRecord],
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: ScrollDirection,
) -> Vec<KumiLayoutTaskRecord> {
    let mut task_records = Vec::new();
    schedule_task_records_into(
        records,
        current_section_id,
        current_chunk_id,
        near_chunk_radius,
        scroll_direction,
        &mut task_records,
    );
    task_records
}

fn write_scheduled_task_records(
    records: &[KumiChunkRecord],
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: ScrollDirection,
    output: &mut [KumiLayoutTaskRecord],
) {
    let chunks = chunks_from_records(records);
    let viewport = scheduler_viewport(
        current_section_id,
        current_chunk_id,
        near_chunk_radius,
        scroll_direction,
    );
    let mut tasks = Vec::with_capacity(records.len());
    LayoutScheduler::new().schedule_into(&chunks, viewport, &mut tasks);

    for (output, task) in output.iter_mut().zip(tasks) {
        *output = KumiLayoutTaskRecord {
            section_id: task.section_id.0,
            chunk_id: task.chunk_id.0,
            priority: task.priority as u32,
            distance: task.distance,
            order: task.order,
        };
    }
}

fn schedule_task_records_into(
    records: &[KumiChunkRecord],
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: ScrollDirection,
    output: &mut Vec<KumiLayoutTaskRecord>,
) {
    let chunks = chunks_from_records(records);
    let viewport = scheduler_viewport(
        current_section_id,
        current_chunk_id,
        near_chunk_radius,
        scroll_direction,
    );
    let mut tasks = Vec::with_capacity(records.len());
    LayoutScheduler::new().schedule_into(&chunks, viewport, &mut tasks);

    output.clear();
    output.extend(tasks.into_iter().map(|task| KumiLayoutTaskRecord {
        section_id: task.section_id.0,
        chunk_id: task.chunk_id.0,
        priority: task.priority as u32,
        distance: task.distance,
        order: task.order,
    }));
}

fn chunks_from_records(records: &[KumiChunkRecord]) -> Vec<Chunk> {
    records
        .iter()
        .map(|record| Chunk {
            id: ChunkId(record.chunk_id),
            section_id: SectionId(record.section_id),
            block_range: 0..0,
            source: SourceRange::new(record.source_start, record.source_end),
            dependencies: ChunkDependencies {
                style_version: StyleVersion(1),
                font_version: FontVersion(1),
                viewport_width: record.width,
                writing_mode: WritingMode::HorizontalTb,
            },
        })
        .collect()
}

fn scheduler_viewport(
    current_section_id: u32,
    current_chunk_id: u32,
    near_chunk_radius: u32,
    scroll_direction: ScrollDirection,
) -> SchedulerViewport {
    SchedulerViewport {
        current_section: SectionId(current_section_id),
        current_chunk: ChunkId(current_chunk_id),
        near_chunk_radius,
        scroll_direction,
    }
}

fn layout_image_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiImageLayout {
    let Some(format) = source_format(format) else {
        return KumiImageLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiImageLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => KumiImageLayout::from_records(image_records(&layout)),
        Err(_) => KumiImageLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn image_records(layout: &LayoutResult) -> Vec<KumiImageRecord> {
    layout
        .chunks
        .iter()
        .flat_map(|chunk| {
            chunk.items.iter().filter_map(|item| match item {
                DisplayItem::Image {
                    source,
                    asset_id,
                    rect,
                    intrinsic_size,
                } => Some(KumiImageRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    asset_id: asset_id.0,
                    source_start: source.start,
                    source_end: source.end,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                    intrinsic_width: intrinsic_size.width,
                    intrinsic_height: intrinsic_size.height,
                }),
                _ => None,
            })
        })
        .collect()
}

fn layout_ruby_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiRubyLayout {
    let Some(format) = source_format(format) else {
        return KumiRubyLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiRubyLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => match ruby_records(&layout, FfiBuildLimits::PRODUCTION) {
            Ok(parts) => KumiRubyLayout::from_parts(parts),
            Err(error) => KumiRubyLayout::error(error.code()),
        },
        Err(_) => KumiRubyLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn layout_visual_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiVisualLayout {
    let Some(format) = source_format(format) else {
        return KumiVisualLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiVisualLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => KumiVisualLayout::from_records(visual_records(&layout)),
        Err(_) => KumiVisualLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn layout_inline_atom_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiInlineAtomLayout {
    let Some(format) = source_format(format) else {
        return KumiInlineAtomLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiInlineAtomLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => match inline_atom_records(&layout, FfiBuildLimits::PRODUCTION) {
            Ok(parts) => KumiInlineAtomLayout::from_parts(parts),
            Err(error) => KumiInlineAtomLayout::error(error.code()),
        },
        Err(_) => KumiInlineAtomLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn layout_selection_fragments_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    selection: SourceRange,
    shaper: S,
) -> KumiSelectionLayout {
    let Some(format) = source_format(format) else {
        return KumiSelectionLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiSelectionLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => {
            KumiSelectionLayout::from_records(selection_fragment_records(&layout, selection))
        }
        Err(_) => KumiSelectionLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn layout_accessibility_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiAccessibilityLayout {
    let Some(format) = source_format(format) else {
        return KumiAccessibilityLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiAccessibilityLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => accessibility_layout_from_layout(&layout),
        Err(_) => KumiAccessibilityLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn accessibility_layout_from_layout(layout: &LayoutResult) -> KumiAccessibilityLayout {
    match accessibility_records(layout) {
        Ok(parts) => KumiAccessibilityLayout::from_parts(parts),
        Err(error) => KumiAccessibilityLayout::error(error.code()),
    }
}

fn layout_hit_region_records_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiHitRegionLayout {
    let Some(format) = source_format(format) else {
        return KumiHitRegionLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiHitRegionLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => hit_region_layout_from_layout(&layout),
        Err(_) => KumiHitRegionLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn hit_region_layout_from_layout(layout: &LayoutResult) -> KumiHitRegionLayout {
    match hit_region_records(layout) {
        Ok(parts) => KumiHitRegionLayout::from_parts(parts),
        Err(error) => KumiHitRegionLayout::error(error.code()),
    }
}

fn layout_native_with_shaper<S: Shaper>(
    format: u32,
    content_ptr: *const u8,
    content_len: usize,
    viewport_width: f32,
    viewport_height: f32,
    shaper: S,
) -> KumiNativeLayout {
    let Some(format) = source_format(format) else {
        return KumiNativeLayout::error(KUMI_FFI_ERROR_INVALID_ARGUMENT);
    };

    let content = match read_utf8(content_ptr, content_len) {
        Ok(content) => content,
        Err(_) => return KumiNativeLayout::error(KUMI_FFI_ERROR_INVALID_UTF8),
    };

    let engine = KumiEngine::new(shaper);
    let request = LayoutSourceRequest {
        format,
        content: content.to_string(),
        viewport: ViewportSpec {
            width: viewport_width,
            height: viewport_height,
        },
    };

    match engine.layout_source(request) {
        Ok(layout) => native_layout_from_layout(&layout),
        Err(_) => KumiNativeLayout::error(KUMI_FFI_ERROR_LAYOUT),
    }
}

fn native_layout_from_layout(layout: &LayoutResult) -> KumiNativeLayout {
    KumiNativeLayout::from_layout(layout)
}

type RubyRecordParts = (Vec<KumiRubyRecord>, Vec<u8>, Vec<u8>);

fn ruby_records(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<RubyRecordParts, FfiBuildError> {
    let mut records = Vec::new();
    let mut text_bytes = Vec::new();
    let mut font_family_bytes = Vec::new();

    for chunk in &layout.chunks {
        for item in &chunk.items {
            if let DisplayItem::RubyText {
                source,
                base_rect,
                ruby_text,
                ruby_rect,
                style,
            } = item
            {
                let (text_offset, text_len) =
                    append_bytes(&mut text_bytes, ruby_text.as_bytes(), limits)?;
                let (font_family_offset, font_family_len) =
                    append_bytes(&mut font_family_bytes, style.font_family.as_bytes(), limits)?;
                records.push(KumiRubyRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    source_start: source.start,
                    source_end: source.end,
                    base_x: base_rect.origin.x,
                    base_y: base_rect.origin.y,
                    base_width: base_rect.size.width,
                    base_height: base_rect.size.height,
                    ruby_x: ruby_rect.origin.x,
                    ruby_y: ruby_rect.origin.y,
                    ruby_width: ruby_rect.size.width,
                    ruby_height: ruby_rect.size.height,
                    font_family_offset,
                    font_family_len,
                    font_size: style.font_size,
                    font_weight: style.font_weight,
                    line_height: style.line_height,
                    color_rgba: style.color_rgba,
                    writing_mode: writing_mode_code(style.writing_mode),
                    text_offset,
                    text_len,
                });
            }
        }
    }

    Ok((records, text_bytes, font_family_bytes))
}

fn visual_records(layout: &LayoutResult) -> Vec<KumiVisualRecord> {
    layout
        .chunks
        .iter()
        .flat_map(|chunk| {
            chunk.items.iter().filter_map(|item| match item {
                DisplayItem::Decoration { source, rect, kind } => Some(KumiVisualRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    kind: visual_decoration_kind(*kind),
                    source_start: source.start,
                    source_end: source.end,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                }),
                DisplayItem::Rule { source, rect } => Some(KumiVisualRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    kind: 2,
                    source_start: source.start,
                    source_end: source.end,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                }),
                _ => None,
            })
        })
        .collect()
}

fn visual_decoration_kind(kind: DecorationKind) -> u32 {
    match kind {
        DecorationKind::EmphasisMark => 1,
        DecorationKind::Underline => 3,
    }
}

type InlineAtomRecordParts = (Vec<KumiInlineAtomRecord>, Vec<u8>, Vec<u8>);

fn inline_atom_records(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<InlineAtomRecordParts, FfiBuildError> {
    let mut records = Vec::new();
    let mut text_bytes = Vec::new();
    let mut font_family_bytes = Vec::new();

    for chunk in &layout.chunks {
        for item in &chunk.items {
            match item {
                DisplayItem::TateChuYoko {
                    source,
                    text,
                    rect,
                    style,
                } => push_inline_atom_record(
                    &mut records,
                    &mut text_bytes,
                    &mut font_family_bytes,
                    InlineAtomRecordInput {
                        chunk_id: chunk.chunk_id.0,
                        section_id: chunk.section_id.0,
                        kind: 1,
                        source: *source,
                        rect: *rect,
                        style,
                        text,
                    },
                    limits,
                )?,
                DisplayItem::NoteRef {
                    source,
                    marker,
                    rect,
                    style,
                    ..
                } => push_inline_atom_record(
                    &mut records,
                    &mut text_bytes,
                    &mut font_family_bytes,
                    InlineAtomRecordInput {
                        chunk_id: chunk.chunk_id.0,
                        section_id: chunk.section_id.0,
                        kind: 2,
                        source: *source,
                        rect: *rect,
                        style,
                        text: marker,
                    },
                    limits,
                )?,
                DisplayItem::ListMarker {
                    source,
                    marker,
                    rect,
                    style,
                } => push_inline_atom_record(
                    &mut records,
                    &mut text_bytes,
                    &mut font_family_bytes,
                    InlineAtomRecordInput {
                        chunk_id: chunk.chunk_id.0,
                        section_id: chunk.section_id.0,
                        kind: 3,
                        source: *source,
                        rect: *rect,
                        style,
                        text: marker,
                    },
                    limits,
                )?,
                _ => {}
            }
        }
    }

    Ok((records, text_bytes, font_family_bytes))
}

struct InlineAtomRecordInput<'a> {
    chunk_id: u32,
    section_id: u32,
    kind: u32,
    source: SourceRange,
    rect: kumi_core::geometry::Rect,
    style: &'a ResolvedStyle,
    text: &'a str,
}

fn push_inline_atom_record(
    records: &mut Vec<KumiInlineAtomRecord>,
    text_bytes: &mut Vec<u8>,
    font_family_bytes: &mut Vec<u8>,
    input: InlineAtomRecordInput<'_>,
    limits: FfiBuildLimits,
) -> Result<(), FfiBuildError> {
    let (text_offset, text_len) = append_bytes(text_bytes, input.text.as_bytes(), limits)?;
    let (font_family_offset, font_family_len) = append_bytes(
        font_family_bytes,
        input.style.font_family.as_bytes(),
        limits,
    )?;
    records.push(KumiInlineAtomRecord {
        chunk_id: input.chunk_id,
        section_id: input.section_id,
        kind: input.kind,
        source_start: input.source.start,
        source_end: input.source.end,
        x: input.rect.origin.x,
        y: input.rect.origin.y,
        width: input.rect.size.width,
        height: input.rect.size.height,
        font_family_offset,
        font_family_len,
        font_size: input.style.font_size,
        font_weight: input.style.font_weight,
        line_height: input.style.line_height,
        color_rgba: input.style.color_rgba,
        writing_mode: writing_mode_code(input.style.writing_mode),
        text_offset,
        text_len,
    });
    Ok(())
}

fn selection_fragment_records(
    layout: &LayoutResult,
    selection: SourceRange,
) -> Vec<KumiSelectionFragment> {
    selection_fragments(layout, selection)
        .into_iter()
        .map(|fragment| KumiSelectionFragment {
            source_start: fragment.source.start,
            source_end: fragment.source.end,
            x: fragment.rect.origin.x,
            y: fragment.rect.origin.y,
            width: fragment.rect.size.width,
            height: fragment.rect.size.height,
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct ActionSpan {
    kind: u32,
    offset: usize,
    len: usize,
    section_id: u32,
    source_start: u32,
    source_end: u32,
}

type AccessibilityRecordParts = (Vec<KumiAccessibilityRecord>, Vec<u8>, Vec<u8>);
type HitRegionRecordParts = (Vec<KumiHitRegionRecord>, Vec<u8>);

impl ActionSpan {
    const NONE: Self = Self {
        kind: KUMI_ACTION_NONE,
        offset: 0,
        len: 0,
        section_id: 0,
        source_start: 0,
        source_end: 0,
    };
}

fn canonical_action_id(index: usize) -> Result<ActionId, FfiBuildError> {
    let zero_based = u64::try_from(index).map_err(|_| FfiBuildError::Overflow)?;
    let raw = zero_based.checked_add(1).ok_or(FfiBuildError::Overflow)?;
    Ok(ActionId(raw))
}

fn validate_action_table(actions: &[Action]) -> Result<(), FfiBuildError> {
    for (index, action) in actions.iter().enumerate() {
        let expected_id = canonical_action_id(index)?;
        let (id, payload) = match action {
            Action::Link { id, target, .. } => (*id, target.as_str()),
            Action::Note { id, note_id, .. } => (*id, note_id.as_str()),
        };
        if id.0 == 0 || id != expected_id || payload.is_empty() {
            return Err(FfiBuildError::InconsistentAction);
        }
    }
    Ok(())
}

fn action_span(
    layout: &LayoutResult,
    id: Option<ActionId>,
    bytes: &mut Vec<u8>,
    spans: &mut HashMap<ActionId, ActionSpan>,
    limits: FfiBuildLimits,
) -> Result<ActionSpan, FfiBuildError> {
    let Some(id) = id else {
        return Ok(ActionSpan::NONE);
    };
    if let Some(span) = spans.get(&id) {
        return Ok(*span);
    }

    let index = usize::try_from(
        id.0.checked_sub(1)
            .ok_or(FfiBuildError::InconsistentAction)?,
    )
    .map_err(|_| FfiBuildError::Overflow)?;
    let action = layout
        .actions
        .get(index)
        .ok_or(FfiBuildError::InconsistentAction)?;
    let (action_id, kind, section_id, source, payload) = match action {
        Action::Link {
            id,
            section_id,
            source,
            target,
        } => (
            *id,
            KUMI_ACTION_LINK,
            section_id.0,
            *source,
            target.as_str(),
        ),
        Action::Note {
            id,
            section_id,
            source,
            note_id,
        } => (
            *id,
            KUMI_ACTION_NOTE,
            section_id.0,
            *source,
            note_id.as_str(),
        ),
    };
    if action_id != id || payload.is_empty() {
        return Err(FfiBuildError::InconsistentAction);
    }

    let (offset, len) = append_bytes(bytes, payload.as_bytes(), limits)?;
    let span = ActionSpan {
        kind,
        offset,
        len,
        section_id,
        source_start: source.start,
        source_end: source.end,
    };
    spans.insert(id, span);
    Ok(span)
}

fn validate_action_semantics(
    expected_kind: u32,
    section_id: u32,
    source: SourceRange,
    span: ActionSpan,
) -> Result<(), FfiBuildError> {
    if span.kind != expected_kind {
        return Err(FfiBuildError::InconsistentAction);
    }
    if expected_kind != KUMI_ACTION_NONE
        && (span.section_id != section_id
            || span.source_start != source.start
            || span.source_end != source.end)
    {
        return Err(FfiBuildError::InconsistentAction);
    }
    Ok(())
}

fn accessibility_action_kind(role: AccessibilityRole) -> u32 {
    match role {
        AccessibilityRole::Text | AccessibilityRole::Image => KUMI_ACTION_NONE,
        AccessibilityRole::Link => KUMI_ACTION_LINK,
        AccessibilityRole::Note => KUMI_ACTION_NOTE,
    }
}

fn accessibility_records(layout: &LayoutResult) -> Result<AccessibilityRecordParts, FfiBuildError> {
    validate_action_table(&layout.actions)?;
    accessibility_records_from_valid_actions(layout, FfiBuildLimits::PRODUCTION)
}

fn accessibility_records_from_valid_actions(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<AccessibilityRecordParts, FfiBuildError> {
    let mut records = Vec::new();
    let mut label_bytes = Vec::new();
    let mut action_bytes = Vec::new();
    let mut action_spans = HashMap::new();

    for chunk in &layout.chunks {
        for (range_index, range) in chunk.accessibility_ranges.iter().enumerate() {
            let range_index = checked_u32(range_index, limits)?;
            let (label_offset, label_len) = if let Some(label) = &range.label {
                append_bytes(&mut label_bytes, label.as_bytes(), limits)?
            } else {
                (label_bytes.len(), 0)
            };
            let action = action_span(
                layout,
                range.action_id,
                &mut action_bytes,
                &mut action_spans,
                limits,
            )?;
            validate_action_semantics(
                accessibility_action_kind(range.role),
                chunk.section_id.0,
                range.source,
                action,
            )?;

            for (rect_index, rect) in range.rects.iter().enumerate() {
                let rect_index = checked_u32(rect_index, limits)?;
                records.push(KumiAccessibilityRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    range_index,
                    rect_index,
                    role: accessibility_role_code(range.role),
                    source_start: range.source.start,
                    source_end: range.source.end,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                    label_offset,
                    label_len,
                    action_id: range.action_id.map_or(0, |id| id.0),
                    action_kind: action.kind,
                    action_offset: action.offset,
                    action_len: action.len,
                });
            }
        }
    }

    Ok((records, label_bytes, action_bytes))
}

fn accessibility_role_code(role: AccessibilityRole) -> u32 {
    match role {
        AccessibilityRole::Text => 1,
        AccessibilityRole::Link => 2,
        AccessibilityRole::Image => 3,
        AccessibilityRole::Note => 4,
    }
}

fn hit_action_kind(kind: HitKind) -> u32 {
    match kind {
        HitKind::Text | HitKind::Image => KUMI_ACTION_NONE,
        HitKind::Link => KUMI_ACTION_LINK,
        HitKind::Note => KUMI_ACTION_NOTE,
    }
}

fn hit_region_records(layout: &LayoutResult) -> Result<HitRegionRecordParts, FfiBuildError> {
    validate_action_table(&layout.actions)?;
    hit_region_records_from_valid_actions(layout, FfiBuildLimits::PRODUCTION)
}

fn hit_region_records_from_valid_actions(
    layout: &LayoutResult,
    limits: FfiBuildLimits,
) -> Result<HitRegionRecordParts, FfiBuildError> {
    let mut records = Vec::new();
    let mut action_bytes = Vec::new();
    let mut action_spans = HashMap::new();

    for chunk in &layout.chunks {
        for (region_index, region) in chunk.hit_regions.iter().enumerate() {
            let region_index = checked_u32(region_index, limits)?;
            let action = action_span(
                layout,
                region.action_id,
                &mut action_bytes,
                &mut action_spans,
                limits,
            )?;
            validate_action_semantics(
                hit_action_kind(region.kind),
                chunk.section_id.0,
                region.source,
                action,
            )?;

            for (rect_index, rect) in region.rects.iter().enumerate() {
                let rect_index = checked_u32(rect_index, limits)?;
                records.push(KumiHitRegionRecord {
                    chunk_id: chunk.chunk_id.0,
                    section_id: chunk.section_id.0,
                    region_index,
                    rect_index,
                    kind: hit_kind_code(region.kind),
                    source_start: region.source.start,
                    source_end: region.source.end,
                    x: rect.origin.x,
                    y: rect.origin.y,
                    width: rect.size.width,
                    height: rect.size.height,
                    action_id: region.action_id.map_or(0, |id| id.0),
                    action_kind: action.kind,
                    action_offset: action.offset,
                    action_len: action.len,
                });
            }
        }
    }

    Ok((records, action_bytes))
}

fn hit_kind_code(kind: HitKind) -> u32 {
    match kind {
        HitKind::Text => 1,
        HitKind::Link => 2,
        HitKind::Note => 3,
        HitKind::Image => 4,
    }
}

fn transfer_vec<T>(values: Vec<T>) -> (*mut T, usize) {
    PreparedBuffer::new(values).into_raw_parts()
}

impl KumiTextRunLayout {
    fn from_parts(
        (records, text_bytes, font_family_bytes): (Vec<KumiTextRunRecord>, Vec<u8>, Vec<u8>),
    ) -> Self {
        let (runs, len) = transfer_vec(records);
        let (text_ptr, text_len) = transfer_vec(text_bytes);
        let (font_family_ptr, font_family_len) = transfer_vec(font_family_bytes);

        Self {
            runs,
            len,
            text_ptr,
            text_len,
            font_family_ptr,
            font_family_len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            runs: std::ptr::null_mut(),
            len: 0,
            text_ptr: std::ptr::null_mut(),
            text_len: 0,
            font_family_ptr: std::ptr::null_mut(),
            font_family_len: 0,
            error_code,
        }
    }
}

impl KumiChunkLayout {
    fn from_records(records: Vec<KumiChunkRecord>) -> Self {
        let (records, len) = transfer_vec(records);
        Self {
            records,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiChunkPayloadLayout {
    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiVisibleChunkLayout {
    fn from_records(records: Vec<KumiVisibleChunkRecord>) -> Self {
        let len = records.len();
        let mut boxed = records.into_boxed_slice();
        let records = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        Self {
            records,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiLayoutTaskLayout {
    fn from_records(records: Vec<KumiLayoutTaskRecord>) -> Self {
        let len = records.len();
        let mut boxed = records.into_boxed_slice();
        let records = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        Self {
            records,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiImageLayout {
    fn from_records(records: Vec<KumiImageRecord>) -> Self {
        let (images, len) = transfer_vec(records);
        Self {
            images,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            images: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiRubyLayout {
    fn from_parts(
        (records, text_bytes, font_family_bytes): (Vec<KumiRubyRecord>, Vec<u8>, Vec<u8>),
    ) -> Self {
        let (records, len) = transfer_vec(records);
        let (text_ptr, text_len) = transfer_vec(text_bytes);
        let (font_family_ptr, font_family_len) = transfer_vec(font_family_bytes);

        Self {
            records,
            len,
            text_ptr,
            text_len,
            font_family_ptr,
            font_family_len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            text_ptr: std::ptr::null_mut(),
            text_len: 0,
            font_family_ptr: std::ptr::null_mut(),
            font_family_len: 0,
            error_code,
        }
    }
}

impl KumiVisualLayout {
    fn from_records(records: Vec<KumiVisualRecord>) -> Self {
        let (records, len) = transfer_vec(records);
        Self {
            records,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiInlineAtomLayout {
    fn from_parts(
        (records, text_bytes, font_family_bytes): (Vec<KumiInlineAtomRecord>, Vec<u8>, Vec<u8>),
    ) -> Self {
        let (records, len) = transfer_vec(records);
        let (text_ptr, text_len) = transfer_vec(text_bytes);
        let (font_family_ptr, font_family_len) = transfer_vec(font_family_bytes);

        Self {
            records,
            len,
            text_ptr,
            text_len,
            font_family_ptr,
            font_family_len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            text_ptr: std::ptr::null_mut(),
            text_len: 0,
            font_family_ptr: std::ptr::null_mut(),
            font_family_len: 0,
            error_code,
        }
    }
}

impl KumiSelectionLayout {
    fn from_records(records: Vec<KumiSelectionFragment>) -> Self {
        let len = records.len();
        let mut boxed = records.into_boxed_slice();
        let fragments = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        Self {
            fragments,
            len,
            error_code: 0,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            fragments: std::ptr::null_mut(),
            len: 0,
            error_code,
        }
    }
}

impl KumiAccessibilityLayout {
    fn from_parts((records, label_bytes, action_bytes): AccessibilityRecordParts) -> Self {
        let (records, len) = transfer_vec(records);
        let (label_ptr, label_len) = transfer_vec(label_bytes);
        let (action_ptr, action_len) = transfer_vec(action_bytes);

        Self {
            records,
            len,
            label_ptr,
            label_len,
            error_code: 0,
            action_ptr,
            action_len,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            label_ptr: std::ptr::null_mut(),
            label_len: 0,
            error_code,
            action_ptr: std::ptr::null_mut(),
            action_len: 0,
        }
    }
}

impl KumiHitRegionLayout {
    fn from_parts((records, action_bytes): HitRegionRecordParts) -> Self {
        let (records, len) = transfer_vec(records);
        let (action_ptr, action_len) = transfer_vec(action_bytes);

        Self {
            records,
            len,
            error_code: 0,
            action_ptr,
            action_len,
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            records: std::ptr::null_mut(),
            len: 0,
            error_code,
            action_ptr: std::ptr::null_mut(),
            action_len: 0,
        }
    }
}

struct PreparedNativeLayout {
    document_version: u64,
    viewport_width: f32,
    viewport_height: f32,
    chunks: PreparedBuffer<KumiChunkRecord>,
    chunk_payloads: PreparedBuffer<KumiChunkPayloadRecord>,
    text_runs: PreparedBuffer<KumiTextRunRecord>,
    text_bytes: PreparedBuffer<u8>,
    text_font_families: PreparedBuffer<u8>,
    images: PreparedBuffer<KumiImageRecord>,
    ruby: PreparedBuffer<KumiRubyRecord>,
    ruby_text: PreparedBuffer<u8>,
    ruby_font_families: PreparedBuffer<u8>,
    visuals: PreparedBuffer<KumiVisualRecord>,
    inline_atoms: PreparedBuffer<KumiInlineAtomRecord>,
    inline_text: PreparedBuffer<u8>,
    inline_font_families: PreparedBuffer<u8>,
    accessibility: PreparedBuffer<KumiAccessibilityRecord>,
    accessibility_labels: PreparedBuffer<u8>,
    accessibility_actions: PreparedBuffer<u8>,
    hit_regions: PreparedBuffer<KumiHitRegionRecord>,
    hit_actions: PreparedBuffer<u8>,
}

impl PreparedNativeLayout {
    fn prepare(layout: &LayoutResult, limits: FfiBuildLimits) -> Result<Self, FfiBuildError> {
        validate_action_table(&layout.actions)?;
        let chunks = PreparedBuffer::new(chunk_records(layout));
        let chunk_payloads = PreparedBuffer::new(chunk_payload_records(layout, limits)?);
        let (text_runs, text_bytes, text_font_families) = text_run_records(layout, limits)?;
        let text_runs = PreparedBuffer::new(text_runs);
        let text_bytes = PreparedBuffer::new(text_bytes);
        let text_font_families = PreparedBuffer::new(text_font_families);
        let images = PreparedBuffer::new(image_records(layout));
        let (ruby, ruby_text, ruby_font_families) = ruby_records(layout, limits)?;
        let ruby = PreparedBuffer::new(ruby);
        let ruby_text = PreparedBuffer::new(ruby_text);
        let ruby_font_families = PreparedBuffer::new(ruby_font_families);
        let visuals = PreparedBuffer::new(visual_records(layout));
        let (inline_atoms, inline_text, inline_font_families) =
            inline_atom_records(layout, limits)?;
        let inline_atoms = PreparedBuffer::new(inline_atoms);
        let inline_text = PreparedBuffer::new(inline_text);
        let inline_font_families = PreparedBuffer::new(inline_font_families);
        let (accessibility, accessibility_labels, accessibility_actions) =
            accessibility_records_from_valid_actions(layout, limits)?;
        let accessibility = PreparedBuffer::new(accessibility);
        let accessibility_labels = PreparedBuffer::new(accessibility_labels);
        let accessibility_actions = PreparedBuffer::new(accessibility_actions);
        let (hit_regions, hit_actions) = hit_region_records_from_valid_actions(layout, limits)?;
        let hit_regions = PreparedBuffer::new(hit_regions);
        let hit_actions = PreparedBuffer::new(hit_actions);

        Ok(Self {
            document_version: layout.document_version.0,
            viewport_width: layout.viewport.width,
            viewport_height: layout.viewport.height,
            chunks,
            chunk_payloads,
            text_runs,
            text_bytes,
            text_font_families,
            images,
            ruby,
            ruby_text,
            ruby_font_families,
            visuals,
            inline_atoms,
            inline_text,
            inline_font_families,
            accessibility,
            accessibility_labels,
            accessibility_actions,
            hit_regions,
            hit_actions,
        })
    }

    fn into_ffi(self) -> KumiNativeLayout {
        let (chunks, chunks_len) = self.chunks.into_raw_parts();
        let (chunk_payloads, chunk_payloads_len) = self.chunk_payloads.into_raw_parts();
        let (text_runs, text_runs_len) = self.text_runs.into_raw_parts();
        let (text_ptr, text_len) = self.text_bytes.into_raw_parts();
        let (text_font_family_ptr, text_font_family_len) = self.text_font_families.into_raw_parts();
        let (images, images_len) = self.images.into_raw_parts();
        let (ruby, ruby_len) = self.ruby.into_raw_parts();
        let (ruby_text_ptr, ruby_text_len) = self.ruby_text.into_raw_parts();
        let (ruby_font_family_ptr, ruby_font_family_len) = self.ruby_font_families.into_raw_parts();
        let (visuals, visuals_len) = self.visuals.into_raw_parts();
        let (inline_atoms, inline_atoms_len) = self.inline_atoms.into_raw_parts();
        let (inline_text_ptr, inline_text_len) = self.inline_text.into_raw_parts();
        let (inline_font_family_ptr, inline_font_family_len) =
            self.inline_font_families.into_raw_parts();
        let (accessibility, accessibility_len) = self.accessibility.into_raw_parts();
        let (accessibility_label_ptr, accessibility_label_len) =
            self.accessibility_labels.into_raw_parts();
        let (accessibility_action_ptr, accessibility_action_len) =
            self.accessibility_actions.into_raw_parts();
        let (hit_regions, hit_regions_len) = self.hit_regions.into_raw_parts();
        let (hit_action_ptr, hit_action_len) = self.hit_actions.into_raw_parts();

        KumiNativeLayout {
            document_version: self.document_version,
            viewport_width: self.viewport_width,
            viewport_height: self.viewport_height,
            chunks: KumiChunkLayout {
                records: chunks,
                len: chunks_len,
                error_code: 0,
            },
            chunk_payloads: KumiChunkPayloadLayout {
                records: chunk_payloads,
                len: chunk_payloads_len,
                error_code: 0,
            },
            text_runs: KumiTextRunLayout {
                runs: text_runs,
                len: text_runs_len,
                text_ptr,
                text_len,
                font_family_ptr: text_font_family_ptr,
                font_family_len: text_font_family_len,
                error_code: 0,
            },
            images: KumiImageLayout {
                images,
                len: images_len,
                error_code: 0,
            },
            ruby: KumiRubyLayout {
                records: ruby,
                len: ruby_len,
                text_ptr: ruby_text_ptr,
                text_len: ruby_text_len,
                font_family_ptr: ruby_font_family_ptr,
                font_family_len: ruby_font_family_len,
                error_code: 0,
            },
            visuals: KumiVisualLayout {
                records: visuals,
                len: visuals_len,
                error_code: 0,
            },
            inline_atoms: KumiInlineAtomLayout {
                records: inline_atoms,
                len: inline_atoms_len,
                text_ptr: inline_text_ptr,
                text_len: inline_text_len,
                font_family_ptr: inline_font_family_ptr,
                font_family_len: inline_font_family_len,
                error_code: 0,
            },
            accessibility: KumiAccessibilityLayout {
                records: accessibility,
                len: accessibility_len,
                label_ptr: accessibility_label_ptr,
                label_len: accessibility_label_len,
                error_code: 0,
                action_ptr: accessibility_action_ptr,
                action_len: accessibility_action_len,
            },
            hit_regions: KumiHitRegionLayout {
                records: hit_regions,
                len: hit_regions_len,
                error_code: 0,
                action_ptr: hit_action_ptr,
                action_len: hit_action_len,
            },
            error_code: 0,
        }
    }
}

impl KumiNativeLayout {
    fn from_layout(layout: &LayoutResult) -> Self {
        match PreparedNativeLayout::prepare(layout, FfiBuildLimits::PRODUCTION) {
            Ok(prepared) => prepared.into_ffi(),
            Err(error) => Self::error(error.code()),
        }
    }

    #[cfg(test)]
    fn from_layout_with_limits_for_test(layout: &LayoutResult, limits: FfiBuildLimits) -> Self {
        match PreparedNativeLayout::prepare(layout, limits) {
            Ok(prepared) => prepared.into_ffi(),
            Err(error) => Self::error(error.code()),
        }
    }

    fn error(error_code: u32) -> Self {
        Self {
            document_version: 0,
            viewport_width: 0.0,
            viewport_height: 0.0,
            chunks: KumiChunkLayout::error(error_code),
            chunk_payloads: KumiChunkPayloadLayout::error(error_code),
            text_runs: KumiTextRunLayout::error(error_code),
            images: KumiImageLayout::error(error_code),
            ruby: KumiRubyLayout::error(error_code),
            visuals: KumiVisualLayout::error(error_code),
            inline_atoms: KumiInlineAtomLayout::error(error_code),
            accessibility: KumiAccessibilityLayout::error(error_code),
            hit_regions: KumiHitRegionLayout::error(error_code),
            error_code,
        }
    }
}

#[derive(Debug)]
struct FfiShaper {
    host_shaper: KumiHostShaper,
    glyph_metrics: RefCell<Vec<KumiGlyphMetrics>>,
}

impl FfiShaper {
    fn new(host_shaper: KumiHostShaper) -> Self {
        Self {
            host_shaper,
            glyph_metrics: RefCell::new(Vec::new()),
        }
    }
}

impl Shaper for FfiShaper {
    fn shape(
        &self,
        text: &str,
        source: SourceRange,
        style: &ResolvedStyle,
    ) -> KumiResult<ShapedRun> {
        let Some(shape_run) = self.host_shaper.shape_run else {
            return Err(KumiCoreError::Layout("host shaper callback is missing"));
        };

        let char_count = text.chars().count();
        let glyph_capacity = (char_count.saturating_mul(2)).max(1);
        let mut glyph_metrics = self.glyph_metrics.borrow_mut();
        glyph_metrics.resize(glyph_capacity, KumiGlyphMetrics::default());

        let mut request = KumiShapeRunRequest {
            text_ptr: text.as_ptr(),
            text_len: text.len(),
            char_count,
            glyph_capacity: glyph_metrics.len(),
            font_family_ptr: style.font_family.as_ptr(),
            font_family_len: style.font_family.len(),
            font_size: style.font_size,
            font_weight: style.font_weight,
            line_height: style.line_height,
            writing_mode: writing_mode_code(style.writing_mode),
            proportional: style.proportional(),
        };
        let mut glyph_count = unsafe {
            shape_run(
                request,
                glyph_metrics.as_mut_ptr(),
                glyph_metrics.len(),
                self.host_shaper.user_data,
            )
        };
        if glyph_count > glyph_metrics.len() {
            glyph_metrics.resize(glyph_count, KumiGlyphMetrics::default());
            request.glyph_capacity = glyph_metrics.len();
            glyph_count = unsafe {
                shape_run(
                    request,
                    glyph_metrics.as_mut_ptr(),
                    glyph_metrics.len(),
                    self.host_shaper.user_data,
                )
            };
        }
        if glyph_count == 0 || glyph_count > glyph_metrics.len() {
            return Err(KumiCoreError::Layout("host shaper callback failed"));
        }

        let glyphs = glyph_metrics
            .iter()
            .take(glyph_count)
            .map(|metrics| Glyph {
                id: metrics.id,
                advance: metrics.advance,
                x_offset: metrics.x_offset,
                y_offset: metrics.y_offset,
                cluster: source.start + metrics.cluster,
                trim_start: metrics.trim_start,
                trim_end: metrics.trim_end,
            })
            .collect();

        Ok(ShapedRun {
            text: text.to_string(),
            source,
            glyphs,
            ascent: style.font_size * 0.8,
            descent: style.font_size * 0.2,
            leading: (style.line_height - style.font_size).max(0.0),
            writing_mode: style.writing_mode,
        })
    }
}

fn writing_mode_code(writing_mode: WritingMode) -> u32 {
    match writing_mode {
        WritingMode::HorizontalTb => 0,
        WritingMode::VerticalRl => 1,
    }
}

fn source_format(format: u32) -> Option<SourceFormat> {
    match format {
        0 => Some(SourceFormat::PlainText),
        1 => Some(SourceFormat::Markdown),
        2 => Some(SourceFormat::Xhtml),
        _ => None,
    }
}

fn read_utf8<'a>(ptr: *const u8, len: usize) -> Result<&'a str, String> {
    if ptr.is_null() {
        return if len == 0 {
            Ok("")
        } else {
            Err("content pointer is null".to_string())
        };
    }

    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).map_err(|error| error.to_string())
}

fn response_to_buffer(response: &FfiResponse) -> KumiFfiBuffer {
    let bytes = match serde_json::to_vec(response) {
        Ok(bytes) => bytes,
        Err(error) => format!(r#"{{"status":"error","message":"{error}"}}"#).into_bytes(),
    };
    let len = bytes.len();
    let boxed = bytes.into_boxed_slice();
    let ptr = Box::into_raw(boxed) as *mut u8;
    KumiFfiBuffer { ptr, len }
}

#[cfg(test)]
mod tests {
    use kumi_core::action::{Action, ActionId};
    use kumi_core::api::{KumiEngine, LayoutSourceRequest, SourceFormat};
    use kumi_core::display_list::{AccessibilityRole, HitKind, LayoutResult};
    use kumi_core::layout::ViewportSpec;
    use kumi_core::shaping::MockShaper;
    use kumi_core::shaping::Shaper;
    use kumi_core::source::{SectionId, SourceRange};
    use kumi_core::style::ResolvedStyle;
    use serde_json::Value;

    use super::{
        accessibility_layout_from_layout, accessibility_records, build_drop_counts_for_test,
        checked_add, checked_u32, hit_region_layout_from_layout, hit_region_records,
        kumi_accessibility_layout_free, kumi_chunk_layout_free, kumi_ffi_abi_version,
        kumi_ffi_buffer_free, kumi_hit_region_layout_free, kumi_image_layout_free,
        kumi_inline_atom_layout_free, kumi_layout_accessibility_with_shaper,
        kumi_layout_chunks_with_shaper, kumi_layout_hit_regions_with_shaper,
        kumi_layout_images_with_shaper, kumi_layout_inline_atoms_with_shaper,
        kumi_layout_native_with_shaper, kumi_layout_ruby_with_shaper,
        kumi_layout_selection_fragments_with_shaper, kumi_layout_source_json,
        kumi_layout_source_json_with_shaper, kumi_layout_task_layout_free,
        kumi_layout_text_runs_with_shaper, kumi_layout_visuals_with_shaper,
        kumi_native_layout_free, kumi_ruby_layout_free, kumi_schedule_chunks_from_records,
        kumi_schedule_chunks_write_records, kumi_selection_layout_free, kumi_text_run_layout_free,
        kumi_visible_chunk_layout_free, kumi_visible_chunks_from_records,
        kumi_visible_chunks_write_records, kumi_visual_layout_free, native_layout_from_layout,
        reset_build_drop_counts_for_test, FfiBuildError, FfiBuildLimits, FfiShaper,
        KumiChunkRecord, KumiGlyphMetrics, KumiHostShaper, KumiLayoutTaskRecord, KumiNativeLayout,
        KumiShapeRunRequest, KumiVisibleChunkRecord, KUMI_ACTION_LINK, KUMI_ACTION_NONE,
        KUMI_ACTION_NOTE, KUMI_FFI_ERROR_BUFFER_TOO_SMALL, KUMI_FFI_ERROR_INVALID_UTF8,
        KUMI_FFI_ERROR_LAYOUT, KUMI_FFI_ERROR_OVERFLOW,
    };

    #[test]
    fn ffi_layout_source_json_returns_serialized_layout() {
        let content = "hello";
        let buffer = kumi_layout_source_json(0, content.as_ptr(), content.len(), 200.0, 600.0);

        assert!(!buffer.ptr.is_null());
        assert!(buffer.len > 0);

        let bytes = unsafe { std::slice::from_raw_parts(buffer.ptr, buffer.len) };
        let value: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["text"],
            "hello"
        );

        unsafe {
            kumi_ffi_buffer_free(buffer);
        }
    }

    #[test]
    fn ffi_abi_version_is_exposed() {
        assert_eq!(kumi_ffi_abi_version(), 12);
    }

    fn source_json_regression(format: u32, content: &str, width: f32) -> Value {
        let buffer = kumi_layout_source_json(format, content.as_ptr(), content.len(), width, 640.0);
        assert!(!buffer.ptr.is_null());
        let value =
            serde_json::from_slice(unsafe { std::slice::from_raw_parts(buffer.ptr, buffer.len) });
        unsafe {
            kumi_ffi_buffer_free(buffer);
        }
        value.unwrap()
    }

    #[test]
    fn ffi_source_json_narrow_final_punctuation_succeeds() {
        let value = source_json_regression(0, "あ。", 10.0);
        assert_eq!(value["status"], "ok", "{value}");
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["text"],
            "あ。"
        );
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["source"],
            serde_json::json!({"start": 0, "end": 2})
        );
    }

    #[test]
    fn ffi_source_json_xhtml_entities_succeed() {
        let value = source_json_regression(
            2,
            "<html><body><p>日本語 &amp; 日本語テキスト</p></body></html>",
            320.0,
        );
        assert_eq!(value["status"], "ok", "{value}");
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["text"],
            "日本語 & 日本語テキスト"
        );
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["source"],
            serde_json::json!({"start": 15, "end": 32})
        );
    }

    #[test]
    fn ffi_source_json_empty_xhtml_paragraphs_preserve_neighbors() {
        let value = source_json_regression(
            2,
            "<html><body><p>first</p><p/><p><span/></p><p>last</p></body></html>",
            320.0,
        );
        assert_eq!(value["status"], "ok", "{value}");
        let items = value["layout"]["chunks"][0]["items"].as_array().unwrap();
        let texts = items
            .iter()
            .filter_map(|item| item["TextRun"]["text"].as_str())
            .collect::<Vec<_>>();
        assert_eq!(texts, vec!["first", "last"]);
    }

    unsafe extern "C" fn shape_ten_px_advances_for_actions(
        request: KumiShapeRunRequest,
        glyphs_ptr: *mut KumiGlyphMetrics,
        glyphs_capacity: usize,
        _user_data: *mut std::ffi::c_void,
    ) -> usize {
        let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
        for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
            *glyph = KumiGlyphMetrics {
                id: index as u32 + 1,
                advance: 10.0,
                x_offset: 0.0,
                y_offset: 0.0,
                cluster: index as u32,
                ..Default::default()
            };
        }
        request.char_count
    }

    fn action_test_shaper() -> KumiHostShaper {
        KumiHostShaper {
            shape_run: Some(shape_ten_px_advances_for_actions),
            user_data: std::ptr::null_mut(),
        }
    }

    fn action_test_layout(content: &str, width: f32) -> LayoutResult {
        KumiEngine::new(MockShaper::new(10.0))
            .layout_source(LayoutSourceRequest {
                format: SourceFormat::Xhtml,
                content: content.to_string(),
                viewport: ViewportSpec {
                    width,
                    height: 600.0,
                },
            })
            .unwrap()
    }

    fn aggregate_owned_non_null_buffer_count(layout: &KumiNativeLayout) -> usize {
        [
            !layout.chunks.records.is_null(),
            !layout.chunk_payloads.records.is_null(),
            !layout.text_runs.runs.is_null(),
            !layout.text_runs.text_ptr.is_null(),
            !layout.text_runs.font_family_ptr.is_null(),
            !layout.images.images.is_null(),
            !layout.ruby.records.is_null(),
            !layout.ruby.text_ptr.is_null(),
            !layout.ruby.font_family_ptr.is_null(),
            !layout.visuals.records.is_null(),
            !layout.inline_atoms.records.is_null(),
            !layout.inline_atoms.text_ptr.is_null(),
            !layout.inline_atoms.font_family_ptr.is_null(),
            !layout.accessibility.records.is_null(),
            !layout.accessibility.label_ptr.is_null(),
            !layout.accessibility.action_ptr.is_null(),
            !layout.hit_regions.records.is_null(),
            !layout.hit_regions.action_ptr.is_null(),
        ]
        .into_iter()
        .filter(|is_non_null| *is_non_null)
        .count()
    }

    fn assert_aggregate_owned_buffers_are_null(layout: &KumiNativeLayout) {
        assert!(layout.chunks.records.is_null());
        assert_eq!(layout.chunks.len, 0);
        assert!(layout.chunk_payloads.records.is_null());
        assert_eq!(layout.chunk_payloads.len, 0);
        assert!(layout.text_runs.runs.is_null());
        assert_eq!(layout.text_runs.len, 0);
        assert!(layout.text_runs.text_ptr.is_null());
        assert_eq!(layout.text_runs.text_len, 0);
        assert!(layout.text_runs.font_family_ptr.is_null());
        assert_eq!(layout.text_runs.font_family_len, 0);
        assert!(layout.images.images.is_null());
        assert_eq!(layout.images.len, 0);
        assert!(layout.ruby.records.is_null());
        assert_eq!(layout.ruby.len, 0);
        assert!(layout.ruby.text_ptr.is_null());
        assert_eq!(layout.ruby.text_len, 0);
        assert!(layout.ruby.font_family_ptr.is_null());
        assert_eq!(layout.ruby.font_family_len, 0);
        assert!(layout.visuals.records.is_null());
        assert_eq!(layout.visuals.len, 0);
        assert!(layout.inline_atoms.records.is_null());
        assert_eq!(layout.inline_atoms.len, 0);
        assert!(layout.inline_atoms.text_ptr.is_null());
        assert_eq!(layout.inline_atoms.text_len, 0);
        assert!(layout.inline_atoms.font_family_ptr.is_null());
        assert_eq!(layout.inline_atoms.font_family_len, 0);
        assert!(layout.accessibility.records.is_null());
        assert_eq!(layout.accessibility.len, 0);
        assert!(layout.accessibility.label_ptr.is_null());
        assert_eq!(layout.accessibility.label_len, 0);
        assert!(layout.accessibility.action_ptr.is_null());
        assert_eq!(layout.accessibility.action_len, 0);
        assert!(layout.hit_regions.records.is_null());
        assert_eq!(layout.hit_regions.len, 0);
        assert!(layout.hit_regions.action_ptr.is_null());
        assert_eq!(layout.hit_regions.action_len, 0);
    }

    #[test]
    fn aggregate_overflow_returns_only_null_owned_buffers() {
        let layout = action_test_layout(
            r#"<html><body><p><a href="https://example.com">link</a></p></body></html>"#,
            20.0,
        );
        let limits = FfiBuildLimits {
            max_index: 0,
            max_bytes: usize::MAX,
        };

        let output = KumiNativeLayout::from_layout_with_limits_for_test(&layout, limits);

        assert_eq!(output.error_code, KUMI_FFI_ERROR_OVERFLOW);
        assert_eq!(output.document_version, 0);
        assert_aggregate_owned_buffers_are_null(&output);
        unsafe {
            kumi_native_layout_free(output);
        }
    }

    #[test]
    fn aggregate_checked_helpers_reject_injected_and_machine_overflow() {
        let production = FfiBuildLimits::PRODUCTION;
        assert_eq!(checked_u32(u32::MAX as usize, production), Ok(u32::MAX));
        assert_eq!(
            checked_u32(u32::MAX as usize + 1, production),
            Err(FfiBuildError::Overflow)
        );
        assert_eq!(
            checked_u32(
                1,
                FfiBuildLimits {
                    max_index: 0,
                    max_bytes: usize::MAX,
                },
            ),
            Err(FfiBuildError::Overflow)
        );
        assert_eq!(
            checked_add(usize::MAX, 1, production),
            Err(FfiBuildError::Overflow)
        );
        assert_eq!(
            checked_add(
                4,
                1,
                FfiBuildLimits {
                    max_index: u32::MAX as usize,
                    max_bytes: 4,
                },
            ),
            Err(FfiBuildError::Overflow)
        );
    }

    #[test]
    fn aggregate_prepared_buffers_roll_back_after_late_byte_limit_failure() {
        let layout = action_test_layout(
            r#"<html><body><p><a href="https://example.com">link</a></p></body></html>"#,
            100.0,
        );
        reset_build_drop_counts_for_test();

        let output = KumiNativeLayout::from_layout_with_limits_for_test(
            &layout,
            FfiBuildLimits {
                max_index: u32::MAX as usize,
                max_bytes: 4,
            },
        );
        let counts = build_drop_counts_for_test();

        assert_eq!(output.error_code, KUMI_FFI_ERROR_OVERFLOW);
        assert_aggregate_owned_buffers_are_null(&output);
        assert!(counts.prepared >= 2);
        assert_eq!(counts.prepared, counts.rolled_back);
        assert_eq!(counts.transferred, 0);
        assert_eq!(counts.freed, 0);
    }

    #[test]
    fn aggregate_prepared_buffers_transfer_once_and_free_once() {
        let layout = action_test_layout(
            r#"<html><body><p><a href="https://example.com">link</a></p></body></html>"#,
            100.0,
        );
        reset_build_drop_counts_for_test();

        let output =
            KumiNativeLayout::from_layout_with_limits_for_test(&layout, FfiBuildLimits::PRODUCTION);

        assert_eq!(output.error_code, 0);
        assert!(output.images.images.is_null());
        assert_eq!(output.images.len, 0);
        assert!(output.ruby.records.is_null());
        assert_eq!(output.ruby.len, 0);
        assert!(output.inline_atoms.records.is_null());
        assert_eq!(output.inline_atoms.len, 0);
        let non_null_buffers = aggregate_owned_non_null_buffer_count(&output);
        let transferred = build_drop_counts_for_test();
        assert!(non_null_buffers > 0);
        assert_eq!(transferred.prepared, non_null_buffers);
        assert_eq!(transferred.transferred, non_null_buffers);
        assert_eq!(transferred.rolled_back, 0);
        assert_eq!(transferred.freed, 0);

        unsafe {
            kumi_native_layout_free(output);
        }

        let freed = build_drop_counts_for_test();
        assert_eq!(freed.prepared, non_null_buffers);
        assert_eq!(freed.transferred, non_null_buffers);
        assert_eq!(freed.rolled_back, 0);
        assert_eq!(freed.freed, non_null_buffers);
    }

    fn char_offset(input: &str, byte_offset: usize) -> u32 {
        input[..byte_offset].chars().count() as u32
    }

    #[test]
    fn ffi_action_records_keep_their_header_shape() {
        let header = include_str!("../include/kumi_ffi.h");

        assert_eq!(kumi_ffi_abi_version(), 12);
        assert_eq!(KUMI_FFI_ERROR_OVERFLOW, 6);
        assert!(header.contains("#define KUMI_ACTION_NONE 0"));
        assert!(header.contains("#define KUMI_ACTION_LINK 1"));
        assert!(header.contains("#define KUMI_ACTION_NOTE 2"));
        assert!(header.contains("uint64_t action_id;"));
        assert!(header.contains("uint8_t *action_ptr;"));
    }

    #[test]
    fn ffi_action_wrapped_link_records_share_one_interned_utf8_payload() {
        let target = "https://例.example/😀";
        let link = format!(r#"<a href="{target}">abcdefgh</a>"#);
        let content = format!("<html><body><p>{link}</p></body></html>");
        let expected_source_start = char_offset(&content, content.find(&link).unwrap());
        let expected_source_end = expected_source_start + link.chars().count() as u32;

        let accessibility = kumi_layout_accessibility_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            20.0,
            600.0,
            action_test_shaper(),
        );
        let hit_regions = kumi_layout_hit_regions_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            20.0,
            600.0,
            action_test_shaper(),
        );

        assert_eq!(accessibility.error_code, 0);
        assert_eq!(hit_regions.error_code, 0);
        let accessibility_records =
            unsafe { std::slice::from_raw_parts(accessibility.records, accessibility.len) };
        let hit_records =
            unsafe { std::slice::from_raw_parts(hit_regions.records, hit_regions.len) };
        let link_accessibility = accessibility_records
            .iter()
            .filter(|record| record.role == 2)
            .collect::<Vec<_>>();
        let link_hits = hit_records
            .iter()
            .filter(|record| record.kind == 2)
            .collect::<Vec<_>>();

        assert!(link_accessibility.len() > 1);
        assert!(link_hits.len() > 1);
        for record in link_accessibility.iter().copied() {
            assert_eq!(record.action_id, 1);
            assert_eq!(record.action_kind, KUMI_ACTION_LINK);
            assert_eq!(record.action_offset, 0);
            assert_eq!(record.action_len, target.len());
            assert_eq!(record.section_id, 0);
            assert_eq!(record.source_start, expected_source_start);
            assert_eq!(record.source_end, expected_source_end);
        }
        for record in link_hits.iter().copied() {
            assert_eq!(record.action_id, 1);
            assert_eq!(record.action_kind, KUMI_ACTION_LINK);
            assert_eq!(record.action_offset, 0);
            assert_eq!(record.action_len, target.len());
            assert_eq!(record.section_id, 0);
            assert_eq!(record.source_start, expected_source_start);
            assert_eq!(record.source_end, expected_source_end);
        }

        assert_eq!(accessibility.action_len, target.len());
        assert_eq!(hit_regions.action_len, target.len());
        let accessibility_action = unsafe {
            std::slice::from_raw_parts(accessibility.action_ptr, accessibility.action_len)
        };
        let hit_action =
            unsafe { std::slice::from_raw_parts(hit_regions.action_ptr, hit_regions.action_len) };
        assert_eq!(accessibility_action, target.as_bytes());
        assert_eq!(hit_action, target.as_bytes());
        assert_eq!(std::str::from_utf8(accessibility_action).unwrap(), target);
        assert_eq!(std::str::from_utf8(hit_action).unwrap(), target);

        unsafe {
            kumi_accessibility_layout_free(accessibility);
            kumi_hit_region_layout_free(hit_regions);
        }
    }

    #[test]
    fn ffi_action_note_and_none_descriptors_cover_role_and_kind_matrices() {
        let content = r#"<html><body><p>T<a data-kumi-noteref="n1">*</a></p><img src="cover.png" width="20" height="20" alt="cover"/></body></html>"#;
        let accessibility = kumi_layout_accessibility_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            action_test_shaper(),
        );
        let hit_regions = kumi_layout_hit_regions_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            action_test_shaper(),
        );

        assert_eq!(accessibility.error_code, 0);
        assert_eq!(hit_regions.error_code, 0);
        let accessibility_records =
            unsafe { std::slice::from_raw_parts(accessibility.records, accessibility.len) };
        let hit_records =
            unsafe { std::slice::from_raw_parts(hit_regions.records, hit_regions.len) };
        let note_accessibility = accessibility_records
            .iter()
            .find(|record| record.role == 4)
            .unwrap();
        let note_hit = hit_records.iter().find(|record| record.kind == 3).unwrap();

        for (id, kind, offset, len) in [
            (
                note_accessibility.action_id,
                note_accessibility.action_kind,
                note_accessibility.action_offset,
                note_accessibility.action_len,
            ),
            (
                note_hit.action_id,
                note_hit.action_kind,
                note_hit.action_offset,
                note_hit.action_len,
            ),
        ] {
            assert_eq!(id, 1);
            assert_eq!(kind, KUMI_ACTION_NOTE);
            assert_eq!(offset, 0);
            assert_eq!(len, 2);
        }

        for record in accessibility_records
            .iter()
            .filter(|record| record.role == 1 || record.role == 3)
        {
            assert_eq!(record.action_id, 0);
            assert_eq!(record.action_kind, KUMI_ACTION_NONE);
            assert_eq!(record.action_offset, 0);
            assert_eq!(record.action_len, 0);
        }
        for record in hit_records
            .iter()
            .filter(|record| record.kind == 1 || record.kind == 4)
        {
            assert_eq!(record.action_id, 0);
            assert_eq!(record.action_kind, KUMI_ACTION_NONE);
            assert_eq!(record.action_offset, 0);
            assert_eq!(record.action_len, 0);
        }

        let accessibility_action = unsafe {
            std::slice::from_raw_parts(accessibility.action_ptr, accessibility.action_len)
        };
        let hit_action =
            unsafe { std::slice::from_raw_parts(hit_regions.action_ptr, hit_regions.action_len) };
        assert_eq!(accessibility_action, b"n1");
        assert_eq!(hit_action, b"n1");

        unsafe {
            kumi_accessibility_layout_free(accessibility);
            kumi_hit_region_layout_free(hit_regions);
        }
    }

    #[test]
    fn ffi_action_inconsistent_tables_fail_the_entire_record_build() {
        let content = r#"<html><body><p><a href="target">link</a></p></body></html>"#;

        let mut empty_payload = action_test_layout(content, 200.0);
        let Action::Link { target, .. } = &mut empty_payload.actions[0] else {
            panic!("expected link action");
        };
        target.clear();
        assert_eq!(
            accessibility_records(&empty_payload),
            Err(FfiBuildError::InconsistentAction)
        );

        let mut unknown_id = action_test_layout(content, 200.0);
        let link_hit = unknown_id.chunks[0]
            .hit_regions
            .iter_mut()
            .find(|record| record.kind == HitKind::Link)
            .unwrap();
        link_hit.action_id = Some(ActionId(99));
        assert_eq!(
            hit_region_records(&unknown_id),
            Err(FfiBuildError::InconsistentAction)
        );

        let mut inconsistent_source = action_test_layout(content, 200.0);
        let Action::Link { source, .. } = &mut inconsistent_source.actions[0] else {
            panic!("expected link action");
        };
        *source = SourceRange::new(0, 1);
        assert_eq!(
            accessibility_records(&inconsistent_source),
            Err(FfiBuildError::InconsistentAction)
        );

        let mut inconsistent_kind = action_test_layout(content, 200.0);
        let link_range = inconsistent_kind.chunks[0]
            .accessibility_ranges
            .iter_mut()
            .find(|record| record.role == AccessibilityRole::Link)
            .unwrap();
        link_range.role = AccessibilityRole::Text;
        assert_eq!(
            accessibility_records(&inconsistent_kind),
            Err(FfiBuildError::InconsistentAction)
        );
    }

    fn assert_action_builders_return_all_null_layout_errors(layout: &LayoutResult) {
        let accessibility = accessibility_layout_from_layout(layout);
        assert_eq!(accessibility.error_code, KUMI_FFI_ERROR_LAYOUT);
        assert!(accessibility.records.is_null());
        assert_eq!(accessibility.len, 0);
        assert!(accessibility.label_ptr.is_null());
        assert_eq!(accessibility.label_len, 0);
        assert!(accessibility.action_ptr.is_null());
        assert_eq!(accessibility.action_len, 0);

        let hit_regions = hit_region_layout_from_layout(layout);
        assert_eq!(hit_regions.error_code, KUMI_FFI_ERROR_LAYOUT);
        assert!(hit_regions.records.is_null());
        assert_eq!(hit_regions.len, 0);
        assert!(hit_regions.action_ptr.is_null());
        assert_eq!(hit_regions.action_len, 0);

        let aggregate = native_layout_from_layout(layout);
        assert_eq!(aggregate.error_code, KUMI_FFI_ERROR_LAYOUT);
        assert_eq!(aggregate.document_version, 0);
        assert!(aggregate.chunks.records.is_null());
        assert_eq!(aggregate.chunks.len, 0);
        assert!(aggregate.chunk_payloads.records.is_null());
        assert_eq!(aggregate.chunk_payloads.len, 0);
        assert!(aggregate.text_runs.runs.is_null());
        assert_eq!(aggregate.text_runs.len, 0);
        assert!(aggregate.text_runs.text_ptr.is_null());
        assert_eq!(aggregate.text_runs.text_len, 0);
        assert!(aggregate.text_runs.font_family_ptr.is_null());
        assert_eq!(aggregate.text_runs.font_family_len, 0);
        assert!(aggregate.images.images.is_null());
        assert_eq!(aggregate.images.len, 0);
        assert!(aggregate.ruby.records.is_null());
        assert_eq!(aggregate.ruby.len, 0);
        assert!(aggregate.ruby.text_ptr.is_null());
        assert_eq!(aggregate.ruby.text_len, 0);
        assert!(aggregate.ruby.font_family_ptr.is_null());
        assert_eq!(aggregate.ruby.font_family_len, 0);
        assert!(aggregate.visuals.records.is_null());
        assert_eq!(aggregate.visuals.len, 0);
        assert!(aggregate.inline_atoms.records.is_null());
        assert_eq!(aggregate.inline_atoms.len, 0);
        assert!(aggregate.inline_atoms.text_ptr.is_null());
        assert_eq!(aggregate.inline_atoms.text_len, 0);
        assert!(aggregate.inline_atoms.font_family_ptr.is_null());
        assert_eq!(aggregate.inline_atoms.font_family_len, 0);
        assert!(aggregate.accessibility.records.is_null());
        assert_eq!(aggregate.accessibility.len, 0);
        assert!(aggregate.accessibility.label_ptr.is_null());
        assert_eq!(aggregate.accessibility.label_len, 0);
        assert!(aggregate.accessibility.action_ptr.is_null());
        assert_eq!(aggregate.accessibility.action_len, 0);
        assert!(aggregate.hit_regions.records.is_null());
        assert_eq!(aggregate.hit_regions.len, 0);
        assert!(aggregate.hit_regions.action_ptr.is_null());
        assert_eq!(aggregate.hit_regions.action_len, 0);

        unsafe {
            kumi_accessibility_layout_free(accessibility);
            kumi_hit_region_layout_free(hit_regions);
            kumi_native_layout_free(aggregate);
        }
    }

    fn layout_with_one_referenced_link() -> LayoutResult {
        action_test_layout(
            r#"<html><body><p><a href="target">link</a></p></body></html>"#,
            200.0,
        )
    }

    pub(super) fn assert_action_buffer_size_depends_on_semantic_actions() {
        let target = "https://example.com/repeated-target";
        let content = format!(
            r#"<html><body><p><a href="{target}">abcdefghijklmnopqrstuvwxyz0123456789</a></p></body></html>"#
        );
        let narrow = native_layout_from_layout(&action_test_layout(&content, 20.0));
        let wide = native_layout_from_layout(&action_test_layout(&content, 200.0));

        assert_eq!(narrow.error_code, 0);
        assert_eq!(wide.error_code, 0);
        assert!(narrow.hit_regions.len > wide.hit_regions.len);
        assert!(narrow.accessibility.len > wide.accessibility.len);
        assert_eq!(narrow.hit_regions.action_len, target.len());
        assert_eq!(wide.hit_regions.action_len, target.len());
        assert_eq!(narrow.accessibility.action_len, target.len());
        assert_eq!(wide.accessibility.action_len, target.len());

        unsafe {
            kumi_native_layout_free(narrow);
            kumi_native_layout_free(wide);
        }
    }

    #[test]
    fn ffi_action_complete_table_validation_rejects_unreferenced_empty_action() {
        let mut layout = layout_with_one_referenced_link();
        layout.actions.push(Action::Note {
            id: ActionId(2),
            section_id: SectionId(0),
            source: SourceRange::new(0, 1),
            note_id: String::new(),
        });

        assert_action_builders_return_all_null_layout_errors(&layout);
    }

    #[test]
    fn ffi_action_complete_table_validation_rejects_unreferenced_zero_and_duplicate_ids() {
        let mut zero_id = layout_with_one_referenced_link();
        zero_id.actions.push(Action::Note {
            id: ActionId(0),
            section_id: SectionId(0),
            source: SourceRange::new(0, 1),
            note_id: "note-zero".to_string(),
        });
        assert_action_builders_return_all_null_layout_errors(&zero_id);

        let mut duplicate_id = layout_with_one_referenced_link();
        duplicate_id.actions.push(Action::Note {
            id: ActionId(1),
            section_id: SectionId(0),
            source: SourceRange::new(0, 1),
            note_id: "note-duplicate".to_string(),
        });
        assert_action_builders_return_all_null_layout_errors(&duplicate_id);
    }

    #[test]
    fn ffi_action_complete_table_validation_rejects_unreferenced_out_of_order_ids() {
        let mut layout = layout_with_one_referenced_link();
        layout.actions.push(Action::Note {
            id: ActionId(3),
            section_id: SectionId(0),
            source: SourceRange::new(0, 1),
            note_id: "note-three".to_string(),
        });
        layout.actions.push(Action::Note {
            id: ActionId(2),
            section_id: SectionId(0),
            source: SourceRange::new(1, 2),
            note_id: "note-two".to_string(),
        });

        assert_action_builders_return_all_null_layout_errors(&layout);
    }

    #[test]
    fn ffi_action_complete_table_validation_does_not_export_unreferenced_payloads() {
        let mut layout = layout_with_one_referenced_link();
        layout.actions.push(Action::Note {
            id: ActionId(2),
            section_id: SectionId(0),
            source: SourceRange::new(0, 1),
            note_id: "unreferenced-note".to_string(),
        });

        let accessibility = accessibility_layout_from_layout(&layout);
        let hit_regions = hit_region_layout_from_layout(&layout);
        let aggregate = native_layout_from_layout(&layout);
        assert_eq!(accessibility.error_code, 0);
        assert_eq!(hit_regions.error_code, 0);
        assert_eq!(aggregate.error_code, 0);

        let accessibility_actions = unsafe {
            std::slice::from_raw_parts(accessibility.action_ptr, accessibility.action_len)
        };
        let hit_actions =
            unsafe { std::slice::from_raw_parts(hit_regions.action_ptr, hit_regions.action_len) };
        let aggregate_accessibility_actions = unsafe {
            std::slice::from_raw_parts(
                aggregate.accessibility.action_ptr,
                aggregate.accessibility.action_len,
            )
        };
        let aggregate_hit_actions = unsafe {
            std::slice::from_raw_parts(
                aggregate.hit_regions.action_ptr,
                aggregate.hit_regions.action_len,
            )
        };
        assert_eq!(accessibility_actions, b"target");
        assert_eq!(hit_actions, b"target");
        assert_eq!(aggregate_accessibility_actions, b"target");
        assert_eq!(aggregate_hit_actions, b"target");

        unsafe {
            kumi_accessibility_layout_free(accessibility);
            kumi_hit_region_layout_free(hit_regions);
            kumi_native_layout_free(aggregate);
        }
    }

    #[test]
    fn ffi_action_error_layouts_own_no_partial_buffers() {
        let invalid_xhtml = "<html><body><p>broken</body></html>";
        let accessibility = kumi_layout_accessibility_with_shaper(
            2,
            invalid_xhtml.as_ptr(),
            invalid_xhtml.len(),
            200.0,
            600.0,
            action_test_shaper(),
        );
        let hit_regions = kumi_layout_hit_regions_with_shaper(
            2,
            invalid_xhtml.as_ptr(),
            invalid_xhtml.len(),
            200.0,
            600.0,
            action_test_shaper(),
        );

        assert_eq!(accessibility.error_code, KUMI_FFI_ERROR_LAYOUT);
        assert!(accessibility.records.is_null());
        assert_eq!(accessibility.len, 0);
        assert!(accessibility.label_ptr.is_null());
        assert_eq!(accessibility.label_len, 0);
        assert!(accessibility.action_ptr.is_null());
        assert_eq!(accessibility.action_len, 0);
        assert_eq!(hit_regions.error_code, KUMI_FFI_ERROR_LAYOUT);
        assert!(hit_regions.records.is_null());
        assert_eq!(hit_regions.len, 0);
        assert!(hit_regions.action_ptr.is_null());
        assert_eq!(hit_regions.action_len, 0);

        unsafe {
            kumi_accessibility_layout_free(accessibility);
            kumi_hit_region_layout_free(hit_regions);
        }
    }

    #[test]
    fn ffi_layout_text_runs_returns_named_error_codes() {
        unsafe extern "C" fn shape_noop(
            request: KumiShapeRunRequest,
            _glyphs_ptr: *mut KumiGlyphMetrics,
            _glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            request.char_count
        }

        let shaper = KumiHostShaper {
            shape_run: Some(shape_noop),
            user_data: std::ptr::null_mut(),
        };
        let invalid_utf8 = [0xff_u8];
        let invalid_utf8_layout = kumi_layout_text_runs_with_shaper(
            0,
            invalid_utf8.as_ptr(),
            invalid_utf8.len(),
            200.0,
            600.0,
            shaper,
        );
        assert_eq!(invalid_utf8_layout.error_code, KUMI_FFI_ERROR_INVALID_UTF8);

        let invalid_xhtml = "<html><body><p>broken</body></html>";
        let layout_error = kumi_layout_text_runs_with_shaper(
            2,
            invalid_xhtml.as_ptr(),
            invalid_xhtml.len(),
            200.0,
            600.0,
            shaper,
        );
        assert_eq!(layout_error.error_code, KUMI_FFI_ERROR_LAYOUT);
    }

    #[test]
    fn ffi_layout_source_json_uses_host_shaper_advances() {
        unsafe extern "C" fn shape_seven_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            assert_eq!(request.font_weight, 400);
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(4).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 7.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            4
        }

        let content = "abcd";
        let shaper = KumiHostShaper {
            shape_run: Some(shape_seven_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let buffer = kumi_layout_source_json_with_shaper(
            0,
            content.as_ptr(),
            content.len(),
            22.0,
            600.0,
            shaper,
        );

        assert!(!buffer.ptr.is_null());

        let bytes = unsafe { std::slice::from_raw_parts(buffer.ptr, buffer.len) };
        let value: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["text"],
            "abc"
        );
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["rect"]["size"]["width"],
            21.0
        );

        unsafe {
            kumi_ffi_buffer_free(buffer);
        }
    }

    #[test]
    fn ffi_layout_source_json_uses_host_glyph_clusters() {
        unsafe extern "C" fn shape_clustered_glyphs(
            _request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            assert!(glyphs_capacity >= 2);
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            glyphs[0] = KumiGlyphMetrics {
                id: 101,
                advance: 14.0,
                x_offset: 0.0,
                y_offset: 0.0,
                cluster: 0,
                ..Default::default()
            };
            glyphs[1] = KumiGlyphMetrics {
                id: 102,
                advance: 7.0,
                x_offset: 0.0,
                y_offset: 0.0,
                cluster: 2,
                ..Default::default()
            };
            2
        }

        let content = "abcd";
        let shaper = KumiHostShaper {
            shape_run: Some(shape_clustered_glyphs),
            user_data: std::ptr::null_mut(),
        };
        let buffer = kumi_layout_source_json_with_shaper(
            0,
            content.as_ptr(),
            content.len(),
            15.0,
            600.0,
            shaper,
        );

        assert!(!buffer.ptr.is_null());

        let bytes = unsafe { std::slice::from_raw_parts(buffer.ptr, buffer.len) };
        let value: Value = serde_json::from_slice(bytes).unwrap();
        assert_eq!(value["status"], "ok");
        assert_eq!(
            value["layout"]["chunks"][0]["items"][0]["TextRun"]["text"],
            "ab"
        );
        assert_eq!(
            value["layout"]["chunks"][0]["items"][1]["TextRun"]["text"],
            "cd"
        );

        unsafe {
            kumi_ffi_buffer_free(buffer);
        }
    }

    #[test]
    fn ffi_shaper_reuses_glyph_metrics_buffer_between_shape_calls() {
        unsafe extern "C" fn shape_one_glyph_per_char(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let shaper = FfiShaper::new(KumiHostShaper {
            shape_run: Some(shape_one_glyph_per_char),
            user_data: std::ptr::null_mut(),
        });
        let style = ResolvedStyle::default();

        shaper
            .shape("abcd", SourceRange::new(0, 4), &style)
            .unwrap();
        let first_buffer = {
            let buffer = shaper.glyph_metrics.borrow();
            assert!(buffer.capacity() >= 8);
            buffer.as_ptr() as usize
        };

        shaper.shape("xy", SourceRange::new(4, 6), &style).unwrap();
        let second_buffer = {
            let buffer = shaper.glyph_metrics.borrow();
            assert!(buffer.capacity() >= 8);
            buffer.as_ptr() as usize
        };

        assert_eq!(first_buffer, second_buffer);
    }

    #[test]
    fn ffi_shaper_retries_when_host_reports_required_glyph_capacity() {
        unsafe extern "C" fn shape_reports_required_capacity(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            user_data: *mut std::ffi::c_void,
        ) -> usize {
            let calls = unsafe { &mut *(user_data.cast::<usize>()) };
            *calls += 1;
            let required = request.char_count + 2;
            if glyphs_capacity < required {
                return required;
            }

            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(required).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 5.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index.min(request.char_count.saturating_sub(1)) as u32,
                    ..Default::default()
                };
            }
            required
        }

        let mut calls = 0usize;
        let shaper = FfiShaper::new(KumiHostShaper {
            shape_run: Some(shape_reports_required_capacity),
            user_data: (&mut calls as *mut usize).cast(),
        });

        let run = shaper
            .shape("a", SourceRange::new(10, 11), &ResolvedStyle::default())
            .unwrap();

        assert_eq!(calls, 2);
        assert_eq!(run.glyphs.len(), 3);
        assert_eq!(run.total_advance(), 15.0);
        assert_eq!(run.glyphs[2].cluster, 10);
    }

    #[test]
    fn ffi_layout_text_runs_returns_pod_records() {
        unsafe extern "C" fn shape_seven_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let font_family = unsafe {
                std::slice::from_raw_parts(request.font_family_ptr, request.font_family_len)
            };
            assert_eq!(font_family, b"system");
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(4).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 7.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            4
        }

        let content = "abcd";
        let shaper = KumiHostShaper {
            shape_run: Some(shape_seven_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_text_runs_with_shaper(
            0,
            content.as_ptr(),
            content.len(),
            22.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 2);
        assert!(!layout.runs.is_null());
        assert!(!layout.text_ptr.is_null());
        assert!(!layout.font_family_ptr.is_null());
        assert_eq!(layout.text_len, content.len());

        let runs = unsafe { std::slice::from_raw_parts(layout.runs, layout.len) };
        let text = unsafe { std::slice::from_raw_parts(layout.text_ptr, layout.text_len) };
        let font_families =
            unsafe { std::slice::from_raw_parts(layout.font_family_ptr, layout.font_family_len) };
        assert_eq!(text, content.as_bytes());
        assert_eq!(font_families, b"systemsystem");
        assert_eq!(runs[0].section_id, 0);
        assert_eq!(runs[0].source_start, 0);
        assert_eq!(runs[0].source_end, 3);
        assert_eq!(runs[0].text_offset, 0);
        assert_eq!(runs[0].text_len, 3);
        assert_eq!(runs[0].font_family_offset, 0);
        assert_eq!(runs[0].font_family_len, "system".len());
        assert_eq!(runs[0].x, 0.0);
        assert_eq!(runs[0].y, 0.0);
        assert_eq!(runs[0].width, 21.0);
        assert_eq!(runs[0].height, 24.0);
        assert_eq!(runs[0].baseline, 12.8);
        assert_eq!(runs[0].font_size, 16.0);
        assert_eq!(runs[0].font_weight, 400);
        assert_eq!(runs[0].line_height, 24.0);
        assert_eq!(runs[0].writing_mode, 0);
        assert_eq!(runs[1].source_start, 3);
        assert_eq!(runs[1].source_end, 4);
        assert_eq!(runs[1].text_offset, 3);
        assert_eq!(runs[1].text_len, 1);
        assert_eq!(runs[1].font_family_offset, "system".len());
        assert_eq!(runs[1].font_family_len, "system".len());
        assert_eq!(runs[1].y, 24.0);

        unsafe {
            kumi_text_run_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_text_runs_returns_normalized_text_buffer() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>A &amp; B</p></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_text_runs_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            320.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 1);
        assert!(!layout.text_ptr.is_null());

        let runs = unsafe { std::slice::from_raw_parts(layout.runs, layout.len) };
        let text = unsafe { std::slice::from_raw_parts(layout.text_ptr, layout.text_len) };
        assert_eq!(std::str::from_utf8(text).unwrap(), "A & B");
        assert_eq!(runs[0].text_offset, 0);
        assert_eq!(runs[0].text_len, "A & B".len());

        unsafe {
            kumi_text_run_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_chunks_returns_chunk_bounds() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = "abcd";
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout =
            kumi_layout_chunks_with_shaper(0, content.as_ptr(), content.len(), 25.0, 600.0, shaper);

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 1);
        assert!(!layout.records.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].chunk_id, 0);
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].source_start, 0);
        assert_eq!(records[0].source_end, 4);
        assert_eq!(records[0].x, 0.0);
        assert_eq!(records[0].y, 0.0);
        assert_eq!(records[0].width, 25.0);
        assert_eq!(records[0].height, 48.0);

        unsafe {
            kumi_chunk_layout_free(layout);
        }
    }

    #[test]
    fn ffi_visible_chunks_filters_chunk_records_without_layout() {
        let chunks = [
            KumiChunkRecord {
                chunk_id: 0,
                section_id: 1,
                source_start: 0,
                source_end: 1,
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 100.0,
            },
            KumiChunkRecord {
                chunk_id: 1,
                section_id: 1,
                source_start: 1,
                source_end: 2,
                x: 0.0,
                y: 100.0,
                width: 320.0,
                height: 100.0,
            },
            KumiChunkRecord {
                chunk_id: 2,
                section_id: 1,
                source_start: 2,
                source_end: 3,
                x: 0.0,
                y: 200.0,
                width: 320.0,
                height: 100.0,
            },
            KumiChunkRecord {
                chunk_id: 3,
                section_id: 1,
                source_start: 3,
                source_end: 4,
                x: 0.0,
                y: 300.0,
                width: 320.0,
                height: 100.0,
            },
        ];

        let layout = unsafe {
            kumi_visible_chunks_from_records(
                chunks.as_ptr(),
                chunks.len(),
                0.0,
                150.0,
                320.0,
                120.0,
            )
        };

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 2);
        assert!(!layout.records.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].chunk_id, 1);
        assert_eq!(records[0].section_id, 1);
        assert_eq!(records[0].source_start, 1);
        assert_eq!(records[0].source_end, 2);
        assert_eq!(records[0].x, 0.0);
        assert_eq!(records[0].y, 100.0);
        assert_eq!(records[0].width, 320.0);
        assert_eq!(records[0].height, 100.0);
        assert_eq!(records[1].chunk_id, 2);

        unsafe {
            kumi_visible_chunk_layout_free(layout);
        }
    }

    #[test]
    fn ffi_visible_chunks_returns_records_in_deterministic_draw_order() {
        let chunks = [
            KumiChunkRecord {
                chunk_id: 2,
                section_id: 2,
                source_start: 2,
                source_end: 3,
                x: 0.0,
                y: 100.0,
                width: 320.0,
                height: 100.0,
            },
            KumiChunkRecord {
                chunk_id: 1,
                section_id: 1,
                source_start: 1,
                source_end: 2,
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 100.0,
            },
            KumiChunkRecord {
                chunk_id: 0,
                section_id: 2,
                source_start: 0,
                source_end: 1,
                x: 0.0,
                y: 0.0,
                width: 320.0,
                height: 100.0,
            },
        ];

        let layout = unsafe {
            kumi_visible_chunks_from_records(chunks.as_ptr(), chunks.len(), 0.0, 0.0, 320.0, 250.0)
        };

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 3);

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(
            records
                .iter()
                .map(|record| (record.section_id, record.chunk_id))
                .collect::<Vec<_>>(),
            vec![(1, 1), (2, 0), (2, 2)]
        );

        unsafe {
            kumi_visible_chunk_layout_free(layout);
        }
    }

    #[test]
    fn ffi_visible_chunks_return_source_chunk_indices() {
        let chunks = [
            chunk_record_with_y(2, 2, 100.0),
            chunk_record_with_y(1, 1, 0.0),
            chunk_record_with_y(2, 0, 0.0),
        ];

        let layout = unsafe {
            kumi_visible_chunks_from_records(chunks.as_ptr(), chunks.len(), 0.0, 0.0, 320.0, 250.0)
        };

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 3);

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(
            records
                .iter()
                .map(|record| (record.section_id, record.chunk_id, record.chunk_index))
                .collect::<Vec<_>>(),
            vec![(1, 1, 1), (2, 0, 2), (2, 2, 0)]
        );

        unsafe {
            kumi_visible_chunk_layout_free(layout);
        }
    }

    #[test]
    fn ffi_visible_chunks_writes_records_into_caller_buffer() {
        let chunks = [
            chunk_record_with_y(2, 2, 100.0),
            chunk_record_with_y(1, 1, 0.0),
            chunk_record_with_y(2, 0, 0.0),
        ];
        let mut output = [KumiVisibleChunkRecord::default(); 3];
        let mut output_len = 0usize;

        let error_code = unsafe {
            kumi_visible_chunks_write_records(
                chunks.as_ptr(),
                chunks.len(),
                0.0,
                0.0,
                320.0,
                250.0,
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
            )
        };

        assert_eq!(error_code, 0);
        assert_eq!(output_len, 3);
        assert_eq!(
            output[..output_len]
                .iter()
                .map(|record| (record.section_id, record.chunk_id))
                .collect::<Vec<_>>(),
            vec![(1, 1), (2, 0), (2, 2)]
        );
    }

    #[test]
    fn ffi_visible_chunks_reports_required_buffer_capacity() {
        let chunks = [
            chunk_record_with_y(2, 2, 100.0),
            chunk_record_with_y(1, 1, 0.0),
            chunk_record_with_y(2, 0, 0.0),
        ];
        let mut output = [KumiVisibleChunkRecord::default(); 2];
        let mut output_len = 0usize;

        let error_code = unsafe {
            kumi_visible_chunks_write_records(
                chunks.as_ptr(),
                chunks.len(),
                0.0,
                0.0,
                320.0,
                250.0,
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
            )
        };

        assert_eq!(error_code, KUMI_FFI_ERROR_BUFFER_TOO_SMALL);
        assert_eq!(output_len, 3);
    }

    #[test]
    fn ffi_visible_chunks_rejects_null_chunk_pointer_with_nonzero_len() {
        let layout = unsafe {
            kumi_visible_chunks_from_records(std::ptr::null(), 1, 0.0, 0.0, 320.0, 120.0)
        };

        assert_eq!(layout.error_code, 1);
        assert_eq!(layout.len, 0);
        assert!(layout.records.is_null());
    }

    #[test]
    fn ffi_schedule_chunks_prioritizes_current_near_ahead_and_adjacent_sections() {
        let chunks = [
            chunk_record(1, 0),
            chunk_record(1, 1),
            chunk_record(1, 2),
            chunk_record(1, 3),
            chunk_record(2, 0),
        ];

        let layout =
            unsafe { kumi_schedule_chunks_from_records(chunks.as_ptr(), chunks.len(), 1, 2, 1, 0) };

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 5);
        assert!(!layout.records.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(
            (
                records[0].section_id,
                records[0].chunk_id,
                records[0].priority
            ),
            (1, 2, 1)
        );
        assert_eq!(
            (
                records[1].section_id,
                records[1].chunk_id,
                records[1].priority
            ),
            (1, 1, 1)
        );
        assert_eq!(
            (
                records[2].section_id,
                records[2].chunk_id,
                records[2].priority
            ),
            (1, 3, 1)
        );
        assert_eq!(
            (
                records[3].section_id,
                records[3].chunk_id,
                records[3].priority
            ),
            (1, 0, 3)
        );
        assert_eq!(
            (
                records[4].section_id,
                records[4].chunk_id,
                records[4].priority
            ),
            (2, 0, 4)
        );

        unsafe {
            kumi_layout_task_layout_free(layout);
        }
    }

    #[test]
    fn ffi_schedule_chunks_writes_tasks_into_caller_buffer() {
        let chunks = [
            chunk_record(1, 0),
            chunk_record(1, 1),
            chunk_record(1, 2),
            chunk_record(1, 3),
            chunk_record(2, 0),
        ];
        let mut output = [KumiLayoutTaskRecord::default(); 5];
        let mut output_len = 0usize;

        let error_code = unsafe {
            kumi_schedule_chunks_write_records(
                chunks.as_ptr(),
                chunks.len(),
                1,
                2,
                1,
                0,
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
            )
        };

        assert_eq!(error_code, 0);
        assert_eq!(output_len, 5);
        assert_eq!(
            output[..output_len]
                .iter()
                .map(|record| (record.section_id, record.chunk_id, record.priority))
                .collect::<Vec<_>>(),
            vec![(1, 2, 1), (1, 1, 1), (1, 3, 1), (1, 0, 3), (2, 0, 4)]
        );
    }

    #[test]
    fn ffi_schedule_chunks_reports_required_task_capacity() {
        let chunks = [chunk_record(1, 0), chunk_record(1, 1), chunk_record(1, 2)];
        let mut output = [KumiLayoutTaskRecord::default(); 2];
        let mut output_len = 0usize;

        let error_code = unsafe {
            kumi_schedule_chunks_write_records(
                chunks.as_ptr(),
                chunks.len(),
                1,
                1,
                1,
                0,
                output.as_mut_ptr(),
                output.len(),
                &mut output_len,
            )
        };

        assert_eq!(error_code, KUMI_FFI_ERROR_BUFFER_TOO_SMALL);
        assert_eq!(output_len, 3);
    }

    #[test]
    fn ffi_schedule_chunks_uses_backward_scroll_direction() {
        let chunks = [
            chunk_record(1, 0),
            chunk_record(1, 1),
            chunk_record(1, 2),
            chunk_record(1, 3),
        ];

        let layout =
            unsafe { kumi_schedule_chunks_from_records(chunks.as_ptr(), chunks.len(), 1, 2, 0, 1) };

        assert_eq!(layout.error_code, 0);
        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!((records[0].chunk_id, records[0].priority), (2, 1));
        assert_eq!((records[1].chunk_id, records[1].priority), (1, 2));
        assert_eq!((records[2].chunk_id, records[2].priority), (0, 2));
        assert_eq!((records[3].chunk_id, records[3].priority), (3, 3));

        unsafe {
            kumi_layout_task_layout_free(layout);
        }
    }

    #[test]
    fn ffi_schedule_chunks_rejects_invalid_scroll_direction() {
        let chunks = [chunk_record(1, 0)];

        let layout =
            unsafe { kumi_schedule_chunks_from_records(chunks.as_ptr(), chunks.len(), 1, 0, 0, 9) };

        assert_eq!(layout.error_code, 1);
        assert_eq!(layout.len, 0);
        assert!(layout.records.is_null());
    }

    #[test]
    fn ffi_layout_images_returns_pod_records() {
        unsafe extern "C" fn shape_seven_px_advances(
            _request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(1).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 7.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            1
        }

        let content = r#"<html><body><img src="cover.png" width="640" height="320" alt="cover"/></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_seven_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_images_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            320.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 1);
        assert!(!layout.images.is_null());

        let images = unsafe { std::slice::from_raw_parts(layout.images, layout.len) };
        assert_eq!(images[0].section_id, 0);
        assert_eq!(images[0].asset_id, 0);
        assert_eq!(images[0].x, 0.0);
        assert_eq!(images[0].y, 0.0);
        assert_eq!(images[0].width, 320.0);
        assert_eq!(images[0].height, 160.0);
        assert_eq!(images[0].intrinsic_width, 640.0);
        assert_eq!(images[0].intrinsic_height, 320.0);

        unsafe {
            kumi_image_layout_free(layout);
        }
    }

    #[test]
    fn native_ruby_uses_host_advances_after_punctuation() {
        let content = "<html><body><p>朝、<ruby>澪<rt>みお</rt></ruby></p></body></html>";
        let layout = kumi_layout_ruby_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            action_test_shaper(),
        );
        assert_eq!(layout.len, 1);
        let ruby = unsafe { &*layout.records };
        assert_eq!(ruby.base_x, 20.0);
        assert_eq!(ruby.ruby_x, ruby.base_x);
        unsafe { kumi_ruby_layout_free(layout) };
    }

    #[test]
    fn ffi_layout_ruby_returns_pod_records() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p><ruby>漢<rt>かん</rt></ruby></p></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout =
            kumi_layout_ruby_with_shaper(2, content.as_ptr(), content.len(), 200.0, 600.0, shaper);

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 1);
        assert!(!layout.records.is_null());
        assert!(!layout.text_ptr.is_null());
        assert!(!layout.font_family_ptr.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].source_start, 15);
        assert_eq!(records[0].base_x, 0.0);
        assert_eq!(records[0].base_y, 8.0);
        assert_eq!(records[0].base_width, 10.0);
        assert_eq!(records[0].base_height, 16.0);
        assert_eq!(records[0].ruby_x, 0.0);
        assert!(records[0].ruby_y < records[0].base_y);
        assert_eq!(records[0].ruby_width, 10.0);
        assert_eq!(records[0].ruby_height, 7.0);
        assert_eq!(records[0].font_weight, 400);
        assert_eq!(records[0].font_family_offset, 0);
        assert_eq!(records[0].font_family_len, "system".len());

        let text_start = records[0].text_offset;
        let text_end = text_start + records[0].text_len;
        let text_bytes = unsafe {
            std::slice::from_raw_parts(layout.text_ptr.add(text_start), text_end - text_start)
        };
        assert_eq!(std::str::from_utf8(text_bytes).unwrap(), "かん");

        let font_family_bytes =
            unsafe { std::slice::from_raw_parts(layout.font_family_ptr, layout.font_family_len) };
        assert_eq!(std::str::from_utf8(font_family_bytes).unwrap(), "system");

        unsafe {
            kumi_ruby_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_visuals_returns_decoration_and_rule_records() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>A <em>bold</em></p><hr/></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_visuals_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 2);
        assert!(!layout.records.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].kind, 1);
        assert_eq!(records[0].source_start, 17);
        assert_eq!(records[0].source_end, 30);
        assert_eq!(records[0].x, 20.0);
        assert_eq!(records[0].y, 0.0);
        assert_eq!(records[0].width, 40.0);
        assert_eq!(records[0].height, 4.0);
        assert_eq!(records[1].kind, 2);
        assert_eq!(records[1].source_start, 34);
        assert_eq!(records[1].source_end, 39);
        assert_eq!(records[1].x, 0.0);
        assert_eq!(records[1].y, 40.0);
        assert_eq!(records[1].width, 200.0);
        assert_eq!(records[1].height, 1.0);

        unsafe {
            kumi_visual_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_inline_atoms_returns_pod_records() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r##"<html><body><p>H<span data-kumi-tcy="true">12</span><a data-kumi-noteref="n1">*</a></p><ul><li>item</li></ul></body></html>"##;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_inline_atoms_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 3);
        assert!(!layout.records.is_null());
        assert!(!layout.text_ptr.is_null());
        assert!(!layout.font_family_ptr.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].kind, 1);
        assert_eq!(records[0].source_start, 16);
        assert_eq!(records[0].source_end, 52);
        assert_eq!(records[0].x, 10.0);
        assert_eq!(records[0].y, 0.0);
        assert_eq!(records[0].width, 20.0);
        assert_eq!(records[0].height, 24.0);
        assert_eq!(records[0].font_weight, 400);
        assert_eq!(records[0].font_family_offset, 0);
        assert_eq!(records[0].font_family_len, "system".len());
        assert_eq!(records[1].kind, 2);
        assert_eq!(records[1].source_start, 52);
        assert_eq!(records[1].source_end, 83);
        assert_eq!(records[1].x, 30.0);
        assert_eq!(records[1].font_family_offset, "system".len());
        assert_eq!(records[1].font_family_len, "system".len());
        assert_eq!(records[2].kind, 3);
        assert_eq!(records[2].source_start, 91);
        assert_eq!(records[2].source_end, 104);
        assert_eq!(records[2].x, 0.0);
        assert_eq!(records[2].y, 24.0);
        assert_eq!(records[2].font_family_offset, "systemsystem".len());
        assert_eq!(records[2].font_family_len, "system".len());

        let text = unsafe { std::slice::from_raw_parts(layout.text_ptr, layout.text_len) };
        assert_eq!(std::str::from_utf8(text).unwrap(), "12*-");
        let font_families =
            unsafe { std::slice::from_raw_parts(layout.font_family_ptr, layout.font_family_len) };
        assert_eq!(
            std::str::from_utf8(font_families).unwrap(),
            "systemsystemsystem"
        );

        unsafe {
            kumi_inline_atom_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_selection_fragments_returns_pod_records() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = "abcdef";
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_selection_fragments_with_shaper(
            0,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            2,
            4,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 1);
        assert!(!layout.fragments.is_null());

        let fragments = unsafe { std::slice::from_raw_parts(layout.fragments, layout.len) };
        assert_eq!(fragments[0].source_start, 2);
        assert_eq!(fragments[0].source_end, 4);
        assert_eq!(fragments[0].x, 20.0);
        assert_eq!(fragments[0].y, 0.0);
        assert_eq!(fragments[0].width, 20.0);
        assert_eq!(fragments[0].height, 24.0);

        unsafe {
            kumi_selection_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_accessibility_returns_pod_records_and_labels() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>abcd</p><img src="cover.png" width="640" height="320" alt="cover"/></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_accessibility_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            320.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 2);
        assert!(!layout.records.is_null());
        assert!(!layout.label_ptr.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].role, 1);
        assert_eq!(records[0].source_start, 15);
        assert_eq!(records[0].source_end, 19);
        assert_eq!(records[0].x, 0.0);
        assert_eq!(records[0].y, 0.0);
        assert_eq!(records[0].width, 40.0);
        assert_eq!(records[0].height, 24.0);
        assert_eq!(records[0].label_len, 4);
        assert_eq!(records[1].role, 3);
        assert_eq!(records[1].x, 0.0);
        assert_eq!(records[1].y, 24.0);
        assert_eq!(records[1].width, 320.0);
        assert_eq!(records[1].height, 160.0);

        let text_label = unsafe {
            std::slice::from_raw_parts(
                layout.label_ptr.add(records[0].label_offset),
                records[0].label_len,
            )
        };
        assert_eq!(std::str::from_utf8(text_label).unwrap(), "abcd");

        let image_label = unsafe {
            std::slice::from_raw_parts(
                layout.label_ptr.add(records[1].label_offset),
                records[1].label_len,
            )
        };
        assert_eq!(std::str::from_utf8(image_label).unwrap(), "cover");

        unsafe {
            kumi_accessibility_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_hit_regions_returns_pod_records() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>A<a href="https://example.com">link</a></p></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_hit_regions_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            200.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.len, 2);
        assert!(!layout.records.is_null());

        let records = unsafe { std::slice::from_raw_parts(layout.records, layout.len) };
        assert_eq!(records[0].section_id, 0);
        assert_eq!(records[0].kind, 1);
        assert_eq!(records[0].x, 0.0);
        assert_eq!(records[0].width, 10.0);
        assert_eq!(records[1].kind, 2);
        assert_eq!(records[1].x, 10.0);
        assert_eq!(records[1].width, 40.0);

        unsafe {
            kumi_hit_region_layout_free(layout);
        }
    }

    #[test]
    fn ffi_layout_native_returns_all_record_groups_from_one_layout() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            user_data: *mut std::ffi::c_void,
        ) -> usize {
            let calls = unsafe { &mut *(user_data as *mut usize) };
            *calls += 1;
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>A<a href="https://example.com">link</a></p><img src="cover.png" width="640" height="320" alt="cover"/></body></html>"#;
        let mut shape_calls = 0usize;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: (&mut shape_calls as *mut usize).cast(),
        };
        let layout = kumi_layout_native_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            320.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.document_version, 1);
        assert_eq!(layout.viewport_width, 320.0);
        assert_eq!(layout.viewport_height, 600.0);
        assert_eq!(shape_calls, 1);
        assert_eq!(layout.chunks.len, 1);
        assert_eq!(layout.chunk_payloads.len, 1);
        assert_eq!(layout.text_runs.len, 1);
        assert_eq!(layout.images.len, 1);
        assert_eq!(layout.ruby.len, 0);
        assert_eq!(layout.visuals.len, 0);
        assert_eq!(layout.inline_atoms.len, 0);
        assert_eq!(layout.accessibility.len, 3);
        assert_eq!(layout.hit_regions.len, 3);
        assert!(!layout.text_runs.runs.is_null());
        assert!(!layout.chunks.records.is_null());
        assert!(!layout.chunk_payloads.records.is_null());
        assert!(!layout.images.images.is_null());
        assert!(!layout.accessibility.records.is_null());
        assert!(!layout.hit_regions.records.is_null());

        let payloads = unsafe {
            std::slice::from_raw_parts(layout.chunk_payloads.records, layout.chunk_payloads.len)
        };
        assert_eq!(payloads[0].section_id, 0);
        assert_eq!(payloads[0].chunk_id, 0);
        assert_eq!(payloads[0].text_run_offset, 0);
        assert_eq!(payloads[0].text_run_len, 1);
        assert_eq!(payloads[0].image_offset, 0);
        assert_eq!(payloads[0].image_len, 1);
        assert_eq!(payloads[0].accessibility_offset, 0);
        assert_eq!(payloads[0].accessibility_len, 3);
        assert_eq!(payloads[0].hit_region_offset, 0);
        assert_eq!(payloads[0].hit_region_len, 3);

        unsafe {
            kumi_native_layout_free(layout);
        }
    }

    #[test]
    fn ffi_native_visible_payload_smoke_walks_records_without_scanning() {
        unsafe extern "C" fn shape_ten_px_advances(
            request: KumiShapeRunRequest,
            glyphs_ptr: *mut KumiGlyphMetrics,
            glyphs_capacity: usize,
            _user_data: *mut std::ffi::c_void,
        ) -> usize {
            let glyphs = unsafe { std::slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };
            for (index, glyph) in glyphs.iter_mut().take(request.char_count).enumerate() {
                *glyph = KumiGlyphMetrics {
                    id: index as u32 + 1,
                    advance: 10.0,
                    x_offset: 0.0,
                    y_offset: 0.0,
                    cluster: index as u32,
                    ..Default::default()
                };
            }
            request.char_count
        }

        let content = r#"<html><body><p>p0</p><p>p1</p><p>p2</p><p>p3</p><p>p4</p><p>p5</p><p>p6</p><p>p7</p><p>p8</p></body></html>"#;
        let shaper = KumiHostShaper {
            shape_run: Some(shape_ten_px_advances),
            user_data: std::ptr::null_mut(),
        };
        let layout = kumi_layout_native_with_shaper(
            2,
            content.as_ptr(),
            content.len(),
            320.0,
            600.0,
            shaper,
        );

        assert_eq!(layout.error_code, 0);
        assert_eq!(layout.chunks.len, 2);
        assert_eq!(layout.chunk_payloads.len, layout.chunks.len);
        assert_eq!(layout.text_runs.len, 9);

        let mut visible = [KumiVisibleChunkRecord::default(); 1];
        let mut visible_len = 0usize;
        let error_code = unsafe {
            kumi_visible_chunks_write_records(
                layout.chunks.records,
                layout.chunks.len,
                0.0,
                192.0,
                320.0,
                24.0,
                visible.as_mut_ptr(),
                visible.len(),
                &mut visible_len,
            )
        };

        assert_eq!(error_code, 0);
        assert_eq!(visible_len, 1);
        assert_eq!(visible[0].chunk_id, 1);
        assert_eq!(visible[0].chunk_index, 1);

        let payloads = unsafe {
            std::slice::from_raw_parts(layout.chunk_payloads.records, layout.chunk_payloads.len)
        };
        let text_runs =
            unsafe { std::slice::from_raw_parts(layout.text_runs.runs, layout.text_runs.len) };
        let text = unsafe {
            std::slice::from_raw_parts(layout.text_runs.text_ptr, layout.text_runs.text_len)
        };

        let payload = payloads[visible[0].chunk_index];
        assert_eq!(payload.section_id, visible[0].section_id);
        assert_eq!(payload.chunk_id, visible[0].chunk_id);
        assert_eq!(payload.text_run_offset, 8);
        assert_eq!(payload.text_run_len, 1);

        let run = text_runs[payload.text_run_offset];
        let run_text = &text[run.text_offset..run.text_offset + run.text_len];
        assert_eq!(std::str::from_utf8(run_text).unwrap(), "p8");

        unsafe {
            kumi_native_layout_free(layout);
        }
    }

    #[test]
    fn ffi_c_header_declares_public_abi() {
        let header = include_str!("../include/kumi_ffi.h");

        assert!(header.contains("typedef struct KumiFfiBuffer"));
        assert!(header.contains("#define KUMI_FFI_ABI_VERSION 12"));
        assert!(header.contains("typedef struct KumiShapeRunRequest"));
        assert!(header.contains("typedef struct KumiGlyphMetrics"));
        assert!(header.contains("typedef struct KumiTextRunRecord"));
        assert!(header.contains("typedef struct KumiTextRunLayout"));
        assert!(header.contains("uint16_t font_weight;"));
        assert!(header.contains("const uint8_t *font_family_ptr;"));
        assert!(header.contains("size_t font_family_offset;"));
        assert!(header.contains("uint8_t *font_family_ptr;"));
        assert!(header.contains("size_t text_offset;"));
        assert!(header.contains("uint8_t *text_ptr;"));
        assert!(header.contains("typedef struct KumiChunkRecord"));
        assert!(header.contains("uint32_t section_id;"));
        assert!(header.matches("uint32_t section_id;").count() >= 10);
        assert!(header.contains("uint32_t source_start;"));
        assert!(header.contains("uint32_t source_end;"));
        assert!(header.contains("typedef struct KumiChunkLayout"));
        assert!(header.contains("typedef struct KumiChunkPayloadRecord"));
        assert!(header.contains("typedef struct KumiChunkPayloadLayout"));
        assert!(header.contains("typedef struct KumiVisibleChunkRecord"));
        assert!(header.contains("size_t chunk_index;"));
        assert!(header.contains("typedef struct KumiVisibleChunkLayout"));
        assert!(header.contains("typedef struct KumiLayoutTaskRecord"));
        assert!(header.contains("typedef struct KumiLayoutTaskLayout"));
        assert!(header.contains("typedef struct KumiImageRecord"));
        assert!(header.contains("typedef struct KumiImageLayout"));
        assert!(header.contains("typedef struct KumiRubyRecord"));
        assert!(header.contains("typedef struct KumiRubyLayout"));
        assert!(header.contains("typedef struct KumiVisualRecord"));
        assert!(header.contains("typedef struct KumiVisualLayout"));
        assert!(header.contains("typedef struct KumiInlineAtomRecord"));
        assert!(header.contains("typedef struct KumiInlineAtomLayout"));
        assert!(header.contains("typedef struct KumiSelectionFragment"));
        assert!(header.contains("typedef struct KumiSelectionLayout"));
        assert!(header.contains("typedef struct KumiAccessibilityRecord"));
        assert!(header.contains("typedef struct KumiAccessibilityLayout"));
        assert!(header.contains("typedef struct KumiHitRegionRecord"));
        assert!(header.contains("typedef struct KumiHitRegionLayout"));
        assert!(header.contains("typedef struct KumiNativeLayout"));
        assert!(header.contains("uint64_t document_version;"));
        assert!(header.contains("float viewport_width;"));
        assert!(header.contains("float viewport_height;"));
        assert!(header.contains("typedef size_t (*KumiShapeRunFn)"));
        assert!(header.contains("typedef struct KumiHostShaper"));
        assert!(header.contains("kumi_layout_source_json("));
        assert!(header.contains("kumi_ffi_abi_version("));
        assert!(header.contains("kumi_layout_source_json_with_shaper("));
        assert!(header.contains("kumi_layout_chunks_with_shaper("));
        assert!(header.contains("kumi_visible_chunks_from_records("));
        assert!(header.contains("kumi_visible_chunks_write_records("));
        assert!(header.contains("kumi_schedule_chunks_from_records("));
        assert!(header.contains("kumi_schedule_chunks_write_records("));
        assert!(header.contains("kumi_layout_text_runs_with_shaper("));
        assert!(header.contains("kumi_layout_images_with_shaper("));
        assert!(header.contains("kumi_layout_ruby_with_shaper("));
        assert!(header.contains("kumi_layout_visuals_with_shaper("));
        assert!(header.contains("kumi_layout_inline_atoms_with_shaper("));
        assert!(header.contains("kumi_layout_selection_fragments_with_shaper("));
        assert!(header.contains("kumi_layout_accessibility_with_shaper("));
        assert!(header.contains("kumi_layout_hit_regions_with_shaper("));
        assert!(header.contains("kumi_layout_native_with_shaper("));
        assert!(header.contains("kumi_ffi_buffer_free("));
        assert!(header.contains("kumi_chunk_layout_free("));
        assert!(header.contains("kumi_chunk_payload_layout_free("));
        assert!(header.contains("kumi_visible_chunk_layout_free("));
        assert!(header.contains("kumi_layout_task_layout_free("));
        assert!(header.contains("kumi_text_run_layout_free("));
        assert!(header.contains("kumi_image_layout_free("));
        assert!(header.contains("kumi_ruby_layout_free("));
        assert!(header.contains("kumi_visual_layout_free("));
        assert!(header.contains("kumi_inline_atom_layout_free("));
        assert!(header.contains("kumi_selection_layout_free("));
        assert!(header.contains("kumi_accessibility_layout_free("));
        assert!(header.contains("kumi_hit_region_layout_free("));
        assert!(header.contains("kumi_native_layout_free("));
        assert!(header.contains("typedef struct KumiBookIndex KumiBookIndex;"));
        assert!(header.contains("typedef struct KumiPageRecord"));
        assert!(header.contains("typedef struct KumiPageLayout"));
        assert!(header.contains("typedef struct KumiBookPage"));
        assert!(header.contains("typedef struct KumiBookSpread"));
        assert!(header.contains("kumi_layout_pages_with_shaper("));
        assert!(header.contains("kumi_page_layout_free("));
        assert!(header.contains("kumi_book_new("));
        assert!(header.contains("kumi_book_free("));
        assert!(header.contains("kumi_book_set_chapter("));
        assert!(header.contains("kumi_book_page_count("));
        assert!(header.contains("kumi_book_page("));
        assert!(header.contains("kumi_book_page_at("));
        assert!(header.contains("kumi_book_spread("));
        assert!(header.contains("typedef struct KumiEpub KumiEpub;"));
        assert!(header.contains("kumi_epub_open_path("));
        assert!(header.contains("kumi_epub_open_bytes("));
        assert!(header.contains("kumi_epub_free("));
        assert!(header.contains("kumi_epub_package("));
        assert!(header.contains("kumi_epub_chapter("));
        assert!(header.contains("kumi_epub_resource("));
        assert!(header.contains("#define KUMI_FFI_ERROR_EPUB_NOT_FOUND 12"));
    }

    #[test]
    fn ffi_c_header_declares_public_abi_constants() {
        let header = include_str!("../include/kumi_ffi.h");

        assert!(header.contains("#define KUMI_FFI_OK 0"));
        assert!(header.contains("#define KUMI_FFI_ERROR_INVALID_ARGUMENT 1"));
        assert!(header.contains("#define KUMI_FFI_ERROR_INVALID_UTF8 2"));
        assert!(header.contains("#define KUMI_FFI_ERROR_PANIC 3"));
        assert!(header.contains("#define KUMI_FFI_ERROR_LAYOUT 4"));
        assert!(header.contains("#define KUMI_FFI_ERROR_BUFFER_TOO_SMALL 5"));
        assert!(header.contains("#define KUMI_FFI_ERROR_OVERFLOW 6"));
        assert!(header.contains("#define KUMI_ACTION_NONE 0"));
        assert!(header.contains("#define KUMI_ACTION_LINK 1"));
        assert!(header.contains("#define KUMI_ACTION_NOTE 2"));
        assert!(header.contains("#define KUMI_SOURCE_FORMAT_PLAIN_TEXT 0"));
        assert!(header.contains("#define KUMI_SOURCE_FORMAT_MARKDOWN 1"));
        assert!(header.contains("#define KUMI_SOURCE_FORMAT_XHTML 2"));
        assert!(header.contains("#define KUMI_WRITING_MODE_HORIZONTAL_TB 0"));
        assert!(header.contains("#define KUMI_WRITING_MODE_VERTICAL_RL 1"));
        assert!(header.contains("#define KUMI_SCROLL_DIRECTION_FORWARD 0"));
        assert!(header.contains("#define KUMI_SCROLL_DIRECTION_BACKWARD 1"));
        assert!(header.contains("#define KUMI_VISUAL_KIND_EMPHASIS_MARK 1"));
        assert!(header.contains("#define KUMI_VISUAL_KIND_RULE 2"));
        assert!(header.contains("#define KUMI_VISUAL_KIND_UNDERLINE 3"));
        assert!(header.contains("#define KUMI_INLINE_ATOM_TATE_CHU_YOKO 1"));
        assert!(header.contains("#define KUMI_INLINE_ATOM_NOTE_REF 2"));
        assert!(header.contains("#define KUMI_INLINE_ATOM_LIST_MARKER 3"));
        assert!(header.contains("#define KUMI_ACCESSIBILITY_ROLE_TEXT 1"));
        assert!(header.contains("#define KUMI_ACCESSIBILITY_ROLE_LINK 2"));
        assert!(header.contains("#define KUMI_ACCESSIBILITY_ROLE_IMAGE 3"));
        assert!(header.contains("#define KUMI_ACCESSIBILITY_ROLE_NOTE 4"));
        assert!(header.contains("#define KUMI_HIT_KIND_TEXT 1"));
        assert!(header.contains("#define KUMI_HIT_KIND_LINK 2"));
        assert!(header.contains("#define KUMI_HIT_KIND_NOTE 3"));
        assert!(header.contains("#define KUMI_HIT_KIND_IMAGE 4"));
    }

    fn chunk_record(section_id: u32, chunk_id: u32) -> KumiChunkRecord {
        KumiChunkRecord {
            chunk_id,
            section_id,
            source_start: chunk_id,
            source_end: chunk_id + 1,
            x: 0.0,
            y: chunk_id as f32 * 100.0,
            width: 320.0,
            height: 100.0,
        }
    }

    fn chunk_record_with_y(section_id: u32, chunk_id: u32, y: f32) -> KumiChunkRecord {
        KumiChunkRecord {
            y,
            ..chunk_record(section_id, chunk_id)
        }
    }
}

#[cfg(test)]
#[test]
fn action_buffer_size_depends_on_semantic_actions() {
    tests::assert_action_buffer_size_depends_on_semantic_actions();
}
