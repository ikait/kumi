use std::ffi::c_void;
use std::hint::black_box;
use std::slice;
use std::time::{Duration, Instant};

use pine_ffi::{
    pine_layout_native_with_shaper, pine_native_layout_free, pine_visible_chunks_write_records,
    PineGlyphMetrics, PineHostShaper, PineNativeLayout, PineShapeRunRequest,
    PineVisibleChunkRecord,
};

const PINE_FFI_OK: u32 = 0;
const PINE_FFI_ERROR_BUFFER_TOO_SMALL: u32 = 5;
const PINE_SOURCE_FORMAT_PLAIN_TEXT: u32 = 0;

fn main() {
    let config = Config::from_env();
    let content = realistic_plain_text_fixture(config.paragraphs, config.repeat_per_paragraph);
    let content_bytes = content.as_bytes();
    let shaper = PineHostShaper {
        shape_run: Some(shape_run),
        user_data: std::ptr::null_mut(),
    };

    let warmup = pine_layout_native_with_shaper(
        PINE_SOURCE_FORMAT_PLAIN_TEXT,
        content_bytes.as_ptr(),
        content_bytes.len(),
        config.viewport_width,
        config.viewport_height,
        shaper,
    );
    assert_eq!(warmup.error_code, PINE_FFI_OK, "warmup layout failed");
    unsafe {
        pine_native_layout_free(warmup);
    }

    let mut aggregate_durations = Vec::with_capacity(config.iterations);
    let mut chunk_count = 0usize;
    let mut text_run_count = 0usize;
    let mut image_count = 0usize;
    let mut ruby_count = 0usize;
    let mut inline_atom_count = 0usize;
    let mut accessibility_count = 0usize;
    let mut hit_region_count = 0usize;

    for _ in 0..config.iterations {
        let started = Instant::now();
        let layout = pine_layout_native_with_shaper(
            PINE_SOURCE_FORMAT_PLAIN_TEXT,
            content_bytes.as_ptr(),
            content_bytes.len(),
            config.viewport_width,
            config.viewport_height,
            shaper,
        );
        aggregate_durations.push(started.elapsed());
        assert_eq!(layout.error_code, PINE_FFI_OK, "native layout failed");

        chunk_count = layout.chunks.len;
        text_run_count = layout.text_runs.len;
        image_count = layout.images.len;
        ruby_count = layout.ruby.len;
        inline_atom_count = layout.inline_atoms.len;
        accessibility_count = layout.accessibility.len;
        hit_region_count = layout.hit_regions.len;
        black_box((
            chunk_count,
            text_run_count,
            image_count,
            ruby_count,
            inline_atom_count,
            accessibility_count,
            hit_region_count,
        ));
        unsafe {
            pine_native_layout_free(layout);
        }
    }

    aggregate_durations.sort_unstable();

    let layout = pine_layout_native_with_shaper(
        PINE_SOURCE_FORMAT_PLAIN_TEXT,
        content_bytes.as_ptr(),
        content_bytes.len(),
        config.viewport_width,
        config.viewport_height,
        shaper,
    );
    assert_eq!(layout.error_code, PINE_FFI_OK, "payload walk layout failed");
    let payload_stats = payload_walk_stats(&layout, &config);
    unsafe {
        pine_native_layout_free(layout);
    }

    println!("iterations={}", config.iterations);
    println!("paragraphs={}", config.paragraphs);
    println!("repeat_per_paragraph={}", config.repeat_per_paragraph);
    println!("fixture_bytes={}", content_bytes.len());
    println!("chunks={chunk_count}");
    println!("text_runs={text_run_count}");
    println!("images={image_count}");
    println!("ruby={ruby_count}");
    println!("inline_atoms={inline_atom_count}");
    println!("accessibility={accessibility_count}");
    println!("hit_regions={hit_region_count}");
    print_stats("native_aggregate", &aggregate_durations);
    println!("max_visible_chunks={}", payload_stats.max_visible_chunks);
    println!("max_payload_records={}", payload_stats.max_payload_records);
    print_stats("visible_payload_walk", &payload_stats.durations);
}

fn payload_walk_stats(layout: &PineNativeLayout, config: &Config) -> PayloadWalkStats {
    let mut visible = vec![PineVisibleChunkRecord::default(); 256];
    let max_scroll_y = unsafe {
        if layout.chunks.len == 0 {
            config.viewport_height
        } else {
            let last = *layout.chunks.records.add(layout.chunks.len - 1);
            (last.y + last.height).max(config.viewport_height)
        }
    } - config.viewport_height;
    let step = if config.iterations > 1 {
        max_scroll_y / (config.iterations - 1) as f32
    } else {
        0.0
    };

    let mut durations = Vec::with_capacity(config.iterations);
    let mut max_visible_chunks = 0usize;
    let mut max_payload_records = 0usize;

    for iteration in 0..config.iterations {
        let viewport_y = step * iteration as f32;
        let mut visible_len = 0usize;
        let mut error_code = unsafe {
            pine_visible_chunks_write_records(
                layout.chunks.records,
                layout.chunks.len,
                0.0,
                viewport_y,
                config.viewport_width,
                config.viewport_height,
                visible.as_mut_ptr(),
                visible.len(),
                &mut visible_len,
            )
        };
        if error_code == PINE_FFI_ERROR_BUFFER_TOO_SMALL {
            visible.resize(visible_len, PineVisibleChunkRecord::default());
            error_code = unsafe {
                pine_visible_chunks_write_records(
                    layout.chunks.records,
                    layout.chunks.len,
                    0.0,
                    viewport_y,
                    config.viewport_width,
                    config.viewport_height,
                    visible.as_mut_ptr(),
                    visible.len(),
                    &mut visible_len,
                )
            };
        }
        assert_eq!(error_code, PINE_FFI_OK, "visible query failed");

        let started = Instant::now();
        let payload_records = unsafe { walk_visible_payloads(layout, &visible[..visible_len]) };
        durations.push(started.elapsed());
        max_visible_chunks = max_visible_chunks.max(visible_len);
        max_payload_records = max_payload_records.max(payload_records);
        black_box(payload_records);
    }

    durations.sort_unstable();
    PayloadWalkStats {
        durations,
        max_visible_chunks,
        max_payload_records,
    }
}

unsafe fn walk_visible_payloads(
    layout: &PineNativeLayout,
    visible: &[PineVisibleChunkRecord],
) -> usize {
    let mut records = 0usize;
    for visible_chunk in visible {
        let payload = *layout.chunk_payloads.records.add(visible_chunk.chunk_index);
        for index in payload.text_run_offset..payload.text_run_offset + payload.text_run_len {
            let record = *layout.text_runs.runs.add(index);
            let text = slice::from_raw_parts(
                layout.text_runs.text_ptr.add(record.text_offset),
                record.text_len,
            );
            let font_family = slice::from_raw_parts(
                layout
                    .text_runs
                    .font_family_ptr
                    .add(record.font_family_offset),
                record.font_family_len,
            );
            black_box((text, font_family, record));
            records += 1;
        }
        for index in payload.ruby_offset..payload.ruby_offset + payload.ruby_len {
            let record = *layout.ruby.records.add(index);
            let text = slice::from_raw_parts(
                layout.ruby.text_ptr.add(record.text_offset),
                record.text_len,
            );
            let font_family = slice::from_raw_parts(
                layout.ruby.font_family_ptr.add(record.font_family_offset),
                record.font_family_len,
            );
            black_box((text, font_family, record));
            records += 1;
        }
        for index in
            payload.inline_atom_offset..payload.inline_atom_offset + payload.inline_atom_len
        {
            let record = *layout.inline_atoms.records.add(index);
            let text = slice::from_raw_parts(
                layout.inline_atoms.text_ptr.add(record.text_offset),
                record.text_len,
            );
            let font_family = slice::from_raw_parts(
                layout
                    .inline_atoms
                    .font_family_ptr
                    .add(record.font_family_offset),
                record.font_family_len,
            );
            black_box((text, font_family, record));
            records += 1;
        }
    }
    records
}

unsafe extern "C" fn shape_run(
    request: PineShapeRunRequest,
    glyphs_ptr: *mut PineGlyphMetrics,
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
        let is_ascii = scalar.is_ascii();
        glyphs[cluster] = PineGlyphMetrics {
            id: scalar as u32,
            advance: request.font_size * if is_ascii { 0.55 } else { 1.0 },
            x_offset: 0.0,
            y_offset: 0.0,
            cluster: cluster as u32,
            ..Default::default()
        };
    }

    request.char_count
}

#[derive(Debug, Clone, Copy)]
struct Config {
    iterations: usize,
    paragraphs: usize,
    repeat_per_paragraph: usize,
    viewport_width: f32,
    viewport_height: f32,
}

impl Config {
    fn from_env() -> Self {
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        Self {
            iterations: arg(&args, 0, 50).max(1),
            paragraphs: arg(&args, 1, 180).max(1),
            repeat_per_paragraph: arg(&args, 2, 3).max(1),
            viewport_width: arg(&args, 3, 360.0),
            viewport_height: arg(&args, 4, 720.0),
        }
    }
}

struct PayloadWalkStats {
    durations: Vec<Duration>,
    max_visible_chunks: usize,
    max_payload_records: usize,
}

fn arg<T>(args: &[String], index: usize, default: T) -> T
where
    T: std::str::FromStr,
{
    args.get(index)
        .and_then(|value| value.parse::<T>().ok())
        .unwrap_or(default)
}

fn realistic_plain_text_fixture(paragraphs: usize, repeat_per_paragraph: usize) -> String {
    let mut content = String::new();
    for paragraph in 0..paragraphs {
        if paragraph > 0 {
            content.push_str("\n\n");
        }
        for repeat in 0..repeat_per_paragraph {
            if repeat > 0 {
                content.push(' ');
            }
            content.push_str("吾輩は猫である。名前はまだ無い。");
            content.push_str("どこで生れたかとんと見当がつかぬ。");
            content.push_str("ただ薄暗いじめじめした所で泣いていた事だけは記憶している。");
            content.push_str("組版品質とスクロール性能を確かめるための長い本文である。");
        }
    }
    content
}

fn print_stats(prefix: &str, sorted: &[Duration]) {
    let total: Duration = sorted.iter().sum();
    let mean = total.as_secs_f64() * 1000.0 / sorted.len() as f64;

    println!("{prefix}_mean_ms={mean:.6}");
    println!("{prefix}_p50_ms={:.6}", percentile_ms(sorted, 50));
    println!("{prefix}_p95_ms={:.6}", percentile_ms(sorted, 95));
    println!("{prefix}_p99_ms={:.6}", percentile_ms(sorted, 99));
}

fn percentile_ms(sorted: &[Duration], percentile: usize) -> f64 {
    let max_index = sorted.len().saturating_sub(1);
    let index = (max_index * percentile).div_ceil(100);
    sorted[index].as_secs_f64() * 1000.0
}
