use kumi_core::shaping::{MockShaper, Shaper};
use kumi_core::source::SourceRange;
use kumi_core::style::ResolvedStyle;

#[test]
fn mock_shaper_returns_one_glyph_per_char_with_clusters() {
    let shaper = MockShaper::new(8.0);
    let run = shaper
        .shape("abc", SourceRange::new(10, 13), &ResolvedStyle::default())
        .unwrap();

    assert_eq!(run.glyphs.len(), 3);
    assert_eq!(run.glyphs[0].advance, 8.0);
    assert_eq!(run.glyphs[0].cluster, 10);
    assert_eq!(run.glyphs[2].cluster, 12);
    assert_eq!(run.total_advance(), 24.0);
}

#[test]
fn shaped_run_preserves_source_text_for_line_break_rules() {
    let run = MockShaper::new(10.0)
        .shape("あ、い", SourceRange::new(0, 3), &ResolvedStyle::default())
        .unwrap();

    assert_eq!(run.text, "あ、い");
    assert_eq!(run.char_at_glyph(1), Some('、'));
}
