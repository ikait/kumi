#[path = "support/epub.rs"]
mod support;

use kumi_core::epub::{limits, Epub, EpubError, EpubTocEntry, PageProgression};
use kumi_core::import::{DocumentAdapter, XhtmlAdapter};
use kumi_core::layout::{LayoutEngine, ViewportSpec};
use kumi_core::model::{Block, Inline};
use kumi_core::pagination::PaginatedBook;
use kumi_core::shaping::MockShaper;
use kumi_core::style::WritingMode;
use std::io::Cursor;
use support::*;

const ONE_PATH: &str = "OEBPS/text/一.xhtml";
const TWO_PATH: &str = "OEBPS/text/two.xhtml";
const COVER: &str = "OEBPS/image/cover.png";

fn open(book: &Book) -> Result<Epub, EpubError> {
    Epub::open(Cursor::new(book.zip()))
}

fn good(book: &Book) -> Epub {
    open(book).unwrap_or_else(|error| panic!("{error}"))
}

fn error<T>(result: Result<T, EpubError>) -> String {
    match result {
        Ok(_) => panic!("不正な本を受け付けた"),
        Err(error) => error.to_string(),
    }
}

/// 指定した場所の文字に当たる本文。
fn text_at(source: &str, offset: u32) -> String {
    source.chars().skip(offset as usize).take(3).collect()
}

#[test]
fn metadata_reading_order_and_toc_are_read() {
    let epub = good(&Book::default());
    let info = epub.metadata();
    assert_eq!(info.title.as_deref(), Some("雨の 停車場"));
    assert_eq!(info.creators, ["山田 灯", "佐藤 澪"]);
    assert_eq!(info.language.as_deref(), Some("ja"));
    assert_eq!(info.publisher.as_deref(), Some("松の木文庫"));
    assert_eq!(info.identifier.as_deref(), Some("urn:uuid:rain"));
    assert_eq!(info.modified.as_deref(), Some("2026-12-28T00:00:00Z"));
    assert_eq!(epub.page_progression(), PageProgression::Rtl);
    assert_eq!(epub.cover(), Some(COVER));
    let spine: Vec<_> = epub
        .spine()
        .iter()
        .map(|item| (item.path.as_str(), item.linear))
        .collect();
    assert_eq!(
        spine,
        [
            (ONE_PATH, true),
            (TWO_PATH, true),
            ("OEBPS/text/note.xhtml", false)
        ]
    );
    let entry = |title: &str, level, chapter: Option<&str>, fragment: Option<&str>| EpubTocEntry {
        title: title.into(),
        level,
        chapter: chapter.map(Into::into),
        fragment: fragment.map(Into::into),
    };
    assert_eq!(
        epub.toc(),
        [
            entry("第一章 始発の傘", 0, Some(ONE_PATH), None),
            entry("第二部", 0, None, None),
            entry("停車場", 1, Some(TWO_PATH), Some("station")),
            entry("外部の案内", 1, None, None),
        ]
    );
}

#[test]
fn css_order_matches_the_stylesheet_resolver() {
    let chapter = good(&Book::default()).chapter(ONE_PATH).unwrap();
    // DOCTYPE を除き、同じ CSS を既存の入口から渡した結果と比べる。
    let direct = XhtmlAdapter
        .import_with_stylesheets(&ONE.replace("<!DOCTYPE html>", ""), |href| {
            (href == "../style/book.css")
                .then(|| BASE_CSS.to_owned() + &BOOK_CSS[BOOK_CSS.find("body").unwrap()..])
        })
        .unwrap();
    let styles = |publication: &kumi_core::model::Publication| {
        let style = publication.sections[0].style.clone();
        let rules: Vec<_> = style.typography.block_rules.values().cloned().collect();
        (style.writing_mode, style.font_size, rules)
    };
    // 画像だけの段落は画像に置き換わるので、その段落の規則だけが減る。
    let (mode, size, mut expected) = styles(&direct);
    expected.remove(2);
    assert_eq!(styles(&chapter.publication), (mode, size, expected));
    assert_eq!(mode, WritingMode::VerticalRl);
    assert_eq!(size, 18.);
    let rules = &styles(&chapter.publication).2[1].concat();
    let position = |rule: &str| rules.rfind(rule).unwrap();
    assert!(position("#112233") > position("#445566"));
    assert!(position("text-indent: 1em") > position("text-indent: 2em"));
    assert_eq!(
        XhtmlAdapter.import(&chapter.xhtml).unwrap(),
        chapter.publication
    );
}

#[test]
fn images_keep_their_numbers_paths_and_aspect_ratio() {
    let epub = good(&Book::default());
    let chapter = epub.chapter(ONE_PATH).unwrap();
    let assets = &chapter.publication.assets;
    assert_eq!(chapter.images, [Some(COVER.into()), Some(COVER.into())]);
    let sizes: Vec<_> = assets
        .iter()
        .map(|asset| (asset.intrinsic_size.width, asset.intrinsic_size.height))
        .collect();
    assert_eq!(sizes, [(4., 2.), (20., 10.)]);
    // 画像だけの段落は紙面に合わせ、文中の画像は行の中に残す。
    let blocks = &chapter.publication.sections[0].blocks;
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Figure { asset_id, alt_text: Some(alt), .. } if asset_id.0 == 0 && alt == "雨の駅"
    )));
    assert!(blocks.iter().any(|block| matches!(
        block,
        Block::Paragraph { inlines, .. } if inlines.iter().any(|i| matches!(i, Inline::InlineImage { asset_id, .. } if asset_id.0 == 1))
    )));
    assert_eq!(epub.resource(COVER).unwrap(), PNG);

    // SVG に包まれた一枚の画像も表示し、本の外の画像は読まない。
    let chapter = epub.chapter(TWO_PATH).unwrap();
    assert_eq!(chapter.images, [Some(COVER.into()), None]);
    assert!(chapter.xhtml.contains("alt=\"地図\""));
    assert!(!chapter.xhtml.contains("outside"));

    // 参照されない場所の画像は番号を持たない。番号と一覧は同じ取り込みから作る。
    let book = Book::default().with(
        TWO_PATH,
        "<html><body><p>注<a role='doc-noteref' href='#n'><img src='no.png'/></a>と<img src='../image/cover.png' height='1'/>。</p></body></html>",
    );
    let chapter = good(&book).chapter(TWO_PATH).unwrap();
    assert_eq!(chapter.images, [Some(COVER.into())]);
    assert_eq!(chapter.publication.assets[0].intrinsic_size.width, 2.);
}

#[test]
fn links_and_fragments_lead_to_text_in_the_target_chapter() {
    let epub = good(&Book::default());
    let one = epub.chapter(ONE_PATH).unwrap();
    assert!(one.xhtml.contains("href=\"OEBPS/text/two.xhtml#station\""));
    assert!(one
        .xhtml
        .contains("href=\"https://example.org/a?b=1&amp;c=2\""));
    assert!(one.xhtml.contains("href=\"OEBPS/text/一.xhtml#picture\""));
    assert_eq!(text_at(&one.xhtml, one.anchors["top"]), "始発の");
    assert_eq!(text_at(&one.xhtml, one.anchors["picture"]), "<im");

    let link = epub.link("OEBPS/text/two.xhtml#station").unwrap();
    assert_eq!(link, (TWO_PATH.into(), Some("station".into())));
    let two = epub.chapter(&link.0).unwrap();
    assert_eq!(text_at(&two.xhtml, two.anchors["station"]), "停車場");
    // 章末の空の目印は、最後の内容を指す。
    assert_eq!(text_at(&two.xhtml, two.anchors["end"]), "<im");
    for target in [
        "https://example.org/",
        "OEBPS/nav.xhtml",
        "../OEBPS/text/two.xhtml",
    ] {
        assert_eq!(epub.link(target), None);
    }
}

#[test]
fn unwrapped_pictures_keep_every_anchor() {
    let book = Book::default().with(
        TWO_PATH,
        "<html><body><p>前</p>\
         <p id='outer'><span id='wrap'><img id='picture' src='../image/cover.png'/></span>\
         <span id='second'><svg id='svg'><g id='group'><image id='inner' href='../image/cover.png'/></g></svg></span>\
         <span id='after'/></p><p>後</p></body></html>",
    );
    let chapter = good(&book).chapter(TWO_PATH).unwrap();
    let pictures: Vec<_> = chapter
        .xhtml
        .match_indices("<img")
        .map(|(at, _)| chapter.xhtml[..at].chars().count() as u32)
        .collect();
    assert_eq!(pictures.len(), 2);
    for (ids, picture) in [
        (&["outer", "wrap", "picture"][..], pictures[0]),
        (&["second", "svg", "group", "inner", "after"], pictures[1]),
    ] {
        for id in ids {
            assert_eq!(chapter.anchors.get(*id), Some(&picture), "{id}");
        }
    }
}

#[test]
fn chapters_can_be_laid_out_as_one_book() {
    let epub = good(&Book::default());
    let chapters: Vec<_> = epub
        .spine()
        .iter()
        .map(|item| epub.chapter(&item.path).unwrap().publication)
        .collect();
    let viewport = ViewportSpec {
        width: 200.,
        height: 200.,
    };
    let book = PaginatedBook::layout(
        &LayoutEngine::new(MockShaper::new(16.)),
        &chapters,
        viewport,
    )
    .unwrap();
    assert!(book.page_count() >= 3);
    let anchor = epub.chapter(TWO_PATH).unwrap().anchors["station"];
    let page = book.page_at(1, anchor).unwrap();
    assert_eq!(book.address(page).unwrap().chapter, 1);
}

#[test]
fn malformed_archives_are_rejected() {
    let reject = |bytes: Vec<u8>, message: &str| {
        let text = error(Epub::open(Cursor::new(bytes)));
        assert!(text.contains(message), "{text} / {message}");
    };
    let zip = Book::default().zip();
    reject(Vec::new(), "終端がない");
    reject(b"not a zip file, but long enough".to_vec(), "終端がない");
    reject(zip[..zip.len() - 1].to_vec(), "終端がない");
    let end = zip.len() - 22;
    let patched = |at: usize, bytes: &[u8]| {
        let mut zip = zip.clone();
        zip[at..at + bytes.len()].copy_from_slice(bytes);
        zip
    };
    let start = u32::from_le_bytes(zip[end + 16..end + 20].try_into().unwrap()) as usize;
    reject(patched(end + 16, &[0xf0; 4]), "一覧の位置");
    reject(patched(end + 4, &[1]), "分割された");
    reject(patched(end + 8, &[1, 0, 1, 0]), "余分な内容");
    reject(patched(end + 8, &[99, 0, 99, 0]), "ZIP の一覧");
    reject(patched(end + 8, &[0xff; 4]), "ZIP64");
    reject(patched(start + 10, &[12]), "圧縮方式 12");
    reject(patched(start, b"XX"), "ZIP の一覧");
    // 二つ目の項目の位置を先頭に重ねる。
    let second = start + 46 + "mimetype".len();
    reject(patched(second + 42, &[0; 4]), "重なっている");

    // 途中のどこが壊れても、エラーか正常な結果になり、異常終了しない。
    for at in 0..zip.len() {
        let mut zip = zip.clone();
        zip[at] ^= 0x55;
        if let Ok(epub) = Epub::open(Cursor::new(zip)) {
            for item in epub.spine() {
                let _ = epub.chapter(&item.path);
            }
            let _ = epub.resource(COVER);
        }
    }
}

#[test]
fn contents_that_differ_from_the_directory_are_rejected() {
    for (declared, deflate) in [(1, true), (99_999, true)] {
        let mut book = Book::default();
        let file = book.set(COVER, PNG);
        (file.declared, file.deflate) = (Some(declared), deflate);
        let text = error(good(&book).resource(COVER));
        assert!(
            text.contains("展開できない") || text.contains("一致しない"),
            "{text}"
        );
    }
    let find = |zip: &[u8], bytes: &[u8]| {
        zip.windows(bytes.len())
            .position(|part| part == bytes)
            .unwrap()
    };
    let mut book = Book::default();
    book.set(COVER, PNG).deflate = false;
    let zip = book.zip();
    for (needle, value) in [(&b"IDAT"[..], b'X'), (&b"cover.png\x89PNG"[..], b'X')] {
        let mut zip = zip.clone();
        let at = find(&zip, needle);
        zip[at] = value;
        let text = error(Epub::open(Cursor::new(zip)).unwrap().resource(COVER));
        assert!(text.contains("一致しない"), "{text}");
    }
}

#[test]
fn unsafe_and_duplicate_names_are_rejected() {
    for name in [
        "../evil",
        "/etc/passwd",
        "a/../../b",
        "a\\b",
        "C:/b",
        "a//b",
    ] {
        let text = error(open(&Book::default().with(name, "x")));
        assert!(text.contains("使えないファイル名"), "{name}: {text}");
    }
    let mut book = Book::default();
    book.set("folder/", "");
    book.set("OEBPS/IMAGE/cover.png", "大文字だけ違う名前は別のファイル");
    good(&book);
    book.set("bad", "").name = vec![0x83, 0x65];
    assert!(error(open(&book)).contains("UTF-8 ではない"));

    let mut book = Book::default();
    let copy = book.0[2].clone();
    book.0.push(copy);
    assert!(error(open(&book)).contains("ファイル名の重複"));
}

#[test]
fn oversized_books_are_rejected_before_expansion() {
    struct Huge;
    impl std::io::Read for Huge {
        fn read(&mut self, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("大きすぎるファイルを読んだ")
        }
    }
    impl std::io::Seek for Huge {
        fn seek(&mut self, _: std::io::SeekFrom) -> std::io::Result<u64> {
            Ok(limits::MAX_ARCHIVE + 1)
        }
    }
    assert!(error(Epub::open(Huge)).contains("EPUB ファイル"));

    // 展開後を小さく偽った、縮まない大きなデータ。
    let mut seed = 1u32;
    let noise: Vec<u8> = (0..limits::MAX_TEXT + limits::MAX_TEXT / 4)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    let mut book = Book::default();
    book.set("META-INF/container.xml", noise).declared = Some(10);
    assert!(matches!(open(&book), Err(EpubError::TooLarge(_))));

    let mut book = Book::default();
    for n in book.0.len()..limits::MAX_FILES {
        book.0.push(ZipFile {
            name: format!("f{n}").into(),
            data: Vec::new(),
            deflate: false,
            declared: None,
            flags: 0,
        });
    }
    good(&book);
    book.set("one-more", "");
    assert!(error(open(&book)).contains("ファイル数"));

    let mut book = Book::default();
    book.set(&"n".repeat(limits::MAX_NAME), "");
    good(&book);
    book.set(&"n".repeat(limits::MAX_NAME + 1), "");
    assert!(error(open(&book)).contains("ファイル名の長さ"));

    let mut book = Book::default();
    for n in 0..17 {
        book.set(&format!("bomb{n}"), "").declared = Some(64 << 20);
    }
    assert!(error(open(&book)).contains("展開後の合計"));

    let mut book = Book::default();
    book.set(COVER, PNG).declared = Some(limits::MAX_RESOURCE + 1);
    assert!(error(good(&book).resource(COVER)).contains("画像などのファイル"));

    let book = Book::default().with(TWO_PATH, " ".repeat(limits::MAX_TEXT as usize + 1));
    assert!(error(good(&book).chapter(TWO_PATH)).contains("文書"));
    let book = Book::default().with(
        "OEBPS/style/book.css",
        "p{}".repeat(limits::MAX_CSS / 3 + 1),
    );
    assert!(error(good(&book).chapter(ONE_PATH)).contains("CSS の合計"));

    // 短いリンクや画像でも、章のある長い位置を補うと元の章よりはるかに大きくなる。
    let folder = "n".repeat(900);
    let long = format!("text/{folder}/two.xhtml");
    let path = format!("OEBPS/{long}");
    let count = limits::MAX_REFERENCES / path.len();
    for body in ["<a href='#a'>x</a>", "<p><img src='i.png'/></p>"].map(|tag| tag.repeat(count)) {
        let chapter = |body: &str| format!("<html><body>{body}</body></html>");
        let book = Book::default()
            .replace("OEBPS/book.opf", "text/two.xhtml", &long)
            .with(&format!("OEBPS/text/{folder}/i.png"), PNG)
            .with(&path, chapter(&body));
        assert!(error(good(&book).chapter(&path)).contains("画像とリンクの参照"));
        let book = book.with(&path, chapter("<a href='#a'>x</a>"));
        good(&book).chapter(&path).unwrap();
    }
}

#[test]
fn entities_and_deep_nesting_are_rejected() {
    let bomb = r#"<!DOCTYPE html [<!ENTITY a "雨"><!ENTITY b "&a;&a;"><!ENTITY c "&b;&c;">]>"#;
    for name in [
        "META-INF/container.xml",
        "OEBPS/book.opf",
        "OEBPS/nav.xhtml",
    ] {
        let book = Book::default().with(name, format!("{bomb}<a>&c;</a>"));
        assert!(error(open(&book)).contains("DTD の宣言"), "{name}");
    }
    let chapter = |text: String| good(&Book::default().with(TWO_PATH, text)).chapter(TWO_PATH);
    assert!(error(chapter(format!("{bomb}<html><body>&c;</body></html>"))).contains("DTD の宣言"));
    let external = "<!DOCTYPE html SYSTEM \"file:///etc/passwd\"><html><body>&x;</body></html>";
    assert!(error(chapter(external.into())).contains("XML"));
    let nested = |n: usize| {
        let (open, close) = ("<span>".repeat(n), "</span>".repeat(n));
        format!("<html><body><p>{open}雨{close}</p></body></html>")
    };
    assert!(error(chapter(nested(98))).contains("入れ子"));
    // 上限までの入れ子は、iOS の背景スレッドと同じ小さなスタックで組版まで終わる。
    let source = nested(97);
    std::thread::Builder::new()
        .stack_size(512 << 10)
        .spawn(move || {
            let book = good(&Book::default().with(TWO_PATH, source));
            let publication = book.chapter(TWO_PATH).unwrap().publication;
            let viewport = ViewportSpec {
                width: 100.,
                height: 100.,
            };
            PaginatedBook::layout(
                &LayoutEngine::new(MockShaper::new(16.)),
                &[publication],
                viewport,
            )
            .unwrap();
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn circular_references_are_rejected() {
    let base = "OEBPS/style/base.css";
    let book = Book::default().with(base, "@import 'book.css';");
    assert!(error(good(&book).chapter(ONE_PATH)).contains("@import の循環"));
    // 循環がなくても、二回ずつの読み込みを重ねれば読む回数は倍々に増える。
    let mut book = Book::default();
    for n in 0..20 {
        let css = format!("@import 's{}.css'; @import 's{0}.css';", n + 1);
        book.set(&format!("OEBPS/style/s{n}.css"), css);
    }
    book.set("OEBPS/style/book.css", "@import 's0.css';");
    assert!(error(good(&book).chapter(ONE_PATH)).contains("CSS の数"));

    let opf = "OEBPS/book.opf";
    let item = r#"<item id="two" href="text/two.xhtml" media-type="application/xhtml+xml"/>"#;
    let svg = |fallback: &str| {
        format!(
            r#"<item id="two" href="image/a.svg" media-type="image/svg+xml" fallback="b"/>
               <item id="b" href="image/b.svg" media-type="image/svg+xml" {fallback}/>
               <item id="c" href="text/two.xhtml" media-type="application/xhtml+xml"/>"#
        )
    };
    let with = |fallback: &str| Book::default().replace(opf, item, &svg(fallback));
    assert_eq!(good(&with("fallback='c'")).spine()[1].path, TWO_PATH);
    assert!(error(open(&with("fallback='two'"))).contains("fallback の循環"));
    assert!(error(open(&with(""))).contains("XHTML ではない章"));
}

#[test]
fn broken_and_unsupported_packages_are_rejected() {
    let opf = "OEBPS/book.opf";
    for (from, to, message) in [
        ("version=\"3.0\"", "version=\"2.0\"", "バージョン"),
        ("text/two.xhtml", "../../two.xhtml", "本の外を指す"),
        ("text/two.xhtml", "text/lost.xhtml", "章のファイルがない"),
        ("idref=\"two\"", "idref=\"one\"", "章の重複"),
        ("idref=\"two\"", "idref=\"none\"", "manifest にない"),
        ("id=\"two\"", "id=\"one\"", "id の重複"),
        ("<itemref ", "<other ", "章がない"),
        (
            "<meta refines",
            "<meta property=\"rendition:layout\">pre-paginated</meta><meta refines",
            "固定レイアウト",
        ),
        ("</package>", "", "XML"),
    ] {
        let text = error(open(&Book::default().replace(opf, from, to)));
        assert!(text.contains(message), "{text} / {message}");
    }
    let container = "META-INF/container.xml";
    let outside = Book::default().replace(container, "OEBPS/book.opf", "../book.opf");
    assert!(error(open(&outside)).contains("OPF の位置"));
    let mut missing = Book::default();
    missing.0.retain(|file| file.name != container.as_bytes());
    assert!(error(open(&missing)).contains("container.xml がない"));

    // 目次がなくても本文は開ける。
    let book = Book::default().replace(opf, "properties=\"nav\"", "");
    assert!(good(&book).toc().is_empty());
    let epub = good(&Book::default());
    assert!(matches!(
        epub.chapter("OEBPS/nav.xhtml"),
        Err(EpubError::NotFound(_))
    ));
    assert!(matches!(epub.resource("none"), Err(EpubError::NotFound(_))));
}

#[test]
fn encrypted_books_are_rejected_but_obfuscated_fonts_are_ignored() {
    let encryption = |algorithm: &str, path: &str| {
        let xml = format!(
            r#"<encryption xmlns="urn:oasis:names:tc:opendocument:xmlns:container"
              xmlns:e="http://www.w3.org/2001/04/xmlenc#"><e:EncryptedData>
              <e:EncryptionMethod Algorithm="{algorithm}"/>
              <e:CipherData><e:CipherReference URI="{path}"/></e:CipherData>
            </e:EncryptedData></encryption>"#
        );
        Book::default()
            .with("META-INF/encryption.xml", xml)
            .with("OEBPS/font/a.otf", "font")
    };
    let aes = encryption("http://www.w3.org/2001/04/xmlenc#aes256-cbc", TWO_PATH);
    assert!(matches!(open(&aes), Err(EpubError::Encrypted(_))));
    let font = good(&encryption(
        "http://www.idpf.org/2008/embedding",
        "OEBPS/font/a.otf",
    ));
    font.chapter(ONE_PATH).unwrap();
    assert!(matches!(
        font.resource("OEBPS/font/a.otf"),
        Err(EpubError::Encrypted(_))
    ));
    let mut zip = Book::default();
    zip.set(COVER, PNG).flags |= 1;
    assert!(matches!(open(&zip), Err(EpubError::Encrypted(_))));
}

#[test]
fn huge_images_are_not_offered_for_decoding() {
    let mut png = PNG.to_vec();
    png[16..24].copy_from_slice(&[0, 0, 0x40, 0, 0, 0, 0x20, 0]);
    let chapter = good(&Book::default().with(COVER, png))
        .chapter(TWO_PATH)
        .unwrap();
    assert_eq!(chapter.images, [None, None]);
}

#[test]
fn common_markup_does_not_stop_the_whole_book() {
    let body = "<body><p><a id='page1'/>前<a id='x'>目印</a></p><hr/><p><br/></p><p/>\
        <p><a href='two.xhtml'>外<a href='#x'>内</a></a>\
        <a epub:type='noteref' href='#n'>注一</a></p>\
        <table><tr><td>長い表の一行は紙面に収まらない</td><td>二</td><td>三</td></tr></table>\
        <aside epub:type='footnote' id='n'><p>注の本文</p></aside></body>";
    let source = format!("<html xmlns:epub='http://www.idpf.org/2007/ops'>{body}</html>");
    let epub = good(&Book::default().with(TWO_PATH, source));
    let chapter = epub.chapter(TWO_PATH).unwrap();
    assert_eq!(text_at(&chapter.xhtml, chapter.anchors["page1"]), "前<s");
    let viewport = ViewportSpec {
        width: 60.,
        height: 60.,
    };
    let engine = LayoutEngine::new(MockShaper::new(16.));
    let pages = engine
        .layout_chapter_pages(&chapter.publication, viewport)
        .unwrap();
    assert!(pages.sources.len() > 3);
    let layout = engine
        .layout_publication(&chapter.publication, viewport)
        .unwrap();
    let text: String = layout
        .chunks
        .iter()
        .flat_map(|chunk| &chunk.items)
        .filter_map(|item| match item {
            kumi_core::display_list::DisplayItem::TextRun { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    for part in ["前", "目印", "外内", "三", "注の本文"] {
        assert!(text.contains(part), "{part}: {text}");
    }
}

#[test]
fn costly_selectors_stop_before_they_block_the_reader() {
    let paragraphs = "<p>雨</p>".repeat(40_000);
    let long_class = format!("<div class='{}'>{paragraphs}</div>", "x ".repeat(500_000));
    let deep = format!("{}{paragraphs}{}", "<div>".repeat(90), "</div>".repeat(90));
    for (name, css, body) in [
        // 一つの規則に大量のセレクタを並べる。
        (
            "selectors",
            "i,".repeat(400_000) + "b{color:#111111}",
            paragraphs.clone(),
        ),
        // 区切りのない長いセレクタと、長い class の走査。
        (
            "long selector",
            "i".repeat(900_000) + "{color:#111111}",
            paragraphs.clone(),
        ),
        (
            "long class",
            ".a p,".repeat(100_000) + "b{color:#111111}",
            long_class,
        ),
        // 一つのセレクタの多数の条件で、長い class を走査し続ける。
        (
            "compound selector",
            ".a".repeat(100_000) + "{color:#111111}",
            format!("<p class='{}a'>雨</p>", "x ".repeat(450_000)),
        ),
        // 見つからない祖先を、段落ごとに根まで探す。
        (
            "ancestors",
            "i p,".repeat(200_000) + "b{color:#111111}",
            deep,
        ),
        // 値を持たない宣言を大量に並べる。
        (
            "declarations",
            format!("p{{{}}}", ";".repeat(900_000)),
            paragraphs,
        ),
    ] {
        let book = Book::default().with(
            TWO_PATH,
            format!("<html><head><style>{css}</style></head><body>{body}</body></html>"),
        );
        let start = std::time::Instant::now();
        let text = error(good(&book).chapter(TWO_PATH));
        println!("{name}: {:?}", start.elapsed());
        assert!(text.contains("too many style rules"), "{name}: {text}");
    }
    // 本文の要素だけで上限に達し、段落がない章も、書式を欠いたまま成功にしない。
    let (css, class) = (".a".repeat(100_000), "x ".repeat(450_000));
    let book = Book::default().with(
        TWO_PATH,
        format!("<html><head><style>{css}{{color:#111111}}</style></head><body class='{class}a'><hr/></body></html>"),
    );
    assert!(error(good(&book).chapter(TWO_PATH)).contains("too many style rules"));
    // 多めの CSS と段落を持つ本は、上限に届かない。
    let css: String = (0..1_000)
        .map(|n| format!(".c{n},p.d{n}{{color:#111111}}"))
        .collect();
    let book = Book::default().with(
        TWO_PATH,
        format!(
            "<html><head><style>{css}</style></head><body>{}</body></html>",
            "<p class='c1 c2'>雨</p>".repeat(20_000)
        ),
    );
    good(&book).chapter(TWO_PATH).unwrap();
}
