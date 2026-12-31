//! 本の中の CSS を、`@import` を展開した一つの文字列にまとめる。
//!
//! 組版側の解析は `@charset` や `@import` を次のセレクタの一部として読むため、ここで取り除く。

use super::limits::{MAX_CSS, MAX_SHEETS, MAX_TEXT};
use super::path::{self, Target};
use super::{xml, Epub, EpubError, Result};

/// 一章で読む CSS の量を数える。
#[derive(Default)]
pub(super) struct Loader {
    bytes: usize,
    sheets: usize,
}

impl Loader {
    /// 見つからない CSS は `None`。通信や本の外の読み込みはしない。
    pub fn file(&mut self, book: &Epub, base: &str, href: &str) -> Result<Option<String>> {
        let mut text = String::new();
        let found = self.append(book, base, href, &mut Vec::new(), &mut text)?;
        Ok(found.then_some(text))
    }

    /// 文書の中に書かれた CSS。
    pub fn inline(&mut self, book: &Epub, base: &str, css: &str) -> Result<String> {
        let mut text = String::new();
        self.expand(book, base, css, &mut Vec::new(), &mut text)?;
        Ok(text)
    }

    fn append(
        &mut self,
        book: &Epub,
        base: &str,
        href: &str,
        stack: &mut Vec<String>,
        output: &mut String,
    ) -> Result<bool> {
        let Target::Local { path, .. } = path::resolve(base, href) else {
            return Ok(false);
        };
        if !book.archive.contains(&path) {
            return Ok(false);
        }
        if stack.contains(&path) {
            return Err(EpubError::Invalid(format!("CSS の @import の循環: {path}")));
        }
        // 循環がなくても、二重の読み込みを重ねると回数が倍々に増える。
        self.sheets += 1;
        if self.sheets > MAX_SHEETS {
            return Err(EpubError::TooLarge("CSS の数"));
        }
        book.check_readable(&path)?;
        let css = xml::decode(book.archive.read(&path, MAX_TEXT, "CSS")?)
            .ok_or_else(|| EpubError::Invalid(format!("UTF-8 でも UTF-16 でもない CSS: {path}")))?;
        stack.push(path.clone());
        self.expand(book, &path, &css, stack, output)?;
        stack.pop();
        Ok(true)
    }

    fn expand(
        &mut self,
        book: &Epub,
        base: &str,
        css: &str,
        stack: &mut Vec<String>,
        output: &mut String,
    ) -> Result<()> {
        let (imports, rules) = split(css);
        for href in imports {
            self.append(book, base, &href, stack, output)?;
        }
        self.bytes += rules.len();
        if self.bytes > MAX_CSS {
            return Err(EpubError::TooLarge("CSS の合計"));
        }
        output.push_str(&rules);
        Ok(())
    }
}

/// 表示する環境として画面を選べるか。条件付きの指定は判定できないので使わない。
pub(super) fn applies(media: &str) -> bool {
    let media = media.trim().to_ascii_lowercase();
    media.is_empty()
        || media
            .split(',')
            .any(|m| matches!(m.trim(), "all" | "screen"))
}

/// `@import` の参照先と、`@` で始まる規則とコメントを除いた残りに分ける。
fn split(css: &str) -> (Vec<String>, String) {
    let mut imports = Vec::new();
    let mut rules = String::new();
    let mut rest = css;
    while !rest.is_empty() {
        rest = rest.trim_start();
        if let Some(tail) = rest.strip_prefix("/*") {
            rest = tail.split_once("*/").map_or("", |(_, tail)| tail);
            continue;
        }
        let end = statement(rest);
        let (text, tail) = rest.split_at(end);
        rest = tail;
        if let Some(name) = text.strip_prefix('@') {
            let import = name
                .get(..6)
                .filter(|_| rules.is_empty())
                .filter(|name| name.eq_ignore_ascii_case("import"));
            // CSS の決まりにより、通常の規則より後の @import は無効。
            if import.is_some() {
                imports.extend(import_target(&without_comments(&name[6..])));
            }
        } else {
            rules.push_str(&without_comments(text));
            rules.push('\n');
        }
    }
    (imports, rules)
}

/// 先頭の一文の長さ。`;` で終わるか、`{ }` の対応が閉じるまで。
fn statement(css: &str) -> usize {
    let mut depth = 0usize;
    let mut round = 0usize;
    let mut at = 0;
    while at < css.len() {
        at += match token(&css[at..]) {
            (';', len) if depth == 0 && round == 0 => return at + len,
            ('{', len) => {
                depth += 1;
                len
            }
            ('}', len) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at + len;
                }
                len
            }
            ('(', len) => {
                round += 1;
                len
            }
            (')', len) => {
                round = round.saturating_sub(1);
                len
            }
            (_, len) => len,
        };
    }
    css.len()
}

/// 次の一文字。文字列とコメントは中の記号を数えないよう、まとめて一つとして返す。
fn token(css: &str) -> (char, usize) {
    let first = css.chars().next().unwrap_or(' ');
    if let Some(comment) = css.strip_prefix("/*") {
        return ('/', comment.find("*/").map_or(css.len(), |n| n + 4));
    }
    if first == '\\' {
        let escaped = css.chars().nth(1).map_or(0, char::len_utf8);
        return (first, 1 + escaped);
    }
    if matches!(first, '"' | '\'') {
        let mut escaped = false;
        for (at, c) in css.char_indices().skip(1) {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                // 閉じていない文字列は行末で終わる。
                '\n' => return (' ', at),
                _ if c == first => return (first, at + 1),
                _ => {}
            }
        }
        return (first, css.len());
    }
    (first, first.len_utf8())
}

fn without_comments(css: &str) -> String {
    let mut text = String::with_capacity(css.len());
    let mut at = 0;
    while at < css.len() {
        let (_, len) = token(&css[at..]);
        let part = &css[at..at + len];
        text.push_str(if part.starts_with("/*") { " " } else { part });
        at += len;
    }
    text
}

fn import_target(rule: &str) -> Option<String> {
    let rule = rule.trim().trim_end_matches(';').trim_end();
    let (value, media) = if rule.get(..4)?.eq_ignore_ascii_case("url(") {
        rule[4..].split_once(')')?
    } else {
        rule.split_at(token(rule).1)
    };
    let value = value.trim();
    let quoted = ['"', '\'']
        .iter()
        .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q));
    if quoted.is_none() && value.starts_with(['"', '\'']) {
        return None;
    }
    applies(media).then(|| quoted.unwrap_or(value).to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rules_and_comments_are_separated_from_rules() {
        let (imports, rules) = split(
            "@charset \"UTF-8\";\n/* @import 'no.css'; */@import 'a.css';\
             @IMPORT url( \"b;1.css\" ) screen;@import url(c.css) print;@import url(d.css);\
             @namespace \"x\"; @media print { p { color: #000000 } }\
             p::before { content: '}/*' } /* } */ .a { text-indent/**/: 1em }\
             @import 'late.css'; @font-face { font-family: x } b { font-weight: bold }",
        );
        assert_eq!(imports, ["a.css", "b;1.css", "d.css"]);
        assert_eq!(
            rules,
            "p::before { content: '}/*' }\n.a { text-indent : 1em }\nb { font-weight: bold }\n"
        );
    }

    #[test]
    fn broken_css_ends_without_a_panic() {
        for css in [
            "@import",
            "@import ;",
            "@import 'a",
            "@import url(",
            "@",
            "/*",
            "'\\",
            "p {",
            "}",
            "雨",
            "@é",
            "@import 雨",
            "\\",
        ] {
            split(css);
        }
        assert_eq!(
            split("} p { color: #112233 }").1,
            "}\np { color: #112233 }\n"
        );
    }
}
