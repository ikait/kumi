//! 章の XHTML から注の要素を探す。
//!
//! 注だけを切り出した文字列を作らず、元の文書の中で要素を選ぶ。切り出すと head の CSS、
//! 祖先の指定、名前空間の宣言が失われ、原文の文字位置も章の先頭からの値でなくなる。

use roxmltree::Node;

const EPUB: &str = "http://www.idpf.org/2007/ops";

fn has_kind(node: Node<'_, '_>, roles: &[&str], types: &[&str]) -> bool {
    let any = |value: Option<&str>, names: &[&str]| {
        value.is_some_and(|v| v.split_whitespace().any(|word| names.contains(&word)))
    };
    any(node.attribute("role"), roles) || any(node.attribute((EPUB, "type")), types)
}

/// 注の参照と明記されたリンク。章内の見出しなどへ移る普通のリンクは含めない。
fn is_reference(node: Node<'_, '_>) -> bool {
    node.has_tag_name("a")
        && (node.attribute("data-pine-noteref").is_some()
            || has_kind(node, &["doc-noteref"], &["noteref"]))
}

fn is_note(node: Node<'_, '_>) -> bool {
    has_kind(
        node,
        &["doc-footnote", "doc-endnote"],
        &["footnote", "endnote", "rearnote"],
    )
}

fn is_block(node: Node<'_, '_>) -> bool {
    matches!(
        node.tag_name().name(),
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "footer"
            | "nav"
            | "aside"
            | "blockquote"
            | "figure"
            | "figcaption"
            | "address"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "dl"
            | "dt"
            | "dd"
            | "table"
            | "tr"
            | "td"
            | "th"
            | "hr"
            | "img"
    )
}

fn has_id(node: Node<'_, '_>, id: &str) -> bool {
    node.is_element() && node.attribute("id") == Some(id)
}

/// 注の要素。同じ識別子が重複していれば、注と明記された要素、文書順で最初の要素の順に選ぶ。
///
/// 参照元が注と同じ識別子を持つ原稿もあるため、参照元自身は候補にしない。
/// `typed` が真なら注と明記された要素だけを返す。
pub(crate) fn find<'a, 'i>(root: Node<'a, 'i>, id: &str, typed: bool) -> Option<Node<'a, 'i>> {
    let mut found = None;
    for node in root.descendants() {
        if !has_id(node, id) || is_reference(node) {
            continue;
        }
        if is_note(node) {
            return Some(node);
        }
        found = found.or(Some(node));
    }
    let node = found.filter(|_| !typed)?;
    // 注の先頭にある空の目印や番号に識別子を付ける書き方では、それを含む段落を本文とみなす。
    let block = node.ancestors().find(|n| is_block(*n))?;
    if block.has_tag_name("dt") {
        return block.next_siblings().find(|n| n.has_tag_name("dd"));
    }
    Some(block)
}

/// 指定した原文位置から始まるリンクが、注の参照と明記されているか。
pub(crate) fn is_reference_at(root: Node<'_, '_>, input: &str, offset: usize) -> bool {
    let byte = input.char_indices().nth(offset).map(|(byte, _)| byte);
    byte.is_some_and(|byte| {
        root.descendants()
            .any(|n| n.range().start == byte && is_reference(n))
    })
}

/// 識別子が指す場所に注の参照があるか。注から本文へ戻るリンクを見分けるために使う。
pub(crate) fn contains_reference(root: Node<'_, '_>, id: &str) -> bool {
    let links_inside_document = |n: Node<'_, '_>| {
        n.has_tag_name("a") && n.attribute("href").is_some_and(|href| href.contains('#'))
    };
    root.descendants()
        .filter(|n| has_id(*n, id) && !is_note(*n))
        .any(|n| {
            is_reference(n)
                || links_inside_document(n)
                || n.descendants().any(is_reference)
                || n.ancestors().any(is_reference)
        })
}

/// 注の要素自体を一つの段落として組むか。直接書かれた文字があれば、内側の段落だけを組むと失われる。
pub(crate) fn is_single_paragraph(node: Node<'_, '_>) -> bool {
    if matches!(
        node.tag_name().name(),
        "p" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "table" | "hr" | "img"
    ) {
        return false;
    }
    let has_block = node
        .descendants()
        .skip(1)
        .any(|n| is_block(n) && !n.has_tag_name("img"));
    let has_direct_text = node.children().any(|n| {
        !is_block(n)
            && n.descendants()
                .any(|t| t.is_text() && t.text().is_some_and(|s| !s.trim().is_empty()))
    });
    !has_block || has_direct_text
}
