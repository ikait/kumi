//! 本の中の位置。`/` で区切り、ルートからの経路だけを扱う。

/// 参照先。本の外は通信やファイルの読み込みをせず、呼び出し側が無視または拒否する。
#[derive(Debug, PartialEq)]
pub(super) enum Target {
    Local {
        path: String,
        fragment: Option<String>,
    },
    /// `https:` のように、本とは別の場所を指す。
    External,
    /// `../` で本のルートより上を指すなど、本の中の位置として解釈できない。
    Outside,
}

impl Target {
    pub fn path(self) -> Option<String> {
        match self {
            Self::Local { path, .. } => Some(path),
            _ => None,
        }
    }
}

/// ファイルの一覧や container.xml に書かれた経路。そのまま使えるものだけを通す。
pub(super) fn is_safe(path: &str) -> bool {
    !path.contains(|c: char| c.is_control() || matches!(c, '\\' | ':'))
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."))
}

/// `base` のファイルから見た href を解決する。`%2e%2e` などで隠した移動も検査できるよう、復号した後に調べる。
pub(super) fn resolve(base: &str, href: &str) -> Target {
    let href = href.trim();
    let (link, fragment) = match href.split_once('#') {
        Some((link, fragment)) => (link, Some(fragment)),
        None => (href, None),
    };
    let link = link.split('?').next().unwrap_or_default();
    let first = link.split('/').next().unwrap_or_default();
    if first.contains(':') || link.starts_with("//") {
        return Target::External;
    }
    let fragment = fragment.filter(|f| !f.is_empty()).and_then(decode);
    if link.is_empty() {
        return Target::Local {
            path: base.into(),
            fragment,
        };
    }
    let Some(link) = decode(link).filter(|link| !link.starts_with('/')) else {
        return Target::Outside;
    };
    let mut parts: Vec<_> = base.split('/').collect();
    parts.pop();
    for part in link.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Target::Outside;
                }
            }
            _ => parts.push(part),
        }
    }
    let path = parts.join("/");
    if is_safe(&path) {
        Target::Local { path, fragment }
    } else {
        Target::Outside
    }
}

fn decode(value: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(value.len());
    let mut rest = value.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail
            .get(..2)
            .filter(|_| first == b'%')
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .filter(|digits| digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(hex.unwrap_or(first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    String::from_utf8(bytes).ok()
}

/// 本文に書き戻す経路。再び [`resolve`] に渡したとき、区切りとして読まれる文字だけを置き換える。
pub(super) fn encode(path: &str) -> String {
    path.replace('%', "%25")
        .replace('#', "%23")
        .replace('?', "%3F")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(path: &str, fragment: Option<&str>) -> Target {
        Target::Local {
            path: path.into(),
            fragment: fragment.map(Into::into),
        }
    }

    #[test]
    fn links_are_resolved_inside_the_book() {
        let base = "OEBPS/text/one.xhtml";
        for (href, path, fragment) in [
            ("two.xhtml#a", "OEBPS/text/two.xhtml", Some("a")),
            ("../image/./a.png", "OEBPS/image/a.png", None),
            ("../../a.css?v=1", "a.css", None),
            (
                "%E7%AB%A0%231.xhtml#%E7%AF%80",
                "OEBPS/text/章#1.xhtml",
                Some("節"),
            ),
            ("#note", base, Some("note")),
            ("100%.xhtml", "OEBPS/text/100%.xhtml", None),
        ] {
            assert_eq!(resolve(base, href), local(path, fragment), "{href}");
            assert_eq!(resolve("", &encode(path)), local(path, None), "{path}");
        }
    }

    #[test]
    fn links_that_leave_the_book_are_not_resolved() {
        let base = "OEBPS/one.xhtml";
        for href in [
            "../../secret",
            "%2e%2e/%2E%2E/secret",
            "..%2f..%2fsecret",
            "/etc/passwd",
            "%2Fetc/passwd",
            "..\\secret",
            "a%00.png",
            "%ff.png",
            "a/c%3Ab",
            "..",
        ] {
            assert_eq!(resolve(base, href), Target::Outside, "{href}");
        }
        for href in [
            "https://example.org/a",
            "file:///etc/passwd",
            "data:,a",
            "//example.org/a",
        ] {
            assert_eq!(resolve(base, href), Target::External, "{href}");
        }
    }

    #[test]
    fn unusual_file_names_are_rejected() {
        for name in [
            "", "/a", "a//b", "../a", "a/../b", "a/.", "a\\b", "C:/a", "a\0", "a\n",
        ] {
            assert!(!is_safe(name), "{name:?}");
        }
        assert!(is_safe("OEBPS/第一章/挿絵 1.png"));
    }
}
