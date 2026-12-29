use pine_core::composition::apply_japanese_punctuation_compression;
use pine_core::line_break::{LineBreakRules, LineBreaker, LineConstraints};
use pine_core::shaping::{MockShaper, Shaper};
use pine_core::source::SourceRange;
use pine_core::style::ResolvedStyle;

#[test]
fn line_breaker_wraps_by_glyph_advance() {
    let style = ResolvedStyle::default();
    let shaped = MockShaper::new(10.0)
        .shape("abcdef", SourceRange::new(0, 6), &style)
        .unwrap();

    let lines = LineBreaker.break_run(
        &shaped,
        LineConstraints {
            max_inline_size: 25.0,
        },
    );

    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0].source, SourceRange::new(0, 2));
    assert_eq!(lines[1].source, SourceRange::new(2, 4));
    assert_eq!(lines[2].source, SourceRange::new(4, 6));
}

#[test]
fn japanese_rules_prevent_prohibited_line_start() {
    let style = ResolvedStyle::default();
    let shaped = MockShaper::new(10.0)
        .shape("あい、う", SourceRange::new(0, 4), &style)
        .unwrap();

    let lines = LineBreaker.break_run_with_rules(
        &shaped,
        LineConstraints {
            max_inline_size: 20.0,
        },
        &LineBreakRules::japanese_normal(),
    );

    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].source, SourceRange::new(0, 3));
    assert_eq!(lines[1].source, SourceRange::new(3, 4));
}

#[test]
fn japanese_rules_consuming_final_punctuation_emit_only_nonempty_lines() {
    for (text, width, expected_ends) in [
        ("あ。", 10.0, vec![2]),
        ("あ。", 5.0, vec![2]),
        ("あい、", 20.0, vec![3]),
        ("あ。い。", 10.0, vec![2, 4]),
        ("あ。。", 10.0, vec![2, 3]),
        ("あ「い。", 20.0, vec![1, 4]),
    ] {
        let source_start = 7;
        let shaped = MockShaper::new(10.0)
            .shape(
                text,
                SourceRange::new(source_start, source_start + text.chars().count() as u32),
                &ResolvedStyle::default(),
            )
            .unwrap();
        let lines = LineBreaker.break_run_with_rules(
            &shaped,
            LineConstraints {
                max_inline_size: width,
            },
            &LineBreakRules::japanese_normal(),
        );

        assert_eq!(lines.len(), expected_ends.len(), "{text}, width {width}");
        let mut start = 0;
        for (line, end) in lines.iter().zip(expected_ends) {
            assert_eq!((line.glyph_start, line.glyph_end), (start, end));
            assert!(line.glyph_start < line.glyph_end);
            assert_eq!(line.advance, (end - start) as f32 * 10.0);
            assert_eq!(
                line.source,
                SourceRange::new(source_start + start as u32, source_start + end as u32)
            );
            start = end;
        }
        assert_eq!(start, shaped.glyphs.len());
    }
}

#[test]
fn japanese_rules_prevent_prohibited_line_end() {
    let style = ResolvedStyle::default();
    let shaped = MockShaper::new(10.0)
        .shape("あ「い", SourceRange::new(0, 3), &style)
        .unwrap();

    let lines = LineBreaker.break_run_with_rules(
        &shaped,
        LineConstraints {
            max_inline_size: 20.0,
        },
        &LineBreakRules::japanese_normal(),
    );

    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].source, SourceRange::new(0, 1));
    assert_eq!(lines[1].source, SourceRange::new(1, 3));
}

#[test]
fn japanese_punctuation_compression_reduces_line_advance() {
    let style = ResolvedStyle::default();
    let mut shaped = MockShaper::new(10.0)
        .shape("あ、い", SourceRange::new(0, 3), &style)
        .unwrap();

    apply_japanese_punctuation_compression(&mut shaped);

    let lines = LineBreaker.break_run_with_rules(
        &shaped,
        LineConstraints {
            max_inline_size: 25.0,
        },
        &LineBreakRules::japanese_normal(),
    );

    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].source, SourceRange::new(0, 3));
    assert_eq!(lines[0].advance, 25.0);
}
