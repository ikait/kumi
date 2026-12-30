//! 入力欄の文章を、pine-core が読む XHTML に変換する。

/// 縦書きで横に並べる、短い数字と記号。
fn upright_together(run: &str) -> bool {
    let digits = run.bytes().all(|b| b.is_ascii_digit());
    (run.len() <= 2 && digits)
        || matches!(run, "!!" | "!?" | "??" | "?!" | "!" | "?")
        || (run.len() == 1 && run.as_bytes()[0].is_ascii_alphabetic())
}

fn escape(out: &mut String, c: char) {
    match c {
        '&' => out.push_str("&amp;"),
        '<' => out.push_str("&lt;"),
        '>' => out.push_str("&gt;"),
        // XML に書けない文字は捨てる。
        c if c.is_control() && c != '\t' => {}
        '\u{fffe}' | '\u{ffff}' => {}
        c => out.push(c),
    }
}

fn plain(out: &mut String, text: &str, vertical: bool) {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let ascii = first.is_ascii_graphic();
        let end = rest
            .find(|c: char| c.is_ascii_graphic() != ascii)
            .unwrap_or(rest.len());
        let (run, next) = rest.split_at(end);
        let together = vertical && ascii && upright_together(run);
        if together {
            out.push_str("<span data-pine-tcy=\"true\">");
        }
        run.chars().for_each(|c| escape(out, c));
        if together {
            out.push_str("</span>");
        }
        rest = next;
    }
}

fn kanji(c: char) -> bool {
    matches!(c, '々' | '〆' | '〇' | 'ヶ' | '㐀'..='鿿' | '豈'..='﫿' | '\u{20000}'..='\u{323af}')
}

fn ruby(out: &mut String, base: &str, reading: &str) {
    out.push_str("<ruby>");
    base.chars().for_each(|c| escape(out, c));
    out.push_str("<rt>");
    reading.chars().for_each(|c| escape(out, c));
    out.push_str("</rt></ruby>");
}

/// `｜親文字《よみ》`、`漢字《かんじ》`、`《《傍点》》` を読む。閉じていない記号はそのまま残す。
fn inlines(out: &mut String, text: &str, vertical: bool) {
    let mut rest = text;
    while let Some(open) = rest.find('《') {
        let (before, tail) = rest.split_at(open);
        if let Some(inner) = tail.strip_prefix("《《") {
            if let Some(end) = inner.find("》》").filter(|&end| end > 0) {
                plain(out, before, vertical);
                out.push_str("<em>");
                plain(out, &inner[..end], vertical);
                out.push_str("</em>");
                rest = &inner[end + "》》".len()..];
                continue;
            }
        }
        let inner = &tail['《'.len_utf8()..];
        let marked = before.rfind(['｜', '|']).map(|at| {
            let base = &before[at..];
            (at, &base[base.chars().next().map_or(0, char::len_utf8)..])
        });
        let auto = before
            .char_indices()
            .rev()
            .take_while(|(_, c)| kanji(*c))
            .last()
            .map(|(at, _)| (at, &before[at..]));
        let base = marked.or(auto).filter(|(_, base)| !base.is_empty());
        match (base, inner.find('》').filter(|&end| end > 0)) {
            (Some((at, base)), Some(end)) => {
                plain(out, &before[..at], vertical);
                ruby(out, base, &inner[..end]);
                rest = &inner[end + '》'.len_utf8()..];
            }
            _ => {
                plain(out, before, vertical);
                out.push('《');
                rest = inner;
            }
        }
    }
    plain(out, rest, vertical);
}

pub struct Document {
    pub body: String,
    pub title: Option<String>,
}

/// 一行を一段落にする。`#` で始まる行は見出し、`- ` で始まる行は箇条書き、
/// `---` だけの行は区切りの線にする。
pub fn parse(text: &str, vertical: bool, indented: bool) -> Document {
    let (mut body, mut title) = (String::new(), None);
    let mut listing = false;
    for line in text.lines() {
        let line = line.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        let item = line.strip_prefix("- ").map(str::trim);
        if item.is_some() != listing {
            body.push_str(if listing { "</ul>" } else { "<ul>" });
            listing = !listing;
        }
        if let Some(item) = item {
            body.push_str("<li>");
            inlines(&mut body, item, vertical);
            body.push_str("</li>");
            continue;
        }
        if line == "---" {
            body.push_str("<hr/>");
            continue;
        }
        let level = line.bytes().take_while(|&b| b == b'#').count();
        let heading = (1..=3)
            .contains(&level)
            .then(|| line[level..].strip_prefix([' ', '　']))
            .flatten();
        let (tag, content) = match heading {
            Some(content) => (format!("h{level}"), content.trim()),
            // 書式で字下げするときは、原稿の字下げを重ねない。
            None if indented => ("p".into(), line.strip_prefix('　').unwrap_or(line)),
            None => ("p".into(), line),
        };
        if content.is_empty() {
            continue;
        }
        let mut inner = String::new();
        inlines(&mut inner, content, vertical);
        if heading.is_some() && title.is_none() {
            title = Some(without_marks(content));
        }
        body.push_str(&format!("<{tag}>{inner}</{tag}>"));
    }
    if listing {
        body.push_str("</ul>");
    }
    Document { body, title }
}

/// PDF の題名にするため、読みと記号を除く。
fn without_marks(text: &str) -> String {
    let (mut out, mut reading) = (String::new(), false);
    let text = text.replace("《《", "").replace("》》", "");
    for c in text.chars() {
        match c {
            '《' => reading = true,
            '》' => reading = false,
            '｜' | '|' => {}
            c if !reading && !c.is_control() => out.push(c),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        parse(text, true, true).body
    }

    #[test]
    fn paragraphs_and_headings() {
        let doc = parse("# 第一章｜春《はる》\n\n　本文。\n#印\n---", true, true);
        assert_eq!(
            doc.body,
            "<h1>第一章<ruby>春<rt>はる</rt></ruby></h1><p>本文。</p><p>#印</p><hr/>"
        );
        assert_eq!(doc.title.as_deref(), Some("第一章春"));
    }

    #[test]
    fn ruby_and_emphasis() {
        assert_eq!(
            body("この漢字《かんじ》と｜ＡＢ《エービー》"),
            "<p>この<ruby>漢字<rt>かんじ</rt></ruby>と<ruby>ＡＢ<rt>エービー</rt></ruby></p>"
        );
        assert_eq!(body("《《傍点》》だ"), "<p><em>傍点</em>だ</p>");
    }

    #[test]
    fn items_make_lists() {
        assert_eq!(
            body("前\n- 一\n\n- 二《に》\n後\n- 三\n-四"),
            "<p>前</p><ul><li>一</li><li><ruby>二<rt>に</rt></ruby></li></ul><p>後</p><ul><li>三</li></ul><p>-四</p>"
        );
    }

    #[test]
    fn unclosed_marks_stay() {
        assert_eq!(body("春《はる"), "<p>春《はる</p>");
        assert_eq!(body("《書名》"), "<p>《書名》</p>");
        assert_eq!(body("a|b"), "<p>a|b</p>");
    }

    #[test]
    fn short_numbers_stand_upright_only_in_vertical() {
        assert_eq!(
            body("12月3.5度2026年"),
            "<p><span data-pine-tcy=\"true\">12</span>月3.5度2026年</p>"
        );
        assert_eq!(parse("12月", false, true).body, "<p>12月</p>");
    }

    #[test]
    fn markup_is_escaped() {
        assert_eq!(body("<b>&\u{1}"), "<p>&lt;b&gt;&amp;</p>");
    }
}
