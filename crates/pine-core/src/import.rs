use crate::error::{PineCoreError, Result};
use crate::geometry::Size;
use crate::model::{Asset, AssetKind, Block, Inline, ListItem, Publication, Section};
use crate::source::{AssetId, SectionId, SourceRange};
use crate::style::ResolvedStyle;
use crate::stylesheet::{declarations, sheet, text_scale};

mod table;
use table::xhtml_table;

/// 段落ごとに保持する書式の合計。短い文書でも、大量の CSS と段落を掛け合わせるとメモリーを
/// 使い切るため、実際の書籍に十分な値で止める。
const MAX_RULE_BYTES: usize = 64 << 20;

/// XML の解析と文中要素の取り込みは要素の深さだけ再帰する。スタックの小さい
/// スレッドでも異常終了しないよう、書籍の本文に必要な深さを十分に超える値で止める。
const MAX_ELEMENT_DEPTH: usize = 128;

pub trait DocumentAdapter {
    fn import(&self, input: &str) -> Result<Publication>;
}

#[derive(Debug, Default, Clone, Copy)]
pub struct PlainTextAdapter;

impl DocumentAdapter for PlainTextAdapter {
    fn import(&self, input: &str) -> Result<Publication> {
        Ok(publication_from_blocks(plain_text_blocks(input)))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct MarkdownAdapter;

impl DocumentAdapter for MarkdownAdapter {
    fn import(&self, input: &str) -> Result<Publication> {
        let (blocks, title) = markdown_blocks(input);
        Ok(Publication::new(vec![Section {
            id: SectionId(0),
            title,
            blocks,
            style: ResolvedStyle::default(),
        }]))
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct XhtmlAdapter;

impl DocumentAdapter for XhtmlAdapter {
    fn import(&self, input: &str) -> Result<Publication> {
        // XML の文字制約を本文に適用しないため、自己終了タグの設定だけを解析する。
        // 設定値の > はホストがエスケープする。続く原文には文字参照の復号も
        // 改行の正規化も行わず、元の形式の取り込み処理に一度だけ渡す。
        if input.starts_with("<pine-source ") {
            let end = input
                .find("/>")
                .ok_or_else(|| PineCoreError::Import("missing style header".into()))?
                + 2;
            let (header, source) = input.split_at(end);
            let doc = parse_xml(header)?;
            let root = doc.root_element();
            let mut book = match root.attribute("format") {
                Some("text") => PlainTextAdapter.import(source)?,
                Some("markdown") => MarkdownAdapter.import(source)?,
                Some("xhtml") => {
                    if matches!(root.attribute("probe"), Some("noteref" | "backlink")) {
                        return probe_note(root, source);
                    }
                    xhtml_publication(
                        source,
                        root.attribute("sheet").unwrap_or_default(),
                        &|_| None,
                        root.attribute("note")
                            .map(|id| (id, root.attribute("note-type") == Some("required"))),
                    )?
                }
                _ => return Err(PineCoreError::Import("unsupported input format".into())),
            };
            for section in &mut book.sections {
                if let Some(css) = root
                    .attribute("sheet")
                    .filter(|_| root.attribute("format") != Some("xhtml"))
                {
                    sheet(&mut section.style, css);
                }
                if let Some(values) = root.attribute("style") {
                    declarations(&mut section.style, values);
                }
                // 注の画面は一つの短い本文として送るため、紙面の区切りと段組は引き継がない。
                if root.attribute("note").is_some() {
                    section.style.typography.page_extent = None;
                    section.style.typography.columns = 1;
                }
                if let Some(scale) = root
                    .attribute("text-sizes")
                    .and_then(|table| text_scale(table, section.style.font_size))
                {
                    section.style.typography.text_scale = scale;
                }
            }
            // 方向判定時は表の最小幅やページ寸法に依存しない一文字の結果だけを返す。
            // 通常の組版と同じカスケードを適用し、本文の描画やフォント計測は行わない。
            if root.attribute("probe") == Some("writing-mode") {
                let mut probe = PlainTextAdapter.import("文")?;
                probe.sections[0].style.writing_mode = book.sections[0].style.writing_mode;
                return Ok(probe);
            }
            return Ok(book);
        }
        xhtml_publication(input, "", &|_| None, None)
    }
}

/// 注の参照と戻り先を見分ける。当てはまれば一文字の本文、違えばエラーを返す。
///
/// 組版の入口だけで答えを返せるので、判定のための C 関数を増やさずに済む。
fn probe_note(header: roxmltree::Node<'_, '_>, source: &str) -> Result<Publication> {
    let document = parse_xml(source)?;
    let root = document.root_element();
    let matched = if header.attribute("probe") == Some("noteref") {
        header
            .attribute("at")
            .and_then(|at| at.parse().ok())
            .is_some_and(|at| crate::note::is_reference_at(root, source, at))
    } else {
        header
            .attribute("note")
            .is_some_and(|id| crate::note::contains_reference(root, id))
    };
    if !matched {
        return Err(PineCoreError::Import("not a note reference".into()));
    }
    PlainTextAdapter.import("文")
}

fn publication_from_blocks(blocks: Vec<Block>) -> Publication {
    Publication::new(vec![Section {
        id: SectionId(0),
        title: None,
        blocks,
        style: ResolvedStyle::default(),
    }])
}

fn plain_text_blocks(input: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    let mut current = ParagraphBuilder::default();
    let mut cursor = 0u32;

    for segment in input.split_inclusive('\n') {
        let line = strip_line_ending(segment);
        let line_start = cursor;
        let line_end = line_start + line.chars().count() as u32;

        if line.trim().is_empty() {
            current.flush_into(&mut blocks);
        } else {
            current.push_line(line, SourceRange::new(line_start, line_end));
        }

        cursor += segment.chars().count() as u32;
    }

    current.flush_into(&mut blocks);

    blocks
}

impl XhtmlAdapter {
    /// link の href に対応する CSS を呼び出し側で解決する。ネットワークやファイルにはアクセスしない。
    pub fn import_with_stylesheets(
        &self,
        input: &str,
        resolve: impl Fn(&str) -> Option<String>,
    ) -> Result<Publication> {
        xhtml_publication(input, "", &resolve, None)
    }

    /// 画像番号の順に並べた src も返す。別の走査で番号を数え直すと、取り込まない画像の分だけずれるため。
    pub(crate) fn import_with_image_sources(
        &self,
        input: &str,
    ) -> Result<(Publication, Vec<String>)> {
        xhtml_publication_and_sources(input, "", &|_| None, None)
    }
}

fn parse_xml(input: &str) -> Result<roxmltree::Document<'_>> {
    if exceeds_element_depth(input) {
        return Err(PineCoreError::Import("elements nested too deeply".into()));
    }
    roxmltree::Document::parse(input).map_err(|e| PineCoreError::Import(e.to_string()))
}

/// 解析器が再帰する前に深さを調べる。整形式でない入力は解析器がその位置で止まるため、
/// ここでは開始タグと終了タグを数えるだけでよい。
fn exceeds_element_depth(input: &str) -> bool {
    let mut rest = input;
    let mut depth = 0usize;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let skip = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")]
            .into_iter()
            .find(|(open, _)| rest.starts_with(open));
        let end = if let Some((open, close)) = skip {
            rest[open.len()..]
                .find(close)
                .map(|i| open.len() + i + close.len())
        } else {
            // 属性値の中の > はタグの終わりではない。
            let mut quote = None;
            rest.bytes()
                .position(|b| {
                    match quote {
                        Some(q) if q == b => quote = None,
                        None if matches!(b, b'"' | b'\'') => quote = Some(b),
                        _ => {}
                    }
                    quote.is_none() && b == b'>'
                })
                .map(|i| i + 1)
        };
        let Some(end) = end else {
            return false;
        };
        let tag = &rest[..end];
        if tag.starts_with("</") {
            depth = depth.saturating_sub(1);
        } else if !tag.starts_with("<!") && !tag.starts_with("<?") && !tag.ends_with("/>") {
            depth += 1;
            if depth > MAX_ELEMENT_DEPTH {
                return true;
            }
        }
        rest = &rest[end..];
    }
    false
}

fn xhtml_publication(
    input: &str,
    override_css: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
    note: Option<(&str, bool)>,
) -> Result<Publication> {
    xhtml_publication_and_sources(input, override_css, resolve, note).map(|(book, _)| book)
}

fn xhtml_publication_and_sources(
    input: &str,
    override_css: &str,
    resolve: &dyn Fn(&str) -> Option<String>,
    note: Option<(&str, bool)>,
) -> Result<(Publication, Vec<String>)> {
    let document = parse_xml(input)?;
    let input = &SourceText::new(input);
    let root = document.root_element();
    let body = root
        .descendants()
        .find(|node| node.is_element() && node.tag_name().name().eq_ignore_ascii_case("body"))
        .unwrap_or(root);
    let mut style = ResolvedStyle::default();
    let mut cascade = crate::stylesheet::Cascade::default();
    for node in root.descendants().filter(|n| n.is_element()) {
        if node.has_tag_name("style") {
            cascade.extend(node.text().unwrap_or_default());
        } else if node.has_tag_name("link")
            && node.attribute("rel").is_some_and(|r| {
                r.split_whitespace()
                    .any(|s| s.eq_ignore_ascii_case("stylesheet"))
            })
        {
            if let Some(css) = node.attribute("href").and_then(resolve) {
                cascade.extend(&css);
            }
        }
    }
    for node in [root, body].into_iter().skip(usize::from(root == body)) {
        declarations(&mut style, &cascade.rules(node));
        if let Some(mode) = node
            .attribute("data-pine-writing-mode")
            .filter(|m| !m.contains(';'))
        {
            declarations(&mut style, &format!("writing-mode:{mode}"));
        }
    }
    for (name, prop) in [
        ("data-pine-font-size", "font-size"),
        ("data-pine-line-spacing", "line-height"),
    ] {
        if let Some(n) = body.attribute(name).and_then(|x| x.parse::<f32>().ok()) {
            declarations(&mut style, &format!("{prop}:{n}"));
        }
    }
    if !override_css.is_empty() {
        let mut host = crate::stylesheet::Cascade::default();
        host.extend(override_css);
        for node in [root, body].into_iter().skip(usize::from(root == body)) {
            declarations(&mut style, &host.matched(node));
        }
        cascade.extend(override_css);
    }
    // 段落のない章では、後の確認まで届かない。
    if cascade.exhausted() {
        return Err(PineCoreError::Import("too many style rules".into()));
    }
    // 別の章を順に探す場合に、注のない章の本文まで取り込まない。
    let note = note
        .map(|(id, typed)| {
            crate::note::find(body, id, typed)
                .ok_or_else(|| PineCoreError::Import("note not found".into()))
        })
        .transpose()?;
    let mut context = XhtmlImportContext::default();
    let (mut blocks, mut title) =
        xhtml_blocks(body, body, input, &cascade, &mut style, &mut context)?;
    if let Some(note) = note {
        // 画像の番号は章の先頭から数えるため、章全体を取り込んだ後で注だけを組み直す。
        (blocks, title) = xhtml_blocks(note, body, input, &cascade, &mut style, &mut context)?;
        // 表の行や定義リストの全体は単独の段落にならない。文字を落とさないよう一つにまとめる。
        if blocks.is_empty() {
            let inlines = xhtml_inlines(note, input, &mut context);
            if inlines.is_empty() {
                return Err(PineCoreError::Import("note is empty".into()));
            }
            blocks.push(Block::Paragraph {
                inlines,
                source: node_source(note, input),
            });
        }
    }

    let mut publication = Publication::new(vec![Section {
        id: SectionId(0),
        title,
        blocks,
        style,
    }]);
    publication.assets = context.assets;
    Ok((publication, context.sources))
}

/// `scope` の内側の本文を取り込む。`scope` が注の要素なら、その要素自体も本文に含める。
fn xhtml_blocks(
    scope: roxmltree::Node<'_, '_>,
    body: roxmltree::Node<'_, '_>,
    input: &SourceText,
    cascade: &crate::stylesheet::Cascade,
    style: &mut ResolvedStyle,
    context: &mut XhtmlImportContext,
) -> Result<(Vec<Block>, Option<String>)> {
    let mut blocks = Vec::new();
    let mut title = None;

    let footnote = |n: roxmltree::Node<'_, '_>| {
        n.has_tag_name("aside")
            && (n.attribute("role") == Some("doc-footnote")
                || n.attribute(("http://www.idpf.org/2007/ops", "type"))
                    .is_some_and(|v| v.split_whitespace().any(|s| s == "footnote")))
    };
    let container = |n: roxmltree::Node<'_, '_>| {
        matches!(
            n.tag_name().name(),
            "div"
                | "section"
                | "article"
                | "main"
                | "header"
                | "footer"
                | "nav"
                | "aside"
                | "blockquote"
                | "figure"
                | "address"
        )
    };
    let mut consumed_until = 0;
    // 同じ祖先を持つ段落が続くため、照合の結果を使い回す。
    let mut matched = std::collections::HashMap::new();
    let mut rule_bytes = 0;
    for child in scope
        .descendants()
        .skip(usize::from(scope == body))
        .filter(roxmltree::Node::is_element)
    {
        // リンク内の画像などを含む段落は子孫まで一緒に取り込む。子の figcaption を二度組まない。
        if child.range().start < consumed_until {
            continue;
        }
        if child != scope
            && !child
                .ancestors()
                .skip(1)
                .take_while(|n| *n != scope)
                .all(|n| container(n) && !footnote(n))
        {
            continue;
        }
        let leaf = (child == scope && scope != body && crate::note::is_single_paragraph(child))
            || container(child)
                && !child.children().any(|n| {
                    n.is_element()
                        && (container(n)
                            || matches!(
                                n.tag_name().name(),
                                "p" | "ul" | "ol" | "img" | "table" | "hr"
                            )
                            || heading_level(n.tag_name().name()).is_some())
                });
        if leaf {
            consumed_until = child.range().end;
        }
        if heading_level(child.tag_name().name()).is_some()
            || child.has_tag_name("p")
            || leaf
            || child.has_tag_name("figcaption")
        {
            let mut chain = Vec::new();
            for node in child.ancestors().take_while(|n| *n != body) {
                let rules = matched
                    .entry(node.id())
                    .or_insert_with(|| cascade.rules(node));
                rule_bytes += rules.len();
                chain.push(rules.clone());
            }
            if cascade.exhausted() || rule_bytes > MAX_RULE_BYTES {
                return Err(PineCoreError::Import("too many style rules".into()));
            }
            if chain.iter().any(|css| !css.is_empty()) {
                chain.reverse();
                style
                    .typography
                    .block_rules
                    .insert(node_source(child, input).start, chain);
            }
        }
        let name = child.tag_name().name();
        if let Some(level) = heading_level(name) {
            let inlines = xhtml_inlines(child, input, context);
            let heading_text = inline_plain_text(&inlines);
            if title.is_none() && level == 1 {
                title = Some(heading_text);
            }
            blocks.push(Block::Heading {
                level,
                inlines,
                source: node_source(child, input),
            });
        } else if footnote(child) && (child != scope || leaf) {
            blocks.push(Block::NoteBlock {
                inlines: xhtml_inlines(child, input, context),
                source: node_source(child, input),
            });
        } else if child.has_tag_name("table") {
            blocks.extend(xhtml_table(child, input, context, 1));
        } else if name.eq_ignore_ascii_case("p") || leaf || name == "figcaption" {
            blocks.push(Block::Paragraph {
                inlines: xhtml_inlines(child, input, context),
                source: node_source(child, input),
            });
        } else if name.eq_ignore_ascii_case("hr") {
            blocks.push(Block::Separator {
                source: node_source(child, input),
            });
        } else if name.eq_ignore_ascii_case("img") {
            let asset_id = context.push_image_asset(child);
            blocks.push(Block::Figure {
                asset_id,
                caption: None,
                alt_text: alt_text(child),
                source: node_source(child, input),
            });
        } else if name.eq_ignore_ascii_case("ul") || name == "ol" {
            let items = child
                .children()
                .filter(|node| {
                    node.is_element() && node.tag_name().name().eq_ignore_ascii_case("li")
                })
                .map(|item| {
                    let source = node_source(item, input);
                    ListItem {
                        blocks: vec![Block::Paragraph {
                            inlines: xhtml_inlines(item, input, context),
                            source,
                        }],
                        source,
                    }
                })
                .collect();
            blocks.push(Block::List {
                items,
                source: node_source(child, input),
            });
        }
    }

    Ok((blocks, title))
}

fn heading_level(name: &str) -> Option<u8> {
    let rest = name.strip_prefix('h')?;
    let level = rest.parse::<u8>().ok()?;
    (1..=6).contains(&level).then_some(level)
}

fn xhtml_inlines(
    node: roxmltree::Node<'_, '_>,
    input: &SourceText,
    context: &mut XhtmlImportContext,
) -> Vec<Inline> {
    let mut inlines = Vec::new();
    for child in node.children() {
        push_xhtml_inline(child, input, context, &mut inlines);
    }
    inlines
}

/// `data-pine-style` がある span は、その部分だけ文字の太さと色を変える。
fn styled(node: roxmltree::Node<'_, '_>, inlines: Vec<Inline>, source: SourceRange) -> Inline {
    let (font_weight, color_rgba) = node
        .attribute("data-pine-style")
        .map(crate::stylesheet::inline_style)
        .unwrap_or_default();
    if font_weight.is_none() && color_rgba.is_none() {
        return Inline::Span { inlines, source };
    }
    Inline::Styled {
        font_weight,
        color_rgba,
        inlines,
        source,
    }
}

fn note_target<'a>(link: roxmltree::Node<'a, '_>) -> Option<&'a str> {
    link.attribute("data-pine-noteref").or_else(|| {
        link.attribute("href")
            .and_then(|href| href.strip_prefix('#'))
    })
}

fn push_xhtml_inline(
    child: roxmltree::Node<'_, '_>,
    input: &SourceText,
    context: &mut XhtmlImportContext,
    inlines: &mut Vec<Inline>,
) {
    if child.is_text() {
        if let Some(text) = child.text().filter(|text| !text.is_empty()) {
            // 文字参照の復号や改行の正規化で長さが変わるため、原文位置はXMLノードから取得する。
            let source = node_source(child, input);
            inlines.push(Inline::Text {
                text: text.to_string(),
                source,
            });
        }
    } else if child.is_element() {
        let name = child.tag_name().name();
        if matches!(name, "script" | "style" | "template") {
            return;
        }
        if name.eq_ignore_ascii_case("a") {
            if let Some(note_id) = note_target(child) {
                inlines.push(Inline::NoteRef {
                    note_id: note_id.to_string(),
                    source: node_source(child, input),
                });
            } else {
                let nested = xhtml_inlines(child, input, context);
                inlines.push(Inline::Link {
                    target: child.attribute("href").unwrap_or_default().to_string(),
                    inlines: nested,
                    source: node_source(child, input),
                });
            }
        } else if name.eq_ignore_ascii_case("span") {
            if child.attribute("data-pine-warichu") == Some("true") {
                let text = child
                    .descendants()
                    .filter(|n| n.is_text())
                    .filter_map(|n| n.text())
                    .collect();
                inlines.push(Inline::Warichu {
                    text,
                    source: node_source(child, input),
                });
            } else if child.attribute("data-pine-tcy") == Some("true")
                || child.attribute("style").is_some_and(|s| {
                    s.split(';').any(|d| {
                        d.split_once(':').is_some_and(|(k, v)| {
                            k.trim() == "text-combine-upright" && v.trim() == "all"
                        })
                    })
                })
            {
                let text = child.text().unwrap_or_default().to_string();
                inlines.push(Inline::TateChuYoko {
                    text,
                    source: node_source(child, input),
                });
            } else {
                let source = node_source(child, input);
                let inlines_of_child = xhtml_inlines(child, input, context);
                inlines.push(styled(child, inlines_of_child, source));
            }
        } else if name.eq_ignore_ascii_case("em") || name.eq_ignore_ascii_case("strong") {
            inlines.push(Inline::Emphasis {
                inlines: xhtml_inlines(child, input, context),
                source: node_source(child, input),
            });
        } else if name.eq_ignore_ascii_case("img") {
            let asset_id = context.push_image_asset(child);
            inlines.push(Inline::InlineImage {
                asset_id,
                alt_text: alt_text(child),
                source: node_source(child, input),
            });
        } else if name.eq_ignore_ascii_case("ruby") {
            if let Some(pairs) = paired_ruby(child, input) {
                inlines.extend(pairs);
            } else if let Some((base, ruby)) = ruby_text(child) {
                inlines.push(Inline::Ruby {
                    base,
                    ruby,
                    source: node_source(child, input),
                });
            }
        } else {
            inlines.extend(xhtml_inlines(child, input, context));
        }
    }
}

#[derive(Debug, Default)]
struct XhtmlImportContext {
    assets: Vec<Asset>,
    sources: Vec<String>,
    /// 画像の要素の原文位置と番号。同じ要素を取り込み直しても番号を変えない。
    images: std::collections::HashMap<usize, AssetId>,
}

impl XhtmlImportContext {
    fn push_image_asset(&mut self, node: roxmltree::Node<'_, '_>) -> AssetId {
        if let Some(id) = self.images.get(&node.range().start) {
            return *id;
        }
        let id = AssetId(self.assets.len() as u32);
        self.sources
            .push(node.attribute("src").unwrap_or_default().to_owned());
        self.images.insert(node.range().start, id);
        self.assets.push(Asset {
            id,
            kind: AssetKind::Image,
            intrinsic_size: image_intrinsic_size(node),
            mime_type: image_mime_type(node.attribute("src").unwrap_or_default()).to_string(),
        });
        id
    }
}

fn image_intrinsic_size(node: roxmltree::Node<'_, '_>) -> Size {
    Size::new(
        parse_dimension(node.attribute("width")).unwrap_or(0.0),
        parse_dimension(node.attribute("height")).unwrap_or(0.0),
    )
}

fn parse_dimension(value: Option<&str>) -> Option<f32> {
    let value = value?.trim();
    let numeric = value.strip_suffix("px").unwrap_or(value).trim();
    numeric.parse::<f32>().ok().filter(|size| *size >= 0.0)
}

fn alt_text(node: roxmltree::Node<'_, '_>) -> Option<String> {
    node.attribute("alt")
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

fn image_mime_type(src: &str) -> &'static str {
    let lower = src.to_ascii_lowercase();
    if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else {
        "image/png"
    }
}

// 一つの ruby 内に親文字と読みの組が複数あるときは、著者の対応付けを改行に使う。
fn paired_ruby(node: roxmltree::Node<'_, '_>, input: &SourceText) -> Option<Vec<Inline>> {
    let mut pairs = Vec::new();
    let mut base = String::new();
    let mut start = None;
    for part in node.children() {
        if part.has_tag_name("rt") {
            let ruby = part.text()?.to_owned();
            if ruby.is_empty() || base.is_empty() {
                return None;
            }
            let source = SourceRange::new(start.take()?, node_source(part, input).end);
            pairs.push(Inline::Ruby {
                base: std::mem::take(&mut base),
                ruby,
                source,
            });
        } else if part.is_text() || part.has_tag_name("rb") {
            let text = part.text()?;
            if text.trim().is_empty() {
                continue;
            }
            start.get_or_insert_with(|| node_source(part, input).start);
            base.push_str(text);
        } else if part.is_element() && !part.has_tag_name("rp") {
            return None;
        }
    }
    (pairs.len() > 1 && base.is_empty()).then_some(pairs)
}

fn ruby_text(node: roxmltree::Node<'_, '_>) -> Option<(String, String)> {
    let mut base = String::new();
    let mut ruby = String::new();

    for child in node.children() {
        if child.is_text() {
            base.push_str(child.text().unwrap_or_default());
        } else if child.is_element() {
            let name = child.tag_name().name();
            if name.eq_ignore_ascii_case("rt") {
                ruby.push_str(child.text().unwrap_or_default());
            } else if !name.eq_ignore_ascii_case("rp") {
                base.push_str(child.text().unwrap_or_default());
            }
        }
    }

    (!base.is_empty() && !ruby.is_empty()).then_some((base, ruby))
}

fn inline_plain_text(inlines: &[Inline]) -> String {
    let mut text = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text: value, .. } => text.push_str(value),
            Inline::Link { inlines, .. }
            | Inline::Span { inlines, .. }
            | Inline::Styled { inlines, .. } => {
                text.push_str(&inline_plain_text(inlines));
            }
            Inline::Ruby { base, .. }
            | Inline::Warichu { text: base, .. }
            | Inline::TateChuYoko { text: base, .. } => {
                text.push_str(base);
            }
            Inline::Emphasis { inlines, .. } => text.push_str(&inline_plain_text(inlines)),
            Inline::InlineImage { .. } | Inline::NoteRef { .. } => {}
        }
    }
    text
}

fn node_source(node: roxmltree::Node<'_, '_>, input: &SourceText) -> SourceRange {
    let range = node.range();
    SourceRange::new(input.char_offset(range.start), input.char_offset(range.end))
}

/// 原文のバイト位置を文字数に直す。毎回先頭から数えると、長い章の取り込み時間が
/// 長さの二乗で増えるため、一定の間隔で数えた結果を控えておく。
struct SourceText<'a> {
    text: &'a str,
    /// 区切りごとの、それより前の文字数。
    marks: Vec<u32>,
}

impl<'a> SourceText<'a> {
    const STEP: usize = 1024;

    fn new(text: &'a str) -> Self {
        let mut count = 0;
        let marks = text
            .as_bytes()
            .chunks(Self::STEP)
            .map(|bytes| {
                let before = count;
                count += Self::count(bytes);
                before
            })
            .collect();
        Self { text, marks }
    }

    fn char_offset(&self, byte_offset: usize) -> u32 {
        let index = byte_offset / Self::STEP;
        // 長さがちょうど区切りの倍数のとき、末尾の位置には控えがない。
        let index = index.min(self.marks.len().saturating_sub(1));
        let bytes = &self.text.as_bytes()[index * Self::STEP..byte_offset];
        self.marks.get(index).copied().unwrap_or(0) + Self::count(bytes)
    }

    /// 文字の途中で区切っても数がずれないよう、文字の先頭のバイトだけを数える。
    fn count(bytes: &[u8]) -> u32 {
        bytes.iter().filter(|b| **b & 0xc0 != 0x80).count() as u32
    }
}

fn markdown_blocks(input: &str) -> (Vec<Block>, Option<String>) {
    let mut blocks = Vec::new();
    let mut current = ParagraphBuilder::default();
    let mut cursor = 0u32;
    let mut title = None;

    for segment in input.split_inclusive('\n') {
        let line = strip_line_ending(segment);
        let line_start = cursor;
        let line_end = line_start + line.chars().count() as u32;

        if line.trim().is_empty() {
            current.flush_into(&mut blocks);
        } else if let Some(heading) = parse_atx_heading(line) {
            current.flush_into(&mut blocks);
            let inline_source = SourceRange::new(
                line_start + heading.content_start as u32,
                line_start + heading.content_end as u32,
            );
            if title.is_none() && heading.level == 1 {
                title = Some(heading.text.clone());
            }
            blocks.push(Block::Heading {
                level: heading.level,
                inlines: vec![Inline::Text {
                    text: heading.text,
                    source: inline_source,
                }],
                source: SourceRange::new(line_start, line_end),
            });
        } else {
            current.push_line(line, SourceRange::new(line_start, line_end));
        }

        cursor += segment.chars().count() as u32;
    }

    current.flush_into(&mut blocks);

    (blocks, title)
}

#[derive(Debug)]
struct HeadingLine {
    level: u8,
    content_start: usize,
    content_end: usize,
    text: String,
}

fn parse_atx_heading(line: &str) -> Option<HeadingLine> {
    let level = line.chars().take_while(|ch| *ch == '#').count();
    if !(1..=6).contains(&level) {
        return None;
    }

    let mut content_start = level;
    let mut chars = line.chars().skip(level);
    if !chars.next().is_some_and(char::is_whitespace) {
        return None;
    }
    content_start += 1;

    while line
        .chars()
        .nth(content_start)
        .is_some_and(char::is_whitespace)
    {
        content_start += 1;
    }

    let content_end = line.trim_end().chars().count();
    if content_start >= content_end {
        return None;
    }

    Some(HeadingLine {
        level: level as u8,
        content_start,
        content_end,
        text: line
            .chars()
            .skip(content_start)
            .take(content_end - content_start)
            .collect(),
    })
}

fn strip_line_ending(segment: &str) -> &str {
    segment
        .strip_suffix('\n')
        .unwrap_or(segment)
        .strip_suffix('\r')
        .unwrap_or_else(|| segment.strip_suffix('\n').unwrap_or(segment))
}

#[derive(Debug, Default)]
struct ParagraphBuilder {
    text: String,
    source: Option<SourceRange>,
}

impl ParagraphBuilder {
    fn push_line(&mut self, line: &str, source: SourceRange) {
        if self.text.is_empty() {
            self.text.push_str(line);
            self.source = Some(source);
        } else {
            self.text.push('\n');
            self.text.push_str(line);
            self.source = self.source.map(|existing| existing.join(source));
        }
    }

    fn flush_into(&mut self, blocks: &mut Vec<Block>) {
        let Some(source) = self.source.take() else {
            return;
        };
        let text = std::mem::take(&mut self.text);
        blocks.push(Block::Paragraph {
            inlines: vec![Inline::Text { text, source }],
            source,
        });
    }
}

#[test]
fn source_offsets_count_characters_across_marks() {
    let text = "雨a傘😀\n".repeat(700);
    let source = SourceText::new(&text);
    for (count, (byte, _)) in text.char_indices().enumerate() {
        assert_eq!(source.char_offset(byte), count as u32);
    }
    assert_eq!(source.char_offset(text.len()), text.chars().count() as u32);
    let exact = "a".repeat(SourceText::STEP * 2);
    assert_eq!(SourceText::new(&exact).char_offset(exact.len()), 2048);
    assert_eq!(SourceText::new("").char_offset(0), 0);
}
