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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// 表。セルの中身は、段落の中に置ける XHTML。
#[derive(Debug, Default, PartialEq)]
pub struct Table {
    pub header: Option<Vec<String>>,
    pub rows: Vec<Vec<String>>,
    /// 列ごとのそろえ方。列の数と同じ長さ。
    pub align: Vec<Align>,
}

/// 紙面に置く画像。
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub name: String,
    /// 段落の中に置ける XHTML。
    pub caption: String,
    /// 本文の幅に対する割合。
    pub width: Option<f32>,
}

/// 本文に差し込むもの。
#[derive(Debug, PartialEq)]
pub enum Inset {
    Table(Table),
    /// 横に並べる画像。
    Figure(Vec<Shown>),
}

/// `body` の中で、表と画像の場所を示す要素。原稿の `<` は変換するので、原稿からは書けない。
pub fn inset_mark(index: usize) -> String {
    format!("<pine-inset index=\"{index}\"/>")
}

/// `| 品名 | 数 |` のように、両端が `|` の行をセルに分ける。
fn table_cells(line: &str) -> Option<Vec<String>> {
    let inner = line.trim().strip_prefix('|')?.strip_suffix('|')?;
    if inner.is_empty() || inner.ends_with('\\') {
        return None;
    }
    let mut cells = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.next_if_eq(&'|').is_some() => cells.last_mut()?.push('|'),
            '|' => cells.push(String::new()),
            c => cells.last_mut()?.push(c),
        }
    }
    Some(cells.iter().map(|cell| cell.trim().to_owned()).collect())
}

/// 見出しの行とそろえ方を示す、`|---|:--:|--:|` のような行を読む。
fn alignment(cells: &[String]) -> Option<Vec<Align>> {
    cells
        .iter()
        .map(|cell| {
            let line = cell.trim_matches(':');
            if line.is_empty() || line.bytes().any(|b| b != b'-') {
                return None;
            }
            Some(match (cell.starts_with(':'), cell.ends_with(':')) {
                (true, true) => Align::Center,
                (false, true) => Align::End,
                _ => Align::Start,
            })
        })
        .collect()
}

/// `![説明](画像の名前){width=60%}` だけでできた行を読む。並べて書くと、横に並べる。
fn images(line: &str, vertical: bool) -> Option<Vec<Shown>> {
    let mut rest = line.trim();
    let mut images = vec![];
    while !rest.is_empty() {
        let (caption, tail) = rest.strip_prefix("![")?.split_once("](")?;
        let (name, mut tail) = tail.split_once(')')?;
        let mut width = None;
        if let Some((value, next)) = tail
            .strip_prefix("{width=")
            .and_then(|tail| tail.split_once("%}"))
        {
            width = Some(value.trim().parse::<f32>().ok()?.clamp(5., 100.) / 100.);
            tail = next;
        }
        let mut html = String::new();
        inlines(&mut html, caption.trim(), vertical);
        images.push(Shown {
            name: name.trim().into(),
            caption: html,
            width,
        });
        rest = tail.trim_start();
    }
    Some(images).filter(|images| !images.is_empty())
}

fn table(mut lines: Vec<Vec<String>>, vertical: bool) -> Table {
    let mut table = Table::default();
    let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
    let row = |cells: &[String]| {
        let mut row: Vec<_> = cells
            .iter()
            .map(|cell| {
                let mut out = String::new();
                inlines(&mut out, cell, vertical);
                out
            })
            .collect();
        row.resize(columns, String::new());
        row
    };
    if let Some(align) = lines.get(1).and_then(|cells| alignment(cells)) {
        table.align = align;
        table.header = Some(row(&lines[0]));
        lines.drain(..2);
    }
    table.align.resize(columns, Align::Start);
    table.rows = lines.iter().map(|cells| row(cells)).collect();
    table
}

pub struct Document {
    pub body: String,
    pub insets: Vec<Inset>,
    pub title: Option<String>,
}

/// 一行を一段落にする。`#` で始まる行は見出し、`- ` で始まる行は箇条書き、
/// `---` だけの行は区切りの線にする。両端が `|` の行が続くところは表にする。
pub fn parse(text: &str, vertical: bool, indented: bool) -> Document {
    let (mut body, mut title) = (String::new(), None);
    let mut insets = vec![];
    let mut listing = false;
    let mut lines = text.lines().map(str::trim_end).peekable();
    while let Some(line) = lines.next() {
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
        if let Some(first) = table_cells(line) {
            let mut rows = vec![first];
            while let Some(row) = lines.peek().and_then(|line| table_cells(line)) {
                rows.push(row);
                lines.next();
            }
            body.push_str(&inset_mark(insets.len()));
            insets.push(Inset::Table(table(rows, vertical)));
            continue;
        }
        if let Some(images) = images(line, vertical) {
            body.push_str(&inset_mark(insets.len()));
            insets.push(Inset::Figure(images));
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
    Document {
        body,
        insets,
        title,
    }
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
    fn piped_lines_make_tables() {
        let doc = parse(
            "前\n| 品《しな》 | 数 |\n|:---|---:|\n| a\\|b | 12 | 余り |\n|<|\n\n|一|\n後|",
            true,
            true,
        );
        assert_eq!(
            doc.body,
            format!("<p>前</p>{}{}<p>後|</p>", inset_mark(0), inset_mark(1))
        );
        let row = |cells: [&str; 3]| cells.map(String::from).to_vec();
        assert_eq!(
            doc.insets[0],
            Inset::Table(Table {
                header: Some(row(["<ruby>品<rt>しな</rt></ruby>", "数", ""])),
                rows: vec![
                    row(["a|b", "<span data-pine-tcy=\"true\">12</span>", "余り"]),
                    row(["&lt;", "", ""]),
                ],
                align: vec![Align::Start, Align::End, Align::Start],
            })
        );
        let plain = Table {
            header: None,
            rows: vec![vec!["一".into()]],
            align: vec![Align::Start],
        };
        assert_eq!(doc.insets[1], Inset::Table(plain));
    }

    #[test]
    fn lines_of_images_make_figures() {
        let doc = parse(
            "![海《うみ》](海 1.jpg){width=60%}\n![](a.png) ![b](b.png)\n文![c](c.png)\n![d](d.png){width=x%}",
            false,
            true,
        );
        let shown = |name: &str, caption: &str, width| Shown {
            name: name.into(),
            caption: caption.into(),
            width,
        };
        assert_eq!(
            doc.insets,
            [
                Inset::Figure(vec![shown(
                    "海 1.jpg",
                    "<ruby>海<rt>うみ</rt></ruby>",
                    Some(0.6)
                )]),
                Inset::Figure(vec![shown("a.png", "", None), shown("b.png", "b", None)]),
            ]
        );
        assert!(doc.body.contains("<p>文![c](c.png)</p>"));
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
