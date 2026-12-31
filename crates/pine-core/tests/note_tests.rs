use pine_core::import::{DocumentAdapter, XhtmlAdapter};
use pine_core::model::{Block, Inline, Publication};

const EPUB: &str = "xmlns:epub='http://www.idpf.org/2007/ops'";

fn import(attributes: &str, source: &str) -> Option<Publication> {
    XhtmlAdapter
        .import(&format!(
            "<pine-source format='xhtml' {attributes}/>{source}"
        ))
        .ok()
}

fn plain(inlines: &[Inline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            Inline::Text { text, .. }
            | Inline::TateChuYoko { text, .. }
            | Inline::Warichu { text, .. } => text.clone(),
            Inline::Ruby { base, ruby, .. } => format!("{base}({ruby})"),
            Inline::Link {
                inlines, target, ..
            } => format!("[{}]({target})", plain(inlines)),
            Inline::Span { inlines, .. }
            | Inline::Styled { inlines, .. }
            | Inline::Emphasis { inlines, .. } => plain(inlines),
            Inline::NoteRef { note_id, .. } => format!("*{note_id}"),
            Inline::InlineImage { asset_id, .. } => format!("img{}", asset_id.0),
        })
        .collect()
}

fn paragraphs(publication: &Publication) -> Vec<String> {
    publication.sections[0]
        .blocks
        .iter()
        .flat_map(|block| match block {
            Block::Heading { inlines, .. }
            | Block::Paragraph { inlines, .. }
            | Block::NoteBlock { inlines, .. } => vec![plain(inlines)],
            Block::List { items, .. } => items
                .iter()
                .flat_map(|item| &item.blocks)
                .map(|block| match block {
                    Block::Paragraph { inlines, .. } => plain(inlines),
                    other => panic!("{other:?}"),
                })
                .collect(),
            other => panic!("{other:?}"),
        })
        .collect()
}

fn note(id: &str, source: &str) -> Option<Vec<String>> {
    import(&format!("note='{id}'"), source).map(|p| paragraphs(&p))
}

#[test]
fn note_keeps_ruby_links_tate_chu_yoko_and_source_offsets() {
    let source = "<html><head><style>.n {text-indent:2em}</style></head><body><p>本文</p>\
        <section class='n'><p id='n1'><ruby>灯<rt>ひ</rt></ruby>は<span data-pine-tcy='true'>12</span>個。\
        <a href='https://example.org/'>資料</a></p><p id='n2'>別の注</p></section></body></html>";
    assert_eq!(
        note("n1", source).unwrap(),
        ["灯(ひ)は12個。[資料](https://example.org/)"]
    );
    let publication = import("note='n1'", source).unwrap();
    let section = &publication.sections[0];
    let Block::Paragraph { source: range, .. } = &section.blocks[0] else {
        panic!()
    };
    // 章の先頭から数えた位置のままなので、注へ移動するときに変換しなくてよい。
    let start = source[..source.find("<p id='n1'").unwrap()].chars().count();
    assert_eq!(range.start as usize, start);
    // 祖先の書式も、章の中で組んだときと同じように効く。
    assert!(section.style.typography.block_rules[&range.start]
        .iter()
        .any(|css| css.contains("text-indent")));
}

#[test]
fn note_is_found_in_the_usual_markup() {
    for (source, expected) in [
        ("<ol><li id='n'>一</li><li>二</li></ol>", vec!["一"]),
        (
            "<ol><li id='n'><p>一</p><p>二</p></li></ol>",
            vec!["一", "二"],
        ),
        ("<ol><li id='n'>一<p>二</p></li></ol>", vec!["一二"]),
        ("<dl><dt id='n'>1</dt><dd>一</dd></dl>", vec!["一"]),
        ("<dl><dt>1</dt><dd id='n'>一</dd></dl>", vec!["一"]),
        ("<p><span id='n'/>一</p><p>二</p>", vec!["一"]),
        (
            "<p><a id='n' href='#r'>1</a> 一</p><p>二</p>",
            vec!["*r 一"],
        ),
        (
            "<aside id='n' role='doc-footnote'><p>一</p><p>二</p></aside>",
            vec!["一", "二"],
        ),
        ("<aside id='n' role='doc-footnote'>一</aside>", vec!["一"]),
        (
            "<div id='n'><ul><li>一</li><li>二</li></ul></div>",
            vec!["一", "二"],
        ),
        (
            "<table><tr id='n'><td>一</td><td>二</td></tr></table>",
            vec!["一二"],
        ),
        ("<dl id='n'><dt>一</dt><dd>二</dd></dl>", vec!["一二"]),
        (
            "<table><tr><td>1</td><td id='n'><p>一</p></td></tr></table>",
            vec!["一"],
        ),
        ("<h2 id='n'>一</h2><p>二</p>", vec!["一"]),
        ("<p id='あ&amp;い'>一</p>", vec![]),
    ] {
        let source = format!("<body>{source}</body>");
        assert_eq!(note("n", &source).unwrap_or_default(), expected, "{source}");
    }
    assert_eq!(
        note("あ&amp;い", "<body><p id='あ&amp;い'>一</p></body>").unwrap(),
        ["一"]
    );
}

#[test]
fn duplicate_ids_prefer_a_marked_note_and_never_the_reference_itself() {
    let source = format!(
        "<html {EPUB}><body><p>本文<a id='n' epub:type='noteref' href='#n'>1</a></p>\
         <h2 id='n'>見出し</h2><aside epub:type='footnote' id='n'>注</aside>\
         <aside epub:type='footnote' id='n'>後の注</aside></body></html>"
    );
    assert_eq!(note("n", &source).unwrap(), ["注"]);
    let plain = "<body><p id='n'>先</p><p id='n'>後</p></body>";
    assert_eq!(note("n", plain).unwrap(), ["先"]);
    // 普通のリンクから開くのは、注と明記された要素だけに限る。
    assert!(import("note='n' note-type='required'", plain).is_none());
    assert!(import("note='n' note-type='required'", &source).is_some());
    assert!(note("missing", plain).is_none());
    assert!(note("n", "<body><p id='n'>閉じていない</body>").is_none());
}

#[test]
fn note_keeps_image_numbers_of_the_chapter() {
    let source = "<body><p>本文<img src='a.png' width='8' height='8'/></p>\
        <ol><li id='n'>図<img src='b.png' width='8' height='8'/></li></ol></body>";
    assert_eq!(note("n", source).unwrap(), ["図img1"]);
    assert_eq!(import("note='n'", source).unwrap().assets.len(), 2);
}

#[test]
fn note_drops_pages_and_columns_but_keeps_the_writing_mode() {
    let source = "<body style='writing-mode:vertical-rl'><p id='n'>注</p></body>";
    let publication = import(
        "note='n' style='--pine-page-extent:300;font-size:20' sheet='body {column-count:2}'",
        source,
    )
    .unwrap();
    let style = &publication.sections[0].style;
    assert_eq!(style.typography.page_extent, None);
    assert_eq!(style.typography.columns, 1);
    assert_eq!(style.font_size, 20.);
    assert_eq!(
        style.writing_mode,
        pine_core::style::WritingMode::VerticalRl
    );
}

#[test]
fn probe_separates_note_references_from_other_links() {
    let source = format!(
        "<html {EPUB}><body><h2 id='h'>見出し</h2><p>あ<a id='r' epub:type='noteref' href='n.xhtml#n'>1</a>\
         <a role='doc-noteref' href='#n'>2</a><a data-pine-noteref='n'>3</a><a href='#h'>節</a></p>\
         <aside id='n' epub:type='footnote'><a href='#r'>戻る</a></aside></body></html>"
    );
    let at = |needle: &str| source[..source.find(needle).unwrap()].chars().count();
    let is_reference =
        |offset: usize| import(&format!("probe='noteref' at='{offset}'"), &source).is_some();
    assert!(is_reference(at("<a id='r'")));
    assert!(is_reference(at("<a role=")));
    assert!(is_reference(at("<a data-pine")));
    assert!(!is_reference(at("<a href='#h'")));
    assert!(!is_reference(at("<aside")));
    assert!(!is_reference(source.len() * 2));
    let is_backlink =
        |id: &str| import(&format!("probe='backlink' note='{id}'"), &source).is_some();
    assert!(is_backlink("r"));
    assert!(!is_backlink("h"));
    assert!(!is_backlink("n"));
    assert!(!is_backlink("missing"));
}
