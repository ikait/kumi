//! 章の XHTML を、CSS と画像の参照を解決した単独の文書に書き換える。
//!
//! ネイティブ側の組版は一つの文字列だけを受け取り、外部の CSS や画像の寸法を尋ねる手段がない。
//! 先に文書へ埋め込めば、ページ番号の計算を含む既存の経路をそのまま使える。

use super::limits::{MAX_PIXELS, MAX_REFERENCES};
use super::path::{self, Target};
use super::{css, image, xml, Epub, EpubError, Result};
use crate::import::XhtmlAdapter;
use crate::model::Publication;
use roxmltree::Node;
use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

/// 寸法を調べるために展開する長さ。JPEG は寸法の前に色の情報や縮小画像を置くことがある。
const IMAGE_PREFIXES: [u32; 2] = [64 << 10, 1 << 20];

/// 要素は `id` を一つしか持てない。包みを外した画像に、残りの目印を空白区切りで付ける。
const MORE_IDS: &str = "data-kumi-ids";

/// 組版できる形にした章。
#[derive(Debug, Clone, PartialEq)]
pub struct EpubChapter {
    /// CSS と画像の寸法を埋め込んだ XHTML。原文の位置はこの文字列の先頭からの文字数で数える。
    pub xhtml: String,
    pub publication: Publication,
    /// 画像番号の順に並べた、本の中の位置。表示できない参照は `None`。
    pub images: Vec<Option<String>>,
    /// `id` と、その要素が始まる位置の本文。
    pub anchors: BTreeMap<String, u32>,
}

pub(super) fn read(book: &Epub, name: &str) -> Result<EpubChapter> {
    book.check_readable(name)?;
    let text = xml::read(&book.archive, name)?;
    let xhtml = Rewriter {
        book,
        name,
        sizes: HashMap::new(),
        styles: css::Loader::default(),
        references: 0,
    }
    .rewrite(&text)?;
    let (publication, sources) = XhtmlAdapter
        .import_with_image_sources(&xhtml)
        .map_err(|error| EpubError::Invalid(format!("{name}: {error}")))?;
    let images = sources
        .iter()
        .map(|src| match path::resolve("", src) {
            Target::Local { path, .. } if !src.is_empty() => Some(path),
            _ => None,
        })
        .collect();
    let anchors = anchors(&xhtml)?;
    Ok(EpubChapter {
        xhtml,
        publication,
        images,
        anchors,
    })
}

struct Rewriter<'a> {
    book: &'a Epub,
    name: &'a str,
    /// 同じ画像を何度も展開しないための控え。
    sizes: HashMap<String, Option<(u32, u32)>>,
    styles: css::Loader,
    /// 書き込んだ参照の長さの合計。
    references: usize,
}

impl Rewriter<'_> {
    fn rewrite(&mut self, text: &str) -> Result<String> {
        let document = xml::parse(text)?;
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        let mut closing = Vec::new();
        let mut done = 0;
        // 大きな表が一つあるだけで、本全体のページ番号を作れなくなるのを防ぐ。
        if let Some(first) = document.root_element().first_child() {
            let start = first.range().start;
            edits.push((start..start, style("html{--kumi-oversized-table:stack}")));
        }
        for node in document.descendants().filter(Node::is_element) {
            if node.range().start < done {
                continue;
            }
            let replacement = match node.tag_name().name() {
                "link" => Some(self.link(node)?),
                "style" => {
                    let media = node.attribute("media").unwrap_or_default();
                    let css: String = node
                        .children()
                        .filter(Node::is_text)
                        .filter_map(|n| n.text())
                        .collect();
                    Some(if css::applies(media) {
                        style(&self.styles.inline(self.book, self.name, &css)?)
                    } else {
                        String::new()
                    })
                }
                "img" | "svg" => self.image(node, ids(node))?,
                // 挿絵を段落で包む本が多い。行の中の画像は一行の高さに縮むため、
                // 画像だけの段落は包みを外して、紙面に合わせて表示する。
                "p" if only_images(node) => {
                    let mut images = String::new();
                    for (item, ids) in pictures(node) {
                        images += &self.image(item, ids)?.unwrap_or_default();
                    }
                    Some(images)
                }
                _ => None,
            };
            if let Some(replacement) = replacement {
                done = node.range().end;
                edits.push((node.range(), replacement));
            } else if xml::is(node, "a") {
                // 移動先を持たない目印や、誤って重ねたリンクは操作できない。
                // 組版はリンクの入れ子を受け付けないため、文字だけを残す。
                let nested = node
                    .ancestors()
                    .skip(1)
                    .any(|n| xml::is(n, "a") && n.has_attribute("href"));
                let Some(href) = node.attribute_node("href").filter(|_| !nested) else {
                    let range = node.range();
                    let name = range.start + 1;
                    edits.push((name..name + name_len(&text[name..]), "span".into()));
                    // 空要素には終了タグがない。
                    let tag = &text[range.clone()];
                    if let Some(at) = tag.rfind("</").filter(|_| !tag.ends_with("/>")) {
                        let name = range.start + at + 2;
                        closing.push((name..name + name_len(&text[name..]), "span".into()));
                    }
                    continue;
                };
                // 注は印だけを表示する専用の要素になる。それ以外の章内リンクは、文字を残して移動先を渡す。
                if href.value().starts_with('#') && is_note(node) {
                    continue;
                }
                if let Target::Local { path, fragment } = path::resolve(self.name, href.value()) {
                    let mut target = path::encode(&path);
                    if let Some(fragment) = fragment {
                        target = target + "#" + &path::encode(&fragment);
                    }
                    let link = self.reference(format!("href=\"{}\"", xml::escape(&target)))?;
                    edits.push((href.range(), link));
                }
            }
        }
        edits.append(&mut closing);
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        let mut output = String::with_capacity(text.len());
        let mut at = 0;
        for (range, replacement) in edits {
            output.push_str(&text[at..range.start]);
            output.push_str(&replacement);
            at = range.end;
        }
        output.push_str(&text[at..]);
        Ok(output)
    }

    /// 適用する CSS を、同じ位置の `<style>` に置き換える。位置を保つと、後に書いた指定が優先される関係も保たれる。
    fn link(&mut self, node: Node<'_, '_>) -> Result<String> {
        let rel = node.attribute("rel").map(str::to_ascii_lowercase);
        if !xml::has_token(rel.as_deref(), "stylesheet")
            || xml::has_token(rel.as_deref(), "alternate")
            || !css::applies(node.attribute("media").unwrap_or_default())
        {
            return Ok(String::new());
        }
        let href = node.attribute("href").unwrap_or_default();
        let css = self.styles.file(self.book, self.name, href)?;
        Ok(css.map(|css| style(&css)).unwrap_or_default())
    }

    /// 画像の参照を本の中の位置にし、縦横比を保てるよう寸法を補う。画像一枚を包む SVG は中の画像に置き換える。
    /// `ids` は、書き換えで消える要素も含めた目印。
    fn image(&mut self, node: Node<'_, '_>, ids: Vec<&str>) -> Result<Option<String>> {
        let Some(picture) = picture(node) else {
            return Ok(None);
        };
        let href = if xml::is(picture, "img") {
            picture.attribute("src")
        } else {
            picture
                .attribute(("http://www.w3.org/1999/xlink", "href"))
                .or_else(|| picture.attribute("href"))
        };
        let path = href
            .filter(|href| !href.trim().is_empty())
            .and_then(|href| path::resolve(self.name, href).path())
            .filter(|path| self.book.archive.contains(path));
        let natural = match &path {
            Some(path) => self.size(path)?,
            None => None,
        };
        let too_large = natural.is_some_and(|(w, h)| u64::from(w) * u64::from(h) > MAX_PIXELS);
        let [width, height] = ["width", "height"].map(|name| length(picture.attribute(name)));
        let size = match (width, height, natural) {
            (Some(width), Some(height), _) => Some((width, height)),
            (Some(width), None, Some((w, h))) => Some((width, width * h as f32 / w as f32)),
            (None, Some(height), Some((w, h))) => Some((height * w as f32 / h as f32, height)),
            (_, _, natural) => natural.map(|(w, h)| (w as f32, h as f32)),
        };
        let mut tag = String::from("<img");
        let mut push = |name: &str, value: &str| {
            tag += &format!(" {name}=\"{}\"", xml::escape(value));
        };
        if let Some(path) = path.filter(|_| !too_large) {
            push("src", &path::encode(&path));
        }
        if let Some((width, height)) = size {
            push("width", &width.to_string());
            push("height", &height.to_string());
        }
        let alt = picture
            .attribute("alt")
            .or_else(|| node.children().find(|n| xml::is(*n, "title"))?.text());
        if let Some(alt) = alt {
            push("alt", alt);
        }
        if let [id, rest @ ..] = &ids[..] {
            push("id", id);
            if !rest.is_empty() {
                push(MORE_IDS, &rest.join(" "));
            }
        }
        self.reference(tag + "/>").map(Some)
    }

    /// 短い `#a` でも章の位置を補うと長くなる。リンクの数だけ繰り返すとメモリーを使い切るため、合計で止める。
    fn reference(&mut self, text: String) -> Result<String> {
        self.references += text.len();
        if self.references > MAX_REFERENCES {
            return Err(EpubError::TooLarge("画像とリンクの参照"));
        }
        Ok(text)
    }

    fn size(&mut self, path: &str) -> Result<Option<(u32, u32)>> {
        if let Some(size) = self.sizes.get(path) {
            return Ok(*size);
        }
        let mut size = None;
        for len in IMAGE_PREFIXES {
            size = image::size(&self.book.archive.prefix(path, len)?);
            if size.is_some() {
                break;
            }
        }
        self.sizes.insert(path.into(), size);
        Ok(size)
    }
}

/// タグの先頭にある、接頭辞を含む名前の長さ。
fn name_len(tag: &str) -> usize {
    tag.find(|c: char| c.is_whitespace() || matches!(c, '/' | '>'))
        .unwrap_or(tag.len())
}

fn is_note(link: Node<'_, '_>) -> bool {
    let kind = link.attribute(("http://www.idpf.org/2007/ops", "type"));
    xml::has_token(kind, "noteref")
        || link.attribute("role") == Some("doc-noteref")
        || link.has_attribute("data-kumi-noteref")
}

fn style(css: &str) -> String {
    format!("<style>{}</style>", xml::escape(css))
}

/// 1 以上の画素数。`50%` などは縦横比に使えない。
fn length(value: Option<&str>) -> Option<f32> {
    let value = value?.trim();
    let value = value.strip_suffix("px").unwrap_or(value).trim();
    value
        .parse()
        .ok()
        .filter(|value| (1.0..=65_536.0).contains(value))
}

/// `img` 自身か、画像一枚だけを表示する `svg` の中の `image`。
fn picture<'a, 'i>(node: Node<'a, 'i>) -> Option<Node<'a, 'i>> {
    if xml::is(node, "img") {
        return Some(node);
    }
    if !xml::is(node, "svg") {
        return None;
    }
    let mut drawn = node.descendants().skip(1).filter(|n| {
        n.is_element() && !matches!(n.tag_name().name(), "g" | "title" | "desc" | "metadata")
    });
    let first = drawn.next()?;
    (xml::is(first, "image") && drawn.next().is_none()).then_some(first)
}

fn ids<'a>(node: Node<'a, '_>) -> Vec<&'a str> {
    node.descendants()
        .filter_map(|n| n.attribute("id"))
        .collect()
}

/// 画像と、包みを外しても移動先を失わないように引き継ぐ目印。目印は直後の画像に、
/// 最後の画像より後ろのものは最後の画像に付ける。
fn pictures<'a, 'i>(node: Node<'a, 'i>) -> Vec<(Node<'a, 'i>, Vec<&'a str>)> {
    let mut found: Vec<(Node<'a, 'i>, Vec<&'a str>)> = Vec::new();
    let mut waiting = Vec::new();
    let mut done = 0;
    for item in node.descendants() {
        if item.range().start < done {
            continue;
        }
        if picture(item).is_some() {
            waiting.extend(ids(item));
            found.push((item, std::mem::take(&mut waiting)));
            done = item.range().end;
        } else {
            waiting.extend(item.attribute("id"));
        }
    }
    if let Some((_, last)) = found.last_mut() {
        last.append(&mut waiting);
    }
    found
}

fn only_images(node: Node<'_, '_>) -> bool {
    let mut found = false;
    let mut done = 0;
    for item in node.descendants().skip(1) {
        if item.range().start < done {
            continue;
        }
        if picture(item).is_some() {
            found = true;
            done = item.range().end;
        } else if item.is_text() && !item.text().unwrap_or_default().trim().is_empty()
            || item.is_element() && !xml::is(item, "span") && !xml::is(item, "br")
        {
            return false;
        }
    }
    found
}

/// 要素そのものではなく、その中か直後の本文の位置を返す。見出しを包む `section` は表示されず、位置を持たないため。
fn anchors(xhtml: &str) -> Result<BTreeMap<String, u32>> {
    let document = xml::parse(xhtml)?;
    let Some(body) = document.descendants().find(|n| xml::is(*n, "body")) else {
        return Ok(BTreeMap::new());
    };
    let (mut byte, mut offset) = (0, 0u32);
    let mut waiting = Vec::new();
    let mut anchors = BTreeMap::new();
    for node in body.descendants() {
        if let Some(id) = node.attribute("id") {
            waiting.push(id);
        }
        if let Some(ids) = node.attribute(MORE_IDS) {
            waiting.extend(ids.split_ascii_whitespace());
        }
        let shown = xml::is(node, "img")
            || node.is_text()
                && !node.text().unwrap_or_default().trim().is_empty()
                && !node.parent().is_some_and(|parent| {
                    matches!(
                        parent.tag_name().name(),
                        "rt" | "rp" | "script" | "style" | "template"
                    )
                });
        if !shown {
            continue;
        }
        let start = node.range().start;
        offset += xhtml[byte..start].chars().count() as u32;
        byte = start;
        for id in waiting.drain(..) {
            anchors.entry(id.to_owned()).or_insert(offset);
        }
    }
    // 章の最後に置かれた目印は、最後の本文を指す。
    for id in waiting {
        anchors.entry(id.to_owned()).or_insert(offset);
    }
    Ok(anchors)
}
