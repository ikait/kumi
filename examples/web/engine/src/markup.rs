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

/// 色の名前か `#rrggbb` を、CSS の色にする。
pub fn color(name: &str) -> Option<String> {
    Some(match name.trim() {
        "赤" | "red" => "#c00000".into(),
        "青" | "blue" => "#0b4f9e".into(),
        "緑" | "green" => "#1b6e3c".into(),
        "橙" | "orange" => "#c05a00".into(),
        "紫" | "purple" => "#6b3fa0".into(),
        "茶" | "brown" => "#7a4a1e".into(),
        "灰" | "gray" => "#666666".into(),
        hex => {
            let digits = hex.strip_prefix('#')?;
            let valid = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit());
            valid.then(|| hex.to_ascii_lowercase())?
        }
    })
}

/// `**太字**`、`[文字]{赤}`、`《《傍点》》` のように、囲んだ部分の書式を変える記法。
struct Wrapped<'a> {
    open: String,
    close: &'static str,
    inner: &'a str,
    rest: &'a str,
}

fn wrapped(text: &str) -> Option<Wrapped<'_>> {
    let enclosed = |open: &str, close: &str| {
        let inner = text.strip_prefix(open)?;
        let end = inner.find(close).filter(|&end| end > 0)?;
        Some((&inner[..end], &inner[end + close.len()..]))
    };
    if let Some((inner, rest)) = enclosed("**", "**") {
        return Some(Wrapped {
            open: "<span data-pine-style=\"font-weight:bold\">".into(),
            close: "</span>",
            inner,
            rest,
        });
    }
    if let Some((inner, rest)) = enclosed("《《", "》》") {
        return Some(Wrapped {
            open: "<em>".into(),
            close: "</em>",
            inner,
            rest,
        });
    }
    let (inner, rest) = enclosed("[", "]{")?;
    let (name, rest) = rest.split_once('}')?;
    Some(Wrapped {
        open: format!("<span data-pine-style=\"color:{}\">", color(name)?),
        close: "</span>",
        inner,
        rest,
    })
}

/// `｜親文字《よみ》` と `漢字《かんじ》` のルビ、太字、色、傍点を読む。閉じていない記号はそのまま残す。
fn inlines(out: &mut String, text: &str, vertical: bool) {
    // まだ書き出していない部分の始まりと、記号を探す位置。
    let (mut from, mut at) = (0, 0);
    while let Some(next) = text[at..].find(['《', '*', '[']) {
        at += next;
        if let Some(part) = wrapped(&text[at..]) {
            plain(out, &text[from..at], vertical);
            out.push_str(&part.open);
            inlines(out, part.inner, vertical);
            out.push_str(part.close);
            at = text.len() - part.rest.len();
            from = at;
            continue;
        }
        let before = &text[from..at];
        let mark = text[at..].chars().next().map_or(1, char::len_utf8);
        let reading = text[at..].strip_prefix('《').and_then(|inner| {
            let end = inner.find('》').filter(|&end| end > 0)?;
            Some(&inner[..end])
        });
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
        at += mark;
        if let (Some(reading), Some((start, base))) = (reading, base) {
            plain(out, &before[..start], vertical);
            ruby(out, base, reading);
            at += reading.len() + '》'.len_utf8();
            from = at;
        }
    }
    plain(out, &text[from..], vertical);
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

/// 箇条書きの項目。`body` の中では `ITEM` で始まる段落になる。
#[derive(Debug, PartialEq)]
pub struct Item {
    /// 番号付きの項目の番号。
    pub number: Option<u32>,
    /// 箇条書きの深さ。いちばん外側を 0 とする。
    pub level: usize,
    /// 行の始まりから文章までの長さ。本文の文字の大きさに対する倍率。
    pub indent: f32,
}

pub const ITEM: &str = "<p class=\"item\"";
/// 入れ子の深さの上限。
const LEVELS: usize = 5;

/// `- 項目` か `1. 項目` の行を、字下げの幅、番号、文章に分ける。
fn item_line(line: &str) -> Option<(usize, Option<u32>, &str)> {
    let content = line.trim_start_matches([' ', '\t', '　']);
    let width = |c| match c {
        '\t' => 4,
        '　' => 2,
        _ => 1,
    };
    let space = line[..line.len() - content.len()].chars().map(width).sum();
    if let Some(text) = ["- ", "* ", "+ "]
        .iter()
        .find_map(|mark| content.strip_prefix(mark))
    {
        return Some((space, None, text.trim()));
    }
    let digits = content.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=3).contains(&digits) {
        return None;
    }
    let text = [". ", ") "]
        .iter()
        .find_map(|mark| content[digits..].strip_prefix(mark))?;
    Some((space, content[..digits].parse().ok(), text.trim()))
}

/// 続いた項目の深さ、番号、字下げを決める。`room` は一行の長さで、深い項目でも文章を置く幅を残す。
fn list(lines: &[(usize, Option<u32>, &str)], base: f32, room: f32, vertical: bool) -> Vec<Item> {
    /// 同じ深さで続く、同じ種類の項目。
    struct Group {
        space: usize,
        number: Option<u32>,
        /// 番号の桁数で決まる、記号のための幅。
        width: f32,
        parent: Option<usize>,
    }
    let mut groups: Vec<Group> = vec![];
    let mut open: Vec<usize> = vec![];
    let mut items = vec![];
    for &(space, written, _) in lines {
        while open.len() > 1 && open.last().is_some_and(|&last| groups[last].space > space) {
            open.pop();
        }
        let deeper = open
            .last()
            .is_none_or(|&last| space >= groups[last].space + 2 && open.len() < LEVELS);
        let same = open
            .last()
            .is_some_and(|&last| groups[last].number.is_some() == written.is_some());
        if deeper || !same {
            if !deeper {
                open.pop();
            }
            groups.push(Group {
                space,
                number: None,
                width: 1.,
                parent: open.last().copied(),
            });
            open.push(groups.len() - 1);
        }
        let current = open[open.len() - 1];
        let group = &mut groups[current];
        // 「1.」だけを並べて書いた原稿も、順に数える。
        group.number = written.map(|written| match group.number {
            Some(last) if written <= last => last + 1,
            _ => written,
        });
        if let Some(number) = group.number {
            let digits = number.to_string().len();
            group.width = group.width.max(match digits {
                1 => 1.5,
                2 if vertical => 1.5,
                2 => 2.,
                _ => 2.5,
            });
        }
        items.push((current, group.number, open.len() - 1));
    }
    items
        .into_iter()
        .map(|(group, number, level)| {
            let mut indent = base;
            let mut next = Some(group);
            while let Some(index) = next {
                indent += groups[index].width;
                next = groups[index].parent;
            }
            Item {
                number,
                level,
                indent: indent.min(8.).min((room - 4.).max(0.)),
            }
        })
        .collect()
}

pub struct Document {
    pub body: String,
    pub insets: Vec<Inset>,
    pub items: Vec<Item>,
    pub title: Option<String>,
}

/// 一行を一段落にする。`#` で始まる行は見出し、`- ` や `1. ` で始まる行は箇条書き、
/// `---` だけの行は区切りの線にする。両端が `|` の行が続くところは表にする。
/// `room` は一行に入る文字の数。
pub fn parse(text: &str, vertical: bool, indented: bool, room: f32) -> Document {
    let (mut body, mut title) = (String::new(), None);
    let (mut insets, mut items) = (vec![], vec![]);
    let mut lines = text.lines().map(str::trim_end).peekable();
    while let Some(line) = lines.next() {
        if line.trim().is_empty() {
            continue;
        }
        if let Some(first) = item_line(line) {
            let mut found = vec![first];
            while let Some(line) = lines.peek() {
                if let Some(next) = item_line(line) {
                    found.push(next);
                } else if !line.trim().is_empty() {
                    break;
                }
                lines.next();
            }
            let base = f32::from(u8::from(indented));
            for (item, (.., content)) in list(&found, base, room, vertical).into_iter().zip(&found)
            {
                body.push_str(&format!(
                    "{ITEM} style=\"margin-inline-start:{}em;text-indent:0\">",
                    item.indent
                ));
                inlines(&mut body, content, vertical);
                // 空の項目にも一行分の場所を取る。
                body.push_str(if content.is_empty() {
                    "　</p>"
                } else {
                    "</p>"
                });
                items.push(item);
            }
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
            title = Some(plain_text(&inner));
        }
        body.push_str(&format!("<{tag}>{inner}</{tag}>"));
    }
    Document {
        body,
        insets,
        items,
        title,
    }
}

/// PDF の題名にするため、書式と読みを除いた文字だけを取り出す。
fn plain_text(html: &str) -> String {
    let mut out = String::new();
    for (index, part) in html.split('<').enumerate() {
        let (tag, text) = part.split_once('>').unwrap_or(("", part));
        if index == 0 || tag != "rt" {
            out.push_str(text);
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> String {
        parse(text, true, true, 30.).body
    }

    #[test]
    fn paragraphs_and_headings() {
        let doc = parse(
            "# 第一章｜春《はる》\n\n　本文。\n#印\n---",
            true,
            true,
            30.,
        );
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
        let item = |indent: f32, text: &str| {
            format!("<p class=\"item\" style=\"margin-inline-start:{indent}em;text-indent:0\">{text}</p>")
        };
        let doc = parse(
            "前\n- 一\n\n  1. 二《に》\n  1. 三\n* 四\n後\n10) 五\n-六\n1.5倍",
            true,
            false,
            30.,
        );
        let expected = [
            "<p>前</p>".into(),
            item(1., "一"),
            item(2.5, "<ruby>二<rt>に</rt></ruby>"),
            item(2.5, "三"),
            item(1., "四"),
            "<p>後</p>".into(),
            item(1.5, "五"),
        ];
        assert!(doc.body.starts_with(&expected.concat()), "{}", doc.body);
        assert!(doc.body.contains("<p>-六</p>"));
        let numbers: Vec<_> = doc.items.iter().map(|i| (i.number, i.level)).collect();
        assert_eq!(
            numbers,
            [
                (None, 0),
                (Some(1), 1),
                (Some(2), 1),
                (None, 0),
                (Some(10), 0)
            ]
        );
    }

    #[test]
    fn deep_items_leave_room_for_text() {
        let text: String = (0..20).map(|i| "  ".repeat(i) + "- 項目\n").collect();
        for (room, most) in [(40., 8.), (6., 2.), (3., 0.)] {
            let doc = parse(&text, false, true, room);
            assert_eq!(doc.items.len(), 20);
            assert!(doc.items.iter().all(|item| item.indent <= most));
        }
    }

    #[test]
    fn weight_and_color_can_be_nested() {
        let bold = |text: &str| format!("<span data-pine-style=\"font-weight:bold\">{text}</span>");
        let red = |text: &str| format!("<span data-pine-style=\"color:#c00000\">{text}</span>");
        assert_eq!(
            body("前**重要[な漢字《かんじ》]{赤}**後"),
            format!(
                "<p>前{}後</p>",
                bold(&format!(
                    "重要{}",
                    red("な<ruby>漢字<rt>かんじ</rt></ruby>")
                ))
            )
        );
        assert_eq!(
            body("[**a**]{red}"),
            format!(
                "<p>{}</p>",
                red(&bold("<span data-pine-tcy=\"true\">a</span>"))
            )
        );
        // 閉じていない記号と、知らない色はそのまま残す。
        assert_eq!(
            body("**あ [い]{う} [え](お)*か"),
            "<p>**あ [い]{う} [え](お)*か</p>"
        );
        assert_eq!(
            parse("# **重《じゅう》要**&[色]{#ABCDEF}", true, true, 30.)
                .title
                .as_deref(),
            Some("重要&色")
        );
    }

    #[test]
    fn piped_lines_make_tables() {
        let doc = parse(
            "前\n| 品《しな》 | 数 |\n|:---|---:|\n| a\\|b | 12 | 余り |\n|<|\n\n|一|\n後|",
            true,
            true,
            30.,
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
            30.,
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
        assert_eq!(parse("12月", false, true, 30.).body, "<p>12月</p>");
    }

    #[test]
    fn markup_is_escaped() {
        assert_eq!(body("<b>&\u{1}"), "<p>&lt;b&gt;&amp;</p>");
    }
}
