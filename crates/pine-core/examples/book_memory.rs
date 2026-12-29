//! 本のページ管理が使うメモリを、解放されずに残ったバイト数で測る。
//! 引数は原文の XHTML と章数。同じ原文を指定した数だけ章として並べる。
use pine_core::{
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    model::Publication,
    pagination::{BookIndex, PaginatedBook},
    shaping::MockShaper,
    style::WritingMode,
};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    env, fs,
    hint::black_box,
    sync::atomic::{AtomicUsize, Ordering::Relaxed},
};

struct Counting;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(live, Relaxed);
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// 結果と、残ったバイト数、途中の最大の増加量。
fn measure<T>(work: impl FnOnce() -> T) -> (T, usize, usize) {
    let before = LIVE.load(Relaxed);
    PEAK.store(before, Relaxed);
    let value = work();
    (
        value,
        LIVE.load(Relaxed) - before,
        PEAK.load(Relaxed) - before,
    )
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = env::args().skip(1);
    let source = fs::read_to_string(args.next().ok_or("expected an XHTML file")?)?;
    let chapters: usize = args.next().ok_or("expected a chapter count")?.parse()?;
    let engine = LayoutEngine::new(MockShaper::new(16.));
    let viewport = ViewportSpec {
        width: 343.,
        height: 600.,
    };
    println!(
        "chapters={chapters} source_bytes_per_chapter={}",
        source.len()
    );
    for mode in [WritingMode::HorizontalTb, WritingMode::VerticalRl] {
        let parse = || -> Publication {
            let mut chapter = XhtmlAdapter.import(&source).unwrap();
            chapter.sections[0].style.writing_mode = mode;
            chapter
        };
        let parsed: Vec<_> = (0..chapters).map(|_| parse()).collect();
        let (book, kept, peak) =
            measure(|| PaginatedBook::layout(&engine, &parsed, viewport).unwrap());
        let pages = black_box(&book).page_count();
        drop((book, parsed));
        println!("mode={mode:?} kind=full pages={pages} kept_bytes={kept} peak_bytes={peak}");
        let (index, kept, peak) = measure(|| {
            let mut index = BookIndex::default();
            for number in 0..chapters {
                index.set_chapter(
                    number,
                    engine.layout_chapter_pages(&parse(), viewport).unwrap(),
                );
            }
            index
        });
        assert_eq!(black_box(&index).page_count(), pages);
        println!("mode={mode:?} kind=index pages={pages} kept_bytes={kept} peak_bytes={peak}");
    }
    Ok(())
}
