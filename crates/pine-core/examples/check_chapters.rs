//! 正規化した各章を別々に読み、横書き・縦書きの本文とページ境界を独立に確認する。
use pine_core::{
    display_list::DisplayItem,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::MockShaper,
    style::WritingMode,
};
use std::{env, fs, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = PathBuf::from(
        env::args_os()
            .nth(1)
            .ok_or("expected a chapter directory")?,
    );
    let mut paths = fs::read_dir(root)?
        .map(|e| e.map(|f| f.path()))
        .collect::<Result<Vec<_>, _>>()?;
    paths.retain(|path| path.extension().is_some_and(|s| s == "xhtml"));
    paths.sort();
    if paths.len() < 2 {
        return Err("expected at least two chapters".into());
    }
    let engine = LayoutEngine::new(MockShaper::new(16.0));
    let mut counts = [0, 0];
    let mut chars = 0;
    let mut readings = 0;
    for path in &paths {
        let source = fs::read_to_string(path)?;
        let xml = roxmltree::Document::parse(&source)?;
        let expected: String = xml
            .descendants()
            .filter(|n| {
                n.is_text()
                    && n.ancestors()
                        .any(|a| a.has_tag_name("p") || a.has_tag_name("h1"))
                    && !n
                        .ancestors()
                        .any(|a| a.has_tag_name("rt") || a.has_tag_name("rp"))
            })
            .filter_map(|n| n.text())
            .collect();
        let ruby: String = xml
            .descendants()
            .filter(|n| n.has_tag_name("rt"))
            .filter_map(|n| n.text())
            .collect();
        chars += expected.chars().count();
        readings += xml.descendants().filter(|n| n.has_tag_name("rt")).count();
        let mut chapter = XhtmlAdapter.import(&source)?;
        for (index, mode) in [WritingMode::HorizontalTb, WritingMode::VerticalRl]
            .into_iter()
            .enumerate()
        {
            chapter.sections[0].style.writing_mode = mode;
            let pages = engine.layout_chapter(
                &chapter,
                ViewportSpec {
                    width: 343.,
                    height: 672.,
                },
            )?;
            let mut actual = String::new();
            let mut annotations = String::new();
            for item in pages.layout.chunks.iter().flat_map(|c| &c.items) {
                match item {
                    DisplayItem::TextRun { text, .. } | DisplayItem::TateChuYoko { text, .. } => {
                        actual.push_str(text)
                    }
                    DisplayItem::RubyText { ruby_text, .. } => annotations.push_str(ruby_text),
                    _ => {}
                }
            }
            assert!(
                actual == expected && annotations == ruby,
                "text mismatch at {path:?}"
            );
            assert!(!pages.pages.is_empty());
            counts[index] += pages.pages.len();
            for (n, page) in pages.pages.iter().enumerate() {
                assert_eq!(
                    pages.page_at(page.source.start),
                    Some(n),
                    "{path:?} {mode:?}"
                );
                assert!(page.clip.size.width <= 343. && page.clip.size.height <= 672.);
                if n > 0 {
                    let prev = pages.pages[n - 1].clip;
                    if mode == WritingMode::HorizontalTb {
                        assert_eq!(prev.bottom(), page.clip.origin.y);
                    } else {
                        assert_eq!(prev.origin.x, page.clip.right());
                    }
                }
            }
        }
    }
    println!(
        "chapters={} characters={chars} ruby={readings} horizontal={} vertical={}",
        paths.len(),
        counts[0],
        counts[1]
    );
    Ok(())
}
