use std::hint::black_box;
use std::time::{Duration, Instant};

use pine_core::api::{LayoutSourceRequest, PineEngine, SourceFormat};
use pine_core::layout::ViewportSpec;
use pine_core::shaping::MockShaper;

fn main() {
    let config = Config::from_env();
    let content = sample_text(config.paragraphs, config.repeat_per_paragraph);
    let engine = PineEngine::new(MockShaper::new(config.advance));
    let viewport = ViewportSpec {
        width: config.viewport_width,
        height: config.viewport_height,
    };

    let warmup = LayoutSourceRequest {
        format: SourceFormat::PlainText,
        content: content.clone(),
        viewport,
    };
    black_box(engine.layout_source(warmup).expect("warmup layout failed"));

    let mut durations = Vec::with_capacity(config.iterations);
    let mut chunk_count = 0usize;
    let mut item_count = 0usize;

    for _ in 0..config.iterations {
        let request = LayoutSourceRequest {
            format: SourceFormat::PlainText,
            content: content.clone(),
            viewport,
        };
        let started = Instant::now();
        let layout = engine.layout_source(request).expect("layout failed");
        let elapsed = started.elapsed();
        chunk_count = layout.chunks.len();
        item_count = layout.chunks.iter().map(|chunk| chunk.items.len()).sum();
        black_box(layout);
        durations.push(elapsed);
    }

    durations.sort_unstable();
    let total: Duration = durations.iter().sum();
    let mean = total.as_secs_f64() * 1000.0 / durations.len() as f64;

    println!("iterations={}", config.iterations);
    println!("paragraphs={}", config.paragraphs);
    println!("repeat_per_paragraph={}", config.repeat_per_paragraph);
    println!("chars={}", content.chars().count());
    println!("chunks={chunk_count}");
    println!("items={item_count}");
    println!("mean_ms={mean:.3}");
    println!("p50_ms={:.3}", percentile_ms(&durations, 50));
    println!("p95_ms={:.3}", percentile_ms(&durations, 95));
    println!("p99_ms={:.3}", percentile_ms(&durations, 99));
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
            iterations: arg(&args, 0, 50).max(1),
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

fn percentile_ms(sorted: &[Duration], percentile: usize) -> f64 {
    let max_index = sorted.len().saturating_sub(1);
    let index = (max_index * percentile).div_ceil(100);
    sorted[index].as_secs_f64() * 1000.0
}
