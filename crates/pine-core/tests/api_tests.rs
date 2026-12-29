use pine_core::api::{LayoutSourceRequest, PineEngine, SourceFormat};
use pine_core::display_list::DisplayItem;
use pine_core::error::PineCoreError;
use pine_core::layout::ViewportSpec;
use pine_core::shaping::MockShaper;
use pine_core::source::SourceRange;

#[test]
fn engine_facade_imports_markdown_and_returns_layout_result() {
    let engine = PineEngine::new(MockShaper::new(10.0));
    let result = engine
        .layout_source(LayoutSourceRequest {
            format: SourceFormat::Markdown,
            content: "# Title\n\nBody".to_string(),
            viewport: ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        })
        .unwrap();

    assert_eq!(result.chunks.len(), 1);
    match &result.chunks[0].items[0] {
        DisplayItem::TextRun {
            source, text, rect, ..
        } => {
            assert_eq!(*source, SourceRange::new(2, 7));
            assert_eq!(text, "Title");
            assert_eq!(rect.size.width, 50.0);
        }
        other => panic!("expected text run, got {other:?}"),
    }
}

#[test]
fn engine_facade_propagates_import_errors() {
    let engine = PineEngine::new(MockShaper::new(10.0));
    let error = engine
        .layout_source(LayoutSourceRequest {
            format: SourceFormat::Xhtml,
            content: "<html><body><p>broken".to_string(),
            viewport: ViewportSpec {
                width: 200.0,
                height: 600.0,
            },
        })
        .unwrap_err();

    assert!(matches!(error, PineCoreError::Import(_)));
}
