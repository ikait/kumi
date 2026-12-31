//! 縦横と表示幅を切り替えながら長時間の再組版を繰り返し、常駐メモリの増加を測る。
use kumi_core::{
    cache::{ChunkLayoutKey, LayoutCache},
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::MockShaper,
    source::{FontVersion, StyleVersion},
    style::WritingMode,
};

fn rss_kib() -> u64 {
    let ps = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .unwrap();
    assert!(ps.status.success());
    std::str::from_utf8(&ps.stdout)
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

fn main() {
    let cycles: usize = std::env::args()
        .nth(1)
        .map(|s| s.parse().unwrap())
        .unwrap_or(10000);
    assert!(cycles >= 100);
    let mut cache = LayoutCache::new();
    let mut book = XhtmlAdapter
        .import(&format!(
            "<body>{}</body>",
            "<p>駅の<ruby>時計<rt>とけい</rt></ruby>はもう六時を過ぎていた。雨が降っている。</p>"
                .repeat(32)
        ))
        .unwrap();
    let engine = LayoutEngine::new(MockShaper::new(16.));
    let mut samples = Vec::new();
    for i in 0..cycles {
        let mode = if i % 2 == 0 {
            WritingMode::HorizontalTb
        } else {
            WritingMode::VerticalRl
        };
        book.sections[0].style.writing_mode = mode;
        let viewport = ViewportSpec {
            width: 300. + (i % 150) as f32,
            height: 640.,
        };
        let layout = engine.layout_publication(&book, viewport).unwrap();
        cache.clear_visible();
        for chunk in layout.chunks {
            let key = ChunkLayoutKey::new(
                chunk.section_id,
                chunk.chunk_id,
                StyleVersion(i as u64),
                FontVersion(1),
                viewport.width,
                viewport.height,
                mode,
            );
            cache.insert(key, chunk).unwrap();
            cache.mark_visible(key).unwrap();
        }
        assert!(cache.trim_to(16) <= 16);
        if (i + 1) % (cycles / 10) == 0 {
            samples.push(rss_kib());
            println!("iterations={} rss_kib={}", i + 1, samples.last().unwrap());
        }
    }
    let growth = samples.iter().max().unwrap().saturating_sub(samples[0]);
    println!("max_growth_kib={growth}");
    assert!(growth <= 32768);
}
