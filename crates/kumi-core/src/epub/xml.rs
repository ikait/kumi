//! 本の中の XML。解析の前に、時間とメモリーが入力の長さに見合わなくなる書き方を拒否する。

use super::limits::{MAX_DEPTH, MAX_NAMESPACES, MAX_NODES, MAX_TAG_ATTRIBUTES, MAX_TEXT};
use super::{archive::Archive, EpubError, Result};
use roxmltree::{Document, Node, ParsingOptions};

pub(super) fn read(archive: &Archive, name: &str) -> Result<String> {
    let text = decode(archive.read(name, MAX_TEXT, "文書")?)
        .ok_or_else(|| EpubError::Invalid(format!("UTF-8 でも UTF-16 でもない文書: {name}")))?;
    without_doctype(text).map_err(|message| EpubError::Invalid(format!("{message}: {name}")))
}

/// EPUB の文書は UTF-8 または UTF-16 と決められている。
pub(super) fn decode(bytes: Vec<u8>) -> Option<String> {
    let order: fn([u8; 2]) -> u16 = match bytes.get(..2) {
        Some([0xff, 0xfe]) => u16::from_le_bytes,
        Some([0xfe, 0xff]) => u16::from_be_bytes,
        _ => {
            let mut text = String::from_utf8(bytes).ok()?;
            if text.starts_with('\u{feff}') {
                text.drain(..'\u{feff}'.len_utf8());
            }
            return Some(text);
        }
    };
    let units = bytes[2..].chunks(2);
    if !bytes.len().is_multiple_of(2) {
        return None;
    }
    char::decode_utf16(units.map(|pair| order([pair[0], pair[1]])))
        .collect::<std::result::Result<_, _>>()
        .ok()
}

/// `<!DOCTYPE html>` は多くの本にあるので取り除く。実体を宣言できる内部サブセットは受け付けない。
/// 外部の DTD は読まない。以後の解析では DTD を認めないので、実体の展開は起こらない。
fn without_doctype(mut text: String) -> std::result::Result<String, &'static str> {
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let trimmed = rest.trim_start();
        at += rest.len() - trimmed.len();
        let end = if trimmed.starts_with("<?") {
            trimmed.find("?>").map(|n| n + 2)
        } else if trimmed.starts_with("<!--") {
            trimmed.find("-->").map(|n| n + 3)
        } else if trimmed.starts_with("<!DOCTYPE") {
            let mut quote = None;
            for (n, c) in trimmed.char_indices() {
                match (quote, c) {
                    (Some(open), _) if open == c => quote = None,
                    (Some(_), _) => {}
                    (None, '"' | '\'') => quote = Some(c),
                    (None, '[') => return Err("DTD の宣言は使えない"),
                    (None, '>') => {
                        text.replace_range(at..=at + n, "");
                        return Ok(text);
                    }
                    _ => {}
                }
            }
            None
        } else {
            return Ok(text);
        };
        at += end.ok_or("XML の先頭が閉じていない")?;
    }
}

pub(super) fn parse(text: &str) -> Result<Document<'_>> {
    check_cost(text)?;
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: MAX_NODES,
    };
    Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => EpubError::TooLarge("XML の要素数"),
        error => EpubError::Invalid(format!("XML: {error}")),
    })
}

/// 解析器は要素の入れ子ごとに再帰し、一つのタグの属性と名前空間を総当たりで比べる。
/// スタックを使い切ると例外にもできず異常終了するため、解析に渡す前に数える。
/// 形の崩れた XML はここでは判定せず、解析器のエラーに任せる。
fn check_cost(text: &str) -> Result<()> {
    if text.matches("xmlns").count() > MAX_NAMESPACES {
        return Err(EpubError::TooLarge("XML の名前空間"));
    }
    let mut depth = 0u32;
    let mut rest = text;
    while let Some(start) = rest.find('<') {
        rest = &rest[start..];
        let block = [
            ("<!--", "-->"),
            ("<![CDATA[", "]]>"),
            ("<?", "?>"),
            ("</", ">"),
        ]
        .into_iter()
        .find(|(open, _)| rest.starts_with(open));
        let end = if let Some((open, close)) = block {
            if open == "</" {
                depth = depth.saturating_sub(1);
            }
            rest[open.len()..]
                .find(close)
                .map(|n| open.len() + n + close.len())
        } else {
            let (end, attributes) = tag(rest);
            if attributes > MAX_TAG_ATTRIBUTES {
                return Err(EpubError::TooLarge("XML の属性"));
            }
            // 空要素も解析器は一段深く入って読む。
            if depth >= MAX_DEPTH {
                return Err(EpubError::TooLarge("XML の入れ子"));
            }
            if end.is_some_and(|end| !rest[..end].ends_with("/>")) {
                depth += 1;
            }
            end
        };
        let Some(end) = end else { break };
        rest = &rest[end..];
    }
    Ok(())
}

/// 開始タグの長さと属性の数。属性値の中の `>` では終わらない。
fn tag(text: &str) -> (Option<usize>, usize) {
    let mut quote = None;
    let mut attributes = 0;
    for (at, byte) in text.bytes().enumerate() {
        match (quote, byte) {
            (Some(open), _) if open == byte => quote = None,
            (Some(_), _) => {}
            (None, b'"' | b'\'') => quote = Some(byte),
            (None, b'=') => attributes += 1,
            (None, b'>') => return (Some(at + 1), attributes),
            _ => {}
        }
    }
    (None, attributes)
}

/// 空白をまとめた文字列。ルビの読みは本文と重複するので含めない。
pub(super) fn label(node: Node<'_, '_>) -> String {
    let mut text = String::new();
    for item in node.descendants() {
        if item.is_text() && !item.ancestors().any(|n| is(n, "rt") || is(n, "rp")) {
            text.push_str(item.text().unwrap_or_default());
        } else if is(item, "img") {
            text.push_str(item.attribute("alt").unwrap_or_default());
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn is(node: Node<'_, '_>, name: &str) -> bool {
    node.is_element() && node.tag_name().name() == name
}

pub(super) fn has_token(value: Option<&str>, token: &str) -> bool {
    value.is_some_and(|value| value.split_whitespace().any(|part| part == token))
}

pub(super) fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctype_is_removed_but_declarations_are_rejected() {
        let clean = |text: &str| without_doctype(text.into());
        assert_eq!(
            clean("<?xml version='1.0'?>\n<!-- > --><!DOCTYPE html PUBLIC \"a>b\" 'c'>\n<a/>")
                .unwrap(),
            "<?xml version='1.0'?>\n<!-- > -->\n<a/>"
        );
        assert_eq!(clean("<a/>").unwrap(), "<a/>");
        assert!(clean("<!DOCTYPE a [<!ENTITY b 'c'>]><a>&b;</a>").is_err());
        assert!(clean("<!DOCTYPE a").is_err());
        // 二つ目の宣言は取り除かず、解析で拒否する。
        let twice = clean("<!DOCTYPE a><!DOCTYPE a [<!ENTITY b 'c'>]><a>&b;</a>").unwrap();
        assert!(matches!(parse(&twice), Err(EpubError::Invalid(_))));
    }

    #[test]
    fn utf16_and_byte_order_marks_are_decoded() {
        let text = "<a>雨</a>";
        for big in [false, true] {
            let bytes = "\u{feff}<a>雨</a>"
                .encode_utf16()
                .flat_map(|unit| {
                    if big {
                        unit.to_be_bytes()
                    } else {
                        unit.to_le_bytes()
                    }
                })
                .collect();
            assert_eq!(decode(bytes).unwrap(), text);
        }
        assert_eq!(decode("\u{feff}<a>雨</a>".into()).unwrap(), text);
        assert_eq!(decode(vec![0xff, 0xfe, 0]), None);
        assert_eq!(decode(vec![0x89, 0x4a]), None);
    }

    #[test]
    fn costly_documents_are_rejected_before_use() {
        let nested = |n: usize| "<a>".repeat(n) + &"</a>".repeat(n);
        assert!(parse(&nested(MAX_DEPTH as usize)).is_ok());
        let attributes = |n: usize| {
            let list: String = (0..n).map(|n| format!(" a{n}=''")).collect();
            format!("<a{list}/>")
        };
        assert!(parse(&attributes(1000)).is_ok());
        for text in [
            nested(MAX_DEPTH as usize + 1),
            nested(100_000),
            format!(
                "<!-- </a> --><![CDATA[</a>]]>{}",
                "<a b='/>' c=\"'>\"><!--</a>--><![CDATA[</a>]]><?b </a>?>"
                    .repeat(MAX_DEPTH as usize + 1)
            ),
            attributes(MAX_TAG_ATTRIBUTES + 1),
            format!("<a>{}</a>", "<b/>".repeat(MAX_NODES as usize)),
            format!("<a>{}</a>", "<b xmlns='c'/>".repeat(MAX_NAMESPACES + 1)),
        ] {
            assert!(matches!(parse(&text), Err(EpubError::TooLarge(_))));
        }
    }
}
