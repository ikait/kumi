use std::hint::black_box;
use std::time::{Duration, Instant};

use kumi_core::api::{KumiEngine, LayoutSourceRequest, SourceFormat};
use kumi_core::geometry::Rect;
use kumi_core::layout::ViewportSpec;
use kumi_core::shaping::MockShaper;
use kumi_core::visibility::{ChunkVisibilityIndex, VisibleChunkBounds};

fn main() {
    let config = Config::from_env();
    let content = sample_text(config.paragraphs, config.repeat_per_paragraph);
    let engine = KumiEngine::new(MockShaper::new(config.advance));
    let viewport = ViewportSpec {
        width: config.viewport_width,
        height: config.viewport_height,
    };
    let layout = engine
        .layout_source(LayoutSourceRequest {
            format: SourceFormat::PlainText,
            content,
            viewport,
        })
        .expect("layout failed");

    let mut index_durations = Vec::with_capacity(config.iterations);
    for _ in 0..config.iterations {
        let started = Instant::now();
        let index = ChunkVisibilityIndex::from_layout(&layout);
        index_durations.push(started.elapsed());
        black_box(index);
    }

    let index = ChunkVisibilityIndex::from_layout(&layout);
    let max_scroll_y = layout
        .chunks
        .last()
        .map(|chunk| chunk.bounds.bottom())
        .unwrap_or(config.viewport_height)
        .max(config.viewport_height)
        - config.viewport_height;
    let step = if config.iterations > 1 {
        max_scroll_y / (config.iterations - 1) as f32
    } else {
        0.0
    };

    let mut lookup_durations = Vec::with_capacity(config.iterations);
    let mut visible = Vec::<VisibleChunkBounds>::new();
    let mut max_visible_chunks = 0usize;
    for iteration in 0..config.iterations {
        let y = step * iteration as f32;
        let rect = Rect::new(0.0, y, config.viewport_width, config.viewport_height);
        let started = Instant::now();
        index.visible_chunks_into(rect, &mut visible);
        lookup_durations.push(started.elapsed());
        max_visible_chunks = max_visible_chunks.max(visible.len());
        black_box(&visible);
    }

    index_durations.sort_unstable();
    lookup_durations.sort_unstable();

    println!("iterations={}", config.iterations);
    println!("paragraphs={}", config.paragraphs);
    println!("repeat_per_paragraph={}", config.repeat_per_paragraph);
    println!("chunks={}", layout.chunks.len());
    println!("max_visible_chunks={max_visible_chunks}");
    print_stats("index_build", &index_durations);
    print_stats("visible_lookup", &lookup_durations);
}

#[derive(Debug, Clone, Copy)]
struct Config {
    iterations: usize,
    paragraphs: usize,
    repeat_per_paragraph: usize,
    viewport_width: f32,
    viewport_height: f32,
    advance: f32,
}

impl Config {
    fn from_env() -> Self {
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        Self {
            iterations: arg(&args, 0, 500).max(1),
            paragraphs: arg(&args, 1, 120).max(1),
            repeat_per_paragraph: arg(&args, 2, 8).max(1),
            viewport_width: arg(&args, 3, 360.0),
            viewport_height: arg(&args, 4, 720.0),
            advance: arg(&args, 5, 10.0),
        }
    }
}

fn arg<T>(args: &[String], index: usize, default: T) -> T
where
    T: std::str::FromStr,
{
    args.get(index)
        .and_then(|value| value.parse::<T>().ok())
        .unwrap_or(default)
}

fn sample_text(paragraphs: usize, repeat_per_paragraph: usize) -> String {
    let sentence = "吾輩は猫である。名前はまだ無い。どこで生れたかとんと見当がつかぬ。";
    let mut content = String::new();

    for paragraph in 0..paragraphs {
        if paragraph > 0 {
            content.push_str("\n\n");
        }
        for _ in 0..repeat_per_paragraph {
            content.push_str(sentence);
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
