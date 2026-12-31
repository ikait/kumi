use std::alloc::{GlobalAlloc, Layout, System};
use std::ffi::c_void;
use std::hint::black_box;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use kumi_ffi::{
    kumi_layout_native_with_shaper, kumi_native_layout_free, KumiGlyphMetrics, KumiHostShaper,
    KumiNativeLayout, KumiShapeRunRequest,
};

const ITERATIONS: usize = 50;
const VIEWPORT_WIDTH: f32 = 120.0;
const VIEWPORT_HEIGHT: f32 = 720.0;
const KUMI_FFI_OK: u32 = 0;
const KUMI_SOURCE_FORMAT_XHTML: u32 = 2;
const KUMI_ACTION_LINK: u32 = 1;
const LINK_TARGET: &str = "https://example.com/books/typography/chapter-1";
const NOTE_ID: &str = "chapter-1-note-a";

struct CountingAllocator;

static COUNT_ALLOCATIONS: AtomicBool = AtomicBool::new(false);
static ALLOCATION_COUNT: AtomicUsize = AtomicUsize::new(0);
static ALLOCATION_BYTES: AtomicUsize = AtomicUsize::new(0);

#[global_allocator]
static GLOBAL_ALLOCATOR: CountingAllocator = CountingAllocator;

unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc(layout) };
        record_allocation(pointer, layout.size());
        pointer
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = unsafe { System.alloc_zeroed(layout) };
        record_allocation(pointer, layout.size());
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let new_pointer = unsafe { System.realloc(pointer, layout, new_size) };
        record_allocation(new_pointer, new_size);
        new_pointer
    }
}

fn record_allocation(pointer: *mut u8, bytes: usize) {
    if !pointer.is_null() && COUNT_ALLOCATIONS.load(Ordering::Relaxed) {
        ALLOCATION_COUNT.fetch_add(1, Ordering::Relaxed);
        ALLOCATION_BYTES.fetch_add(bytes, Ordering::Relaxed);
    }
}

fn main() {
    let content = action_heavy_fixture();
    let content_bytes = content.as_bytes();
    let shaper = KumiHostShaper {
        shape_run: Some(shape_run),
        user_data: std::ptr::null_mut(),
    };

    let warmup = layout(content_bytes, shaper);
    unsafe { kumi_native_layout_free(warmup) };

    let mut durations = Vec::with_capacity(ITERATIONS);
    let mut final_metrics = ActionMetrics::default();

    ALLOCATION_COUNT.store(0, Ordering::Relaxed);
    ALLOCATION_BYTES.store(0, Ordering::Relaxed);
    COUNT_ALLOCATIONS.store(true, Ordering::Relaxed);
    for _ in 0..ITERATIONS {
        let started = Instant::now();
        let native_layout = layout(content_bytes, shaper);
        durations.push(started.elapsed());
        final_metrics = unsafe { ActionMetrics::from_layout(&native_layout) };
        black_box(final_metrics);
        unsafe { kumi_native_layout_free(native_layout) };
    }
    COUNT_ALLOCATIONS.store(false, Ordering::Relaxed);

    durations.sort_unstable();
    let allocation_count = ALLOCATION_COUNT.load(Ordering::Relaxed);
    let allocation_bytes = ALLOCATION_BYTES.load(Ordering::Relaxed);
    let expected_payload_bytes = LINK_TARGET.len() + NOTE_ID.len();

    assert_eq!(final_metrics.semantic_action_count, 2);
    assert_eq!(
        final_metrics.hit_action_buffer_bytes,
        expected_payload_bytes
    );
    assert_eq!(
        final_metrics.accessibility_action_buffer_bytes,
        expected_payload_bytes
    );
    assert!(final_metrics.link_rect_count > final_metrics.semantic_action_count);

    println!("native_action_p95_ms={:.6}", percentile_ms(&durations, 95));
    println!("native_action_alloc_count={allocation_count}");
    println!("native_action_alloc_bytes={allocation_bytes}");
    println!(
        "semantic_action_count={}",
        final_metrics.semantic_action_count
    );
    println!("semantic_action_payload_bytes={expected_payload_bytes}");
    println!(
        "hit_action_buffer_bytes={}",
        final_metrics.hit_action_buffer_bytes
    );
    println!(
        "accessibility_action_buffer_bytes={}",
        final_metrics.accessibility_action_buffer_bytes
    );
    println!("link_rect_count={}", final_metrics.link_rect_count);
}

fn layout(content: &[u8], shaper: KumiHostShaper) -> KumiNativeLayout {
    let native_layout = kumi_layout_native_with_shaper(
        KUMI_SOURCE_FORMAT_XHTML,
        content.as_ptr(),
        content.len(),
        VIEWPORT_WIDTH,
        VIEWPORT_HEIGHT,
        shaper,
    );
    assert_eq!(
        native_layout.error_code, KUMI_FFI_OK,
        "native layout failed"
    );
    native_layout
}

#[derive(Clone, Copy, Debug, Default)]
struct ActionMetrics {
    semantic_action_count: usize,
    hit_action_buffer_bytes: usize,
    accessibility_action_buffer_bytes: usize,
    link_rect_count: usize,
}

impl ActionMetrics {
    unsafe fn from_layout(layout: &KumiNativeLayout) -> Self {
        let mut action_ids = [0_u64; 8];
        let mut semantic_action_count = 0usize;
        let mut link_rect_count = 0usize;

        let hit_regions =
            unsafe { slice::from_raw_parts(layout.hit_regions.records, layout.hit_regions.len) };
        for record in hit_regions {
            if record.action_id != 0
                && !action_ids[..semantic_action_count].contains(&record.action_id)
            {
                action_ids[semantic_action_count] = record.action_id;
                semantic_action_count += 1;
            }
            if record.action_kind == KUMI_ACTION_LINK {
                link_rect_count += 1;
            }
        }

        let accessibility = unsafe {
            slice::from_raw_parts(layout.accessibility.records, layout.accessibility.len)
        };
        for record in accessibility {
            if record.action_id != 0
                && !action_ids[..semantic_action_count].contains(&record.action_id)
            {
                action_ids[semantic_action_count] = record.action_id;
                semantic_action_count += 1;
            }
        }

        Self {
            semantic_action_count,
            hit_action_buffer_bytes: layout.hit_regions.action_len,
            accessibility_action_buffer_bytes: layout.accessibility.action_len,
            link_rect_count,
        }
    }
}

fn action_heavy_fixture() -> String {
    let mut link_text = String::new();
    for _ in 0..240 {
        link_text.push_str("book typography layout ");
    }
    format!(
        r#"<html><body><p><a href="{LINK_TARGET}">{link_text}</a><a data-kumi-noteref="{NOTE_ID}">*</a></p></body></html>"#
    )
}

unsafe extern "C" fn shape_run(
    request: KumiShapeRunRequest,
    glyphs_ptr: *mut KumiGlyphMetrics,
    glyphs_capacity: usize,
    _user_data: *mut c_void,
) -> usize {
    if request.text_ptr.is_null() {
        return 0;
    }
    if request.char_count > glyphs_capacity {
        return request.char_count;
    }
    if glyphs_ptr.is_null() {
        return 0;
    }

    let bytes = unsafe { slice::from_raw_parts(request.text_ptr, request.text_len) };
    let text = std::str::from_utf8(bytes).unwrap_or("");
    let glyphs = unsafe { slice::from_raw_parts_mut(glyphs_ptr, glyphs_capacity) };

    for (cluster, scalar) in text.chars().enumerate() {
        glyphs[cluster] = KumiGlyphMetrics {
            id: scalar as u32,
            advance: request.font_size * 0.55,
            x_offset: 0.0,
            y_offset: 0.0,
            cluster: cluster as u32,
            ..Default::default()
        };
    }

    request.char_count
}

fn percentile_ms(sorted: &[Duration], percentile: usize) -> f64 {
    let max_index = sorted.len().saturating_sub(1);
    let index = (max_index * percentile).div_ceil(100);
    sorted[index].as_secs_f64() * 1000.0
}
