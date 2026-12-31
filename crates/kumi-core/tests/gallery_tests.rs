use kumi_core::{
    display_list::{DisplayItem, LayoutResult},
    geometry::Rect,
    import::{DocumentAdapter, XhtmlAdapter},
    layout::{LayoutEngine, ViewportSpec},
    shaping::MockShaper,
};
use std::path::PathBuf;

#[path = "support/ink.rs"]
mod ink;

fn render(source: &str, vertical: bool, width: f32, height: f32) -> LayoutResult {
    let (mode, extent) = if vertical {
        ("vertical-rl", width)
    } else {
        ("horizontal-tb", height)
    };
    // 両 OS の見本画面が使う KumiTextStyle と同じ形で、組み方向と紙面の寸法を渡す。
    let input = format!(
        "<kumi-source format=\"xhtml\" sheet=\"\" style=\"writing-mode:{mode};--kumi-page-extent:{extent}\"/>{source}"
    );
    LayoutEngine::new(MockShaper::new(16.))
        .layout_publication(
            &XhtmlAdapter.import(&input).unwrap(),
            ViewportSpec { width, height },
        )
        .unwrap()
}

/// 端末がなくても、一覧に足した見本の読み込み忘れ、はみ出し、文字の重なりを見つける。
#[test]
fn every_gallery_sample_fits_without_overlap_in_both_directions() {
    let root =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/native/fixtures/gallery");
    let index = std::fs::read_to_string(root.join("gallery.json")).unwrap();
    let samples: serde_json::Value = serde_json::from_str(&index).unwrap();
    let samples = samples.as_array().unwrap();
    assert!(!samples.is_empty());
    for sample in samples {
        let id = sample["id"].as_str().unwrap();
        let source = std::fs::read_to_string(root.join(format!("{id}.xhtml"))).unwrap();
        let xml = roxmltree::Document::parse(&source).unwrap();
        for image in xml.descendants().filter(|n| n.has_tag_name("img")) {
            let file = root.join(image.attribute("src").unwrap());
            assert!(file.is_file(), "{id}: {file:?}");
        }
        for vertical in [false, true] {
            for (width, height) in [(312., 560.), (354., 700.), (700., 354.)] {
                let case = format!("{id} vertical={vertical} {width}x{height}");
                let layout = render(&source, vertical, width, height);
                let mut boxes: Vec<Rect> = Vec::new();
                for item in layout.chunks.iter().flat_map(|c| &c.items) {
                    let rect = match item {
                        DisplayItem::TextRun {
                            text, rect, style, ..
                        } => ink::ink_box(text, *rect, style.font_size, vertical),
                        DisplayItem::TateChuYoko { rect, .. }
                        | DisplayItem::Image { rect, .. }
                        | DisplayItem::NoteRef { rect, .. } => *rect,
                        DisplayItem::RubyText { ruby_rect, .. } => *ruby_rect,
                        _ => continue,
                    };
                    let (start, end, limit) = if vertical {
                        (rect.origin.y, rect.bottom(), height)
                    } else {
                        (rect.origin.x, rect.right(), width)
                    };
                    assert!(start >= -0.01 && end <= limit + 0.01, "{case} {item:?}");
                    for other in &boxes {
                        let dx =
                            other.right().min(rect.right()) - other.origin.x.max(rect.origin.x);
                        let dy =
                            other.bottom().min(rect.bottom()) - other.origin.y.max(rect.origin.y);
                        assert!(dx.min(dy) <= 0.01, "{case} {other:?} {item:?}");
                    }
                    boxes.push(rect);
                }
                let labels: Vec<_> = layout
                    .chunks
                    .iter()
                    .flat_map(|c| &c.accessibility_ranges)
                    .filter_map(|r| r.label.as_deref())
                    .collect();
                for text in sample["expect"].as_array().unwrap() {
                    let text = text.as_str().unwrap();
                    assert!(labels.concat().contains(text), "{case} {text}");
                }
            }
        }
    }
}

#[test]
fn styled_paragraphs_keep_the_line_pitch_next_to_a_ruby_paragraph() {
    let source = "<html><head><style>p { text-indent: 0 }</style></head><body><p>一</p><p><ruby>二<rt>に</rt></ruby></p><p>三</p></body></html>";
    for vertical in [false, true] {
        let layout = render(source, vertical, 160., 160.);
        let lines: Vec<f32> = layout
            .chunks
            .iter()
            .flat_map(|c| &c.items)
            .filter_map(|item| match item {
                DisplayItem::TextRun { rect, .. } if vertical => Some(-rect.right()),
                DisplayItem::TextRun { rect, .. } => Some(rect.origin.y),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[1] - lines[0], 24., "vertical={vertical}");
        assert_eq!(lines[2] - lines[1], 24., "vertical={vertical}");
    }
}
