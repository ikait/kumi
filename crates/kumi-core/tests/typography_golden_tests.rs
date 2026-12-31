use kumi_core::layout::{LayoutEngine, ViewportSpec};
use kumi_core::model::Publication;
use kumi_core::shaping::MockShaper;

#[test]
fn japanese_typography_corpus_matches_golden_layout() {
    let publication: Publication =
        serde_json::from_str(include_str!("fixtures/japanese_typography.json"))
            .expect("typography fixture must be valid canonical Publication JSON");
    let result = LayoutEngine::new(MockShaper::new(10.0))
        .layout_publication(
            &publication,
            ViewportSpec {
                width: 96.0,
                height: 45.0,
            },
        )
        .expect("typography fixture must lay out");

    insta::assert_json_snapshot!(result);
}
