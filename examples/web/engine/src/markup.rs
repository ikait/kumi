//! 入力欄の文章を、kumi-core が読む XHTML に変換する。

use serde::Deserialize;

use crate::chart::{Chart, Kind};
use crate::text::{latin, Family};

/// 縦書きで横に並べる、短い数字と記号。
fn upright_together(run: &str) -> bool {
    let digits = run.bytes().all(|b| b.is_ascii_digit());
    (run.len() <= 2 && digits)
        || matches!(run, "!!" | "!?" | "??" | "?!" | "!" | "?")
        || (run.len() == 1 && run.as_bytes()[0].is_ascii_alphabetic())
}

/// 原稿の中の範囲。先頭からのバイト数で表す。
pub type Place = (u32, u32);

/// XHTML と、その文字が原稿のどこから来たかの対応。
#[derive(Clone, Debug, Default)]
pub struct Text {
    pub html: String,
    /// `html` の、要素の外にある文字ごとの範囲。
    pub places: Vec<Place>,
}

impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool {
        self.html == other.html
    }
}

impl From<&str> for Text {
    fn from(html: &str) -> Self {
        Self {
            html: html.into(),
            places: vec![],
        }
    }
}

impl Text {
    fn push_str(&mut self, html: &str) {
        self.html.push_str(html);
    }

    /// 文字のない行にも、一行分の場所を取る。
    pub fn blank(at: u32) -> Self {
        Self {
            html: "　".into(),
            places: vec![(at, at)],
        }
    }

    fn append(&mut self, other: Self) {
        self.html.push_str(&other.html);
        self.places.extend(other.places);
    }
}

/// 原稿の一部を書き出す先。渡された文字列の番地から、原稿の中の位置を求める。
struct Out<'a> {
    text: Text,
    base: &'a str,
    /// `base` が原稿の写しのとき、バイトごとの元の範囲。
    origin: Option<&'a [Place]>,
}

impl<'a> Out<'a> {
    fn new(base: &'a str) -> Self {
        Self {
            text: Text::default(),
            base,
            origin: None,
        }
    }

    fn push_str(&mut self, html: &str) {
        self.text.push_str(html);
    }

    fn escape(&mut self, part: &str) {
        let start = offset(self.base, part);
        for (at, c) in part.char_indices() {
            match c {
                '&' => self.push_str("&amp;"),
                '<' => self.push_str("&lt;"),
                '>' => self.push_str("&gt;"),
                // XML に書けない文字は捨てる。
                c if c.is_control() && c != '\t' => continue,
                '\u{fffe}' | '\u{ffff}' => continue,
                c => self.text.html.push(c),
            }
            let at = start + at;
            let place = match self.origin {
                Some(origin) => origin.get(at).copied().unwrap_or_default(),
                None => (at as u32, (at + c.len_utf8()) as u32),
            };
            self.text.places.push(place);
        }
    }
}

/// `part` が `base` の何バイト目から始まるか。`part` は `base` の一部でなければならない。
fn offset(base: &str, part: &str) -> usize {
    (part.as_ptr() as usize).saturating_sub(base.as_ptr() as usize)
}

fn plain(out: &mut Out, text: &str, vertical: bool) {
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        // 「É」のような文字も、欧文の語の一部とする。
        let western = |c: char| c.is_ascii_graphic() || (!c.is_ascii() && latin(c));
        let word = western(first);
        let end = rest
            .find(|c: char| western(c) != word)
            .unwrap_or(rest.len());
        let (run, next) = rest.split_at(end);
        let together = vertical && word && upright_together(run);
        if together {
            out.push_str("<span data-kumi-tcy=\"true\">");
        }
        out.escape(run);
        if together {
            out.push_str("</span>");
        }
        rest = next;
    }
}

fn kanji(c: char) -> bool {
    matches!(c, '々' | '〆' | '〇' | 'ヶ' | '㐀'..='鿿' | '豈'..='﫿' | '\u{20000}'..='\u{323af}')
}

fn ruby(out: &mut Out, base: &str, reading: &str) {
    out.push_str("<ruby>");
    out.escape(base);
    out.push_str("<rt>");
    out.escape(reading);
    out.push_str("</rt></ruby>");
}

/// 名前を付けた色。
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Swatch {
    pub name: String,
    pub value: String,
}

/// 文字の並びを読むための条件。
#[derive(Clone, Copy, Default)]
pub struct Notation<'a> {
    pub vertical: bool,
    /// 利用者が登録した色。
    pub colors: &'a [Swatch],
    /// リンクの文字の色。None なら、前後の文字と同じ色にする。
    pub link: Option<[u8; 3]>,
}

impl Notation<'_> {
    /// 登録した色の名前を先に探す。
    pub fn color(&self, name: &str) -> Option<String> {
        let name = name.trim();
        let own = self.colors.iter().find(|swatch| swatch.name.trim() == name);
        own.map_or_else(|| color(name), |swatch| color(&swatch.value))
    }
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

/// `[文字]{赤 size=150% font=ゴシック}` の `{` と `}` の間を読む。
#[derive(Debug, Default, PartialEq)]
struct Look {
    color: Option<String>,
    /// 前後の文字の大きさに対する割合。
    size: Option<f32>,
    family: Option<Family>,
}

impl Look {
    /// 読めない記述が一つでもあれば None とし、原稿の文字をそのまま見せる。
    fn read(inside: &str, notation: Notation) -> Option<Self> {
        // 登録した色の名前には、空白を含むものがある。
        if let Some(color) = notation.color(inside) {
            return Some(Self {
                color: Some(color),
                ..Self::default()
            });
        }
        let mut look = Self::default();
        let mut names = vec![];
        let inside = joined(inside);
        for word in inside.split([' ', '　', '\t', ',', '、']) {
            match word.split_once('=') {
                _ if word.is_empty() => {}
                Some(("size", value)) => {
                    let size = value.strip_suffix('%')?.parse::<f32>().ok()?;
                    look.size = Some(size).filter(|size| (25. ..=400.).contains(size));
                    look.size?;
                }
                Some(("font", value)) => {
                    look.family = Some(match value {
                        "本文" | "body" => Family::Body,
                        "見出し" | "heading" => Family::Heading,
                        "明朝" | "mincho" => Family::Mincho,
                        "ゴシック" | "gothic" => Family::Gothic,
                        _ => return None,
                    });
                }
                Some(_) => return None,
                None => names.push(word),
            }
        }
        if !names.is_empty() {
            look.color = Some(notation.color(&names.join(" "))?);
        }
        (look != Self::default()).then_some(look)
    }

    fn style(&self) -> String {
        let color = self.color.iter().map(|color| format!("color:{color}"));
        let size = self.size.iter().map(|size| format!("font-size:{size}%"));
        let family = self.family.iter();
        let family = family.map(|family| format!("font-family:{}", family.name()));
        let all: Vec<_> = color.chain(size).chain(family).collect();
        all.join(";")
    }
}

/// `open` で始まる `text` の、対になる `close` までと、その後に分ける。
fn matching(text: &str, open: char, close: char) -> Option<(&str, &str)> {
    let mut depth = 0;
    for (at, c) in text.char_indices() {
        if c == open {
            depth += 1;
        } else if c == close {
            depth -= 1;
            if depth == 0 {
                return Some((&text[open.len_utf8()..at], &text[at + close.len_utf8()..]));
            }
        }
    }
    None
}

/// `[` で始まる `text` の、書式かリンクを付ける文字と、`{` か `(` からの続き。
fn bracketed(text: &str) -> Option<(&str, &str)> {
    let first = text.strip_prefix('[')?;
    let whole = matching(text, '[', ']');
    let found = whole.filter(|(_, rest)| rest.starts_with(['{', '(']));
    // 文字の中の括弧の数が合わないときは、最初に `]{` か `](` が続くところまでとする。
    let nearest = || {
        let end = [first.find("]{"), first.find("](")];
        let end = end.into_iter().flatten().min()?;
        let (inner, rest) = (&first[..end], &first[end + 1..]);
        (!inner.contains('[')).then_some((inner, rest))
    };
    (found.or_else(nearest)).filter(|(inner, _)| !inner.is_empty())
}

/// リンクに使える URL か。
fn linkable(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let schemes = ["https://", "http://", "mailto:"];
    let rest = schemes.iter().find_map(|scheme| lower.strip_prefix(scheme));
    rest.is_some_and(|rest| !rest.is_empty())
        && url.len() <= 2000
        && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// PDF にも書けるよう、英数字と記号のほかは `%E3` のような形にして、属性の値にする。
fn attribute(url: &str) -> String {
    let mut out = String::new();
    for c in url.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' | '>' | '"' => out.push_str(&format!("%{:02X}", c as u32)),
            c if c.is_ascii() => out.push(c),
            c => {
                let mut bytes = [0; 4];
                for byte in c.encode_utf8(&mut bytes).bytes() {
                    out.push_str(&format!("%{byte:02X}"));
                }
            }
        }
    }
    out
}

/// `**太字**`、`[文字]{赤}`、`[文字](URL)`、`《《傍点》》` のように、囲んだ部分の書式を変える記法。
struct Wrapped<'a> {
    open: String,
    close: &'static str,
    /// リンクの中には、リンクを書けない。
    linked: bool,
    inner: &'a str,
    rest: &'a str,
}

fn wrapped<'a>(text: &'a str, notation: Notation, linked: bool) -> Option<Wrapped<'a>> {
    let enclosed = |open: &str, close: &str| {
        let inner = text.strip_prefix(open)?;
        let end = inner.find(close).filter(|&end| end > 0)?;
        Some((&inner[..end], &inner[end + close.len()..]))
    };
    if let Some((inner, rest)) = enclosed("**", "**") {
        return Some(Wrapped {
            open: "<span data-kumi-style=\"font-weight:bold\">".into(),
            close: "</span>",
            linked: false,
            inner,
            rest,
        });
    }
    if let Some((inner, rest)) = enclosed("《《", "》》").map(|(inner, rest)| {
        // 最後の文字にルビがあると「》」が三つ続く。一つ目はルビの終わりとする。
        match rest.strip_prefix('》') {
            Some(after) if inner.matches('《').count() > inner.matches('》').count() => {
                (&text["《《".len()..][..inner.len() + "》".len()], after)
            }
            _ => (inner, rest),
        }
    }) {
        return Some(Wrapped {
            open: "<em>".into(),
            close: "</em>",
            linked: false,
            inner,
            rest,
        });
    }
    let (inner, rest) = bracketed(text)?;
    if rest.starts_with('(') && !linked {
        let (url, rest) = matching(rest, '(', ')').filter(|(url, _)| linkable(url))?;
        let url = attribute(url);
        let (open, close) = match notation.link {
            Some([red, green, blue]) => (
                format!("<a href=\"{url}\"><span data-kumi-style=\"color:#{red:02x}{green:02x}{blue:02x}\">"),
                "</span></a>",
            ),
            None => (format!("<a href=\"{url}\">"), "</a>"),
        };
        return Some(Wrapped {
            open,
            close,
            linked: true,
            inner,
            rest,
        });
    }
    let (inside, rest) = rest.strip_prefix('{')?.split_once('}')?;
    let style = Look::read(inside, notation)?.style();
    Some(Wrapped {
        open: format!("<span data-kumi-style=\"{style}\">"),
        close: "</span>",
        linked: false,
        inner,
        rest,
    })
}

/// `｜親文字《よみ》` と `漢字《かんじ》` のルビ、太字、色、リンク、傍点を読む。閉じていない記号はそのまま残す。
fn inlines(out: &mut Out, text: &str, notation: Notation) {
    within(out, text, notation, false);
}

/// `linked` は、リンクの中を読んでいることを表す。
fn within(out: &mut Out, text: &str, notation: Notation, linked: bool) {
    // まだ書き出していない部分の始まりと、記号を探す位置。
    let (mut from, mut at) = (0, 0);
    while let Some(next) = text[at..].find(['《', '*', '[']) {
        at += next;
        // 文の途中に書いた画像は、リンクにしない。
        let linked = linked || text[..at].ends_with('!');
        if let Some(part) = wrapped(&text[at..], notation, linked) {
            plain(out, &text[from..at], notation.vertical);
            out.push_str(&part.open);
            within(out, part.inner, notation, linked || part.linked);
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
            plain(out, &before[..start], notation.vertical);
            ruby(out, base, reading);
            at += reading.len() + '》'.len_utf8();
            from = at;
        }
    }
    plain(out, &text[from..], notation.vertical);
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
    /// 次のページでも繰り返す見出しの行。
    pub header: Vec<Vec<Spanned>>,
    pub rows: Vec<Vec<Spanned>>,
    /// 列ごとのそろえ方。列の数と同じ長さ。
    pub align: Vec<Align>,
    /// 列ごとの、表の幅に対する割合。指定がない列は、内容に合わせて決める。
    pub widths: Vec<Option<f32>>,
    /// 結合の記号のうち、つなぐ相手がないか、長方形にならないものがある。
    pub broken: bool,
    /// 原稿の中の始まり。
    pub start: u32,
}

/// 表のセルと、結合して占める行と列の数。ほかのセルに含まれる場所では、どちらも 0 とする。
#[derive(Clone, Debug, PartialEq)]
pub struct Spanned {
    pub text: Text,
    pub rows: usize,
    pub columns: usize,
}

/// 紙面に置く画像。
#[derive(Debug, PartialEq)]
pub struct Shown {
    pub name: String,
    /// 段落の中に置ける XHTML。
    pub caption: Text,
    /// 本文の幅に対する割合。
    pub width: Option<f32>,
    /// 原稿の中の、この画像の記述。
    pub place: Place,
}

/// 紙面の中の長さ。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Measure {
    /// 文字を置く範囲の幅か高さに対する割合。
    Share(f32),
    Millimetres(f32),
    /// 用紙の幅か高さ。
    Paper,
}

/// 紙面の中の、左右か上下の位置。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Position {
    /// 文字を置く範囲の左端か上端からの長さ。
    At(Measure),
    /// 文字を置く範囲の左端か上端、中央、右端か下端にそろえる。
    Start,
    Center,
    End,
    /// 用紙の端にそろえる。
    StartEdge,
    EndEdge,
}

/// 指定できる最後のページ番号。ページの数だけ場所を取るので、上限を設ける。
const LAST_PAGE: usize = 9999;

/// 枠を置くページ。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sheet {
    Cover,
    Number(usize),
}

/// `{x=右 y=上 width=40%}` のように書いた、枠の置き方。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placement {
    pub x: Option<Position>,
    pub y: Option<Position>,
    pub width: Option<Measure>,
    pub height: Option<Measure>,
    /// 指定がなければ、原稿の中で前後にある文章と同じページに置く。
    pub sheet: Option<Sheet>,
    /// 囲みの地の色と線の色。線を引かないときは空にする。
    pub background: Option<String>,
    pub border: Option<String>,
    /// 読めなかった記述。
    pub unread: Vec<String>,
}

/// 本文から離して、紙面の好きな場所に置く枠。
#[derive(Debug, PartialEq)]
pub struct Frame {
    pub content: Framed,
    pub placement: Placement,
    /// 書式と読みを除いた、囲みの題名か画像の名前。
    pub name: String,
    /// 原稿の中の、この枠の記述。
    pub place: Place,
}

#[derive(Debug, PartialEq)]
pub enum Framed {
    Story(Section),
    Photo(Shown),
}

fn measure(value: &str) -> Option<Measure> {
    if matches!(value, "用紙" | "paper") {
        return Some(Measure::Paper);
    }
    let number = |value: &str| value.parse::<f32>().ok().filter(|v| v.is_finite());
    if let Some(value) = value.strip_suffix('%') {
        return Some(Measure::Share(number(value)?.clamp(-200., 300.) / 100.));
    }
    let value = value.strip_suffix("mm")?;
    Some(Measure::Millimetres(number(value)?.clamp(-600., 600.)))
}

/// `=` の前後と `%` の前の空白を除き、一つの記述を一つの語にする。
fn joined(inside: &str) -> String {
    let mut out = String::new();
    for c in inside.chars() {
        if matches!(c, '=' | '%') {
            out.truncate(out.trim_end().len());
        } else if c.is_whitespace() && out.ends_with('=') {
            continue;
        }
        out.push(c);
    }
    out
}

impl Placement {
    /// `{` と `}` の間を読む。枠の置き方を書いたものでなければ None とする。
    fn read(inside: &str) -> Option<Self> {
        let mut placement = Self::default();
        let inside = joined(inside);
        let words = inside.split([' ', '　', '\t', ',', '、']);
        for word in words.filter(|word| !word.is_empty()) {
            if matches!(word, "全面" | "full") {
                (placement.x, placement.y) = (Some(Position::StartEdge), Some(Position::StartEdge));
                (placement.width, placement.height) = (Some(Measure::Paper), Some(Measure::Paper));
                continue;
            }
            let (key, value) = word.split_once('=')?;
            if placement.set(key, value).is_none() {
                placement.unread.push(word.into());
            }
        }
        Some(placement).filter(|placement| *placement != Self::default())
    }

    fn set(&mut self, key: &str, value: &str) -> Option<()> {
        let size = |value| {
            measure(value).filter(|size| match size {
                Measure::Share(size) | Measure::Millimetres(size) => *size > 0.,
                Measure::Paper => true,
            })
        };
        match key {
            "x" => {
                self.x = Some(match value {
                    "左" | "left" => Position::Start,
                    "中央" | "center" => Position::Center,
                    "右" | "right" => Position::End,
                    "左端" | "left-edge" => Position::StartEdge,
                    "右端" | "right-edge" => Position::EndEdge,
                    _ => Position::At(measure(value)?),
                });
            }
            "y" => {
                self.y = Some(match value {
                    "上" | "top" => Position::Start,
                    "中央" | "center" => Position::Center,
                    "下" | "bottom" => Position::End,
                    "上端" | "top-edge" => Position::StartEdge,
                    "下端" | "bottom-edge" => Position::EndEdge,
                    _ => Position::At(measure(value)?),
                });
            }
            "width" => self.width = Some(size(value)?),
            "height" => self.height = Some(size(value)?),
            "page" => {
                self.sheet = Some(match value {
                    "表紙" | "cover" => Sheet::Cover,
                    _ => Sheet::Number(
                        value
                            .parse()
                            .ok()
                            .filter(|page| (1..=LAST_PAGE).contains(page))?,
                    ),
                });
            }
            "background" => self.background = Some(value.into()),
            "border" => {
                let none = matches!(value, "なし" | "none");
                self.border = Some(if none { String::new() } else { value.into() });
            }
            _ => return None,
        }
        Some(())
    }

    /// 本文から離して置くことを示す記述がある。
    fn detached(&self) -> bool {
        self.x.is_some() || self.y.is_some() || self.height.is_some() || self.sheet.is_some()
    }
}

/// 囲みを始める行の、`[囲み]` の後の部分。
fn box_line(line: &str) -> Option<&str> {
    let line = line.trim();
    ["[囲み]", "［囲み］"]
        .iter()
        .find_map(|mark| line.strip_prefix(mark))
}

fn box_end(line: &str) -> bool {
    matches!(line.trim(), "[囲み終わり]" | "［囲み終わり］")
}

/// 囲みの最初の行から後の `lines` の中で、囲みを閉じる行の番号。
fn closing(lines: &[&str]) -> Option<usize> {
    let end = lines
        .iter()
        .position(|line| box_end(line) || box_line(line).is_some())?;
    box_end(lines[end]).then_some(end)
}

/// 行の終わりにある `{…}` の置き方を分ける。
fn placed(line: &str) -> (&str, Placement) {
    let found = line
        .trim_end()
        .strip_suffix('}')
        .and_then(|rest| rest.rsplit_once('{'))
        // `[文字]{size=150%}` は、題名の最後の文字の書式。
        .filter(|(rest, inside)| {
            let inside = joined(inside);
            let styled = |key| inside.starts_with(key) || inside.contains(&format!(" {key}"));
            !(rest.ends_with(']') && (styled("size=") || styled("font=")))
        })
        .and_then(|(rest, inside)| Some((rest, Placement::read(inside)?)));
    found.unwrap_or((line, Placement::default()))
}

/// 本文の中で、枠が書いてある場所を示す印。
pub const FRAME: &str = "<!--frame-->";

/// 本文に差し込むもの。
#[derive(Debug, PartialEq)]
pub enum Inset {
    Table(Table),
    /// 横に並べる画像。
    Figure(Vec<Shown>),
    Chart(Chart),
}

/// `body` の中で、表と画像の場所を示す要素。原稿の `<` は変換するので、原稿からは書けない。
pub fn inset_mark(index: usize) -> String {
    format!("<kumi-inset index=\"{index}\"/>")
}

/// 表の一つのセル。`\|` を `|` に直した文字と、バイトごとの元の範囲を持つ。
struct Cell {
    text: String,
    origin: Vec<Place>,
    /// 文字がないときに、カーソルを置く位置。
    at: u32,
    joins: Option<Joins>,
}

/// 左か上のセルとの結合。
#[derive(Clone, Copy, PartialEq)]
enum Joins {
    Left,
    Up,
}

impl Cell {
    fn xhtml(&self, notation: Notation) -> Text {
        if self.text.is_empty() {
            return Text::blank(self.at);
        }
        let mut out = Out::new(&self.text);
        out.origin = Some(&self.origin);
        inlines(&mut out, &self.text, notation);
        out.text
    }
}

/// `| 品名 | 数 |` のように、両端が `|` の行をセルに分ける。
fn table_cells(line: &str, start: usize) -> Option<Vec<Cell>> {
    let trimmed = line.trim();
    let start = start + offset(line, trimmed) + 1;
    let inner = trimmed.strip_prefix('|')?.strip_suffix('|')?;
    if inner.is_empty() || inner.ends_with('\\') {
        return None;
    }
    let mut cells = vec![];
    let mut from = 0;
    let bars = inner.match_indices('|').map(|(at, _)| at);
    for end in bars.chain([inner.len()]) {
        if end < inner.len() && inner[..end].ends_with('\\') {
            continue;
        }
        let raw = &inner[from..end];
        let content = raw.trim();
        // 空のセルでは、区切りの後の空白を一つ残した位置に書き込む。
        let at = start + from + usize::from(raw.starts_with(' '));
        let first = start + from + offset(raw, content);
        let (mut text, mut origin) = (String::new(), vec![]);
        let mut chars = content.char_indices().peekable();
        while let Some((at, mut c)) = chars.next() {
            let mut length = c.len_utf8();
            let marker = matches!(content, "\\<" | "\\^");
            if let Some((_, next)) = (c == '\\')
                .then(|| chars.next_if(|next| marker || next.1 == '|'))
                .flatten()
            {
                (c, length) = (next, 2);
            }
            let place = ((first + at) as u32, (first + at + length) as u32);
            text.push(c);
            origin.resize(text.len(), place);
        }
        cells.push(Cell {
            text,
            origin,
            at: at as u32,
            joins: match content {
                "<" => Some(Joins::Left),
                "^" => Some(Joins::Up),
                _ => None,
            },
        });
        from = end + 1;
    }
    Some(cells)
}

/// 先頭の「:」と「-」の並び。
fn mark(cell: &str) -> &str {
    &cell[..cell.find(|c| !matches!(c, ':' | '-')).unwrap_or(cell.len())]
}

/// 見出しとの境で、そろえ方と幅を示す `|---|:--:|--: 30%|` のような行を読む。
fn alignment(cells: &[Cell]) -> Option<Vec<(Align, Option<f32>)>> {
    let read = |cell: &Cell| {
        let cell = cell.text.as_str();
        let mark = mark(cell);
        let width = &cell[mark.len()..];
        let line = mark.trim_matches(':');
        if line.is_empty() || line.contains(':') {
            return None;
        }
        let width = match width.trim() {
            "" => None,
            width => {
                let share: f32 = width.strip_suffix(['%', '％'])?.trim_end().parse().ok()?;
                Some((0. ..=100.).contains(&share).then_some(share / 100.)?)
            }
        };
        let align = match (mark.starts_with(':'), mark.ends_with(':')) {
            (true, true) => Align::Center,
            (false, true) => Align::End,
            _ => Align::Start,
        };
        Some((align, width.filter(|width| *width > 0.)))
    };
    cells.iter().map(read).collect()
}

/// 見出しとの境になる行の番号。境が最初の行にあれば、見出しのない表とする。
/// 二行目のほかでは、表の中身の「-」と読み違えないよう、どのセルにも `---` か `--:` のような三文字以上が要る。
fn rule_row(lines: &[Vec<Cell>]) -> Option<usize> {
    let rule = |(index, cells): (usize, &Vec<Cell>)| {
        alignment(cells).is_some()
            && (index == 1 || cells.iter().all(|cell| mark(&cell.text).len() > 2))
            && lines.len() > 1
    };
    lines.iter().enumerate().position(rule)
}

/// 結合の記号を読み、セルが占める行と列の数を決める。長方形にならない結合では、記号を文字のまま残す。
fn spans(lines: &[Vec<Cell>], columns: usize, notation: Notation) -> (Vec<Vec<Spanned>>, bool) {
    let joins = |row: usize, column: usize| lines[row].get(column).and_then(|cell| cell.joins);
    let mut owners: Vec<Vec<(usize, usize)>> = vec![];
    for row in 0..lines.len() {
        owners.push(vec![]);
        for column in 0..columns {
            let owner = match joins(row, column) {
                Some(Joins::Left) if column > 0 => owners[row][column - 1],
                Some(Joins::Up) if row > 0 => owners[row - 1][column],
                _ => (row, column),
            };
            owners[row].push(owner);
        }
    }
    let places = || (0..lines.len()).flat_map(|row| (0..columns).map(move |column| (row, column)));
    // 結合した範囲の、右下のセルと、含むセルの数。
    let mut areas = std::collections::HashMap::new();
    for (row, column) in places() {
        let area = areas.entry(owners[row][column]).or_insert((row, column, 0));
        *area = (area.0.max(row), area.1.max(column), area.2 + 1);
    }
    let whole = |owner: (usize, usize)| {
        let (bottom, right, count) = areas[&owner];
        (bottom + 1).saturating_sub(owner.0) * (right + 1).saturating_sub(owner.1) == count
    };
    let mut broken = false;
    let mut rows: Vec<Vec<Spanned>> = vec![];
    for (row, column) in places() {
        if column == 0 {
            rows.push(vec![]);
        }
        let owner = owners[row][column];
        let whole = whole(owner);
        let own = owner == (row, column);
        broken |= joins(row, column).is_some() && (own || !whole);
        let (bottom, right, _) = areas[&owner];
        let (rows_count, columns_count) = match (own, whole) {
            (true, true) => (bottom + 1 - row, right + 1 - column),
            (false, true) => (0, 0),
            _ => (1, 1),
        };
        let text = match lines[row].get(column) {
            _ if rows_count == 0 => Text::default(),
            Some(cell) => cell.xhtml(notation),
            None => Text::from("　"),
        };
        rows[row].push(Spanned {
            text,
            rows: rows_count,
            columns: columns_count,
        });
    }
    (rows, broken)
}

/// `![説明](画像の名前){width=60%}` だけでできた行を読む。並べて書くと、横に並べる。
/// 置く場所を書いた画像には、その置き方を添える。
fn images(source: &str, line: &str, notation: Notation) -> Option<Vec<(Shown, Option<Placement>)>> {
    let mut rest = line.trim();
    let mut images = vec![];
    while !rest.is_empty() {
        let start = offset(source, rest) as u32;
        let (caption, tail) = rest.strip_prefix("![")?.split_once("](")?;
        let (name, mut tail) = tail.split_once(')')?;
        let mut width = None;
        let mut placement = None;
        if let Some((inside, next)) = tail.strip_prefix('{').and_then(|tail| tail.split_once('}')) {
            let read = Placement::read(inside)?;
            if read.detached() {
                placement = Some(read);
            } else {
                match read.width {
                    Some(Measure::Share(share)) if read.unread.is_empty() => {
                        width = Some(share.clamp(0.05, 1.));
                    }
                    _ => return None,
                }
            }
            tail = next;
        }
        let mut out = Out::new(source);
        inlines(&mut out, caption.trim(), notation);
        let shown = Shown {
            name: name.trim().into(),
            caption: out.text,
            width,
            place: (start, offset(source, tail) as u32),
        };
        images.push((shown, placement));
        rest = tail.trim_start();
    }
    Some(images).filter(|images| !images.is_empty())
}

/// `[棒グラフ] 題名{width=60%}` の行を、種類、題名、幅に分ける。
fn chart_line(line: &str) -> Option<(Kind, &str, Option<f32>)> {
    let line = line.trim();
    let (kind, rest) = line
        .strip_prefix('[')
        .and_then(|rest| rest.split_once(']'))
        .or_else(|| line.strip_prefix('［')?.split_once('］'))?;
    let kind = Kind::named(kind)?;
    let sized = rest
        .strip_suffix("%}")
        .and_then(|rest| rest.rsplit_once("{width="))
        .and_then(|(rest, width)| Some((rest, width.trim().parse::<f32>().ok()?)));
    Some(match sized {
        Some((title, width)) if width.is_finite() => {
            (kind, title.trim(), Some(width.clamp(5., 100.) / 100.))
        }
        _ => (kind, rest.trim(), None),
    })
}

fn chart(
    (kind, title, width): (Kind, &str, Option<f32>),
    source: &str,
    mut rows: Vec<Vec<Cell>>,
    notation: Notation,
    place: Place,
) -> Chart {
    let ruled = rows.get(1).is_some_and(|cells| alignment(cells).is_some());
    if ruled {
        rows.remove(1);
    }
    let mut out = Out::new(source);
    inlines(&mut out, title, notation);
    let cells = |row: &Vec<Cell>| -> Vec<_> {
        let bare = |cell: &Cell| bare(&cell.text, notation.colors);
        row.iter().map(bare).collect()
    };
    let rows = rows.iter().map(cells).collect();
    let name = bare(title, notation.colors);
    Chart::new(kind, out.text, name, width, rows, ruled, place)
}

fn table(mut lines: Vec<Vec<Cell>>, start: u32, notation: Notation) -> Table {
    let columns = lines.iter().map(Vec::len).max().unwrap_or(0);
    let place = rule_row(&lines);
    let count = place.unwrap_or(0);
    let rule = place.and_then(|place| alignment(&lines.remove(place)));
    let mut rule = rule.unwrap_or_default();
    rule.resize(columns, Default::default());
    let (align, widths) = rule.into_iter().unzip();
    let body = lines.split_off(count);
    // 見出しの行は、色で塗ることがある。
    let plain = Notation {
        link: None,
        ..notation
    };
    let (header, broken) = spans(&lines, columns, plain);
    let (rows, broken_rows) = spans(&body, columns, notation);
    Table {
        header,
        rows,
        align,
        widths,
        broken: broken || broken_rows,
        start,
    }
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

/// 本文の中の見出し。
#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    /// 書式と読みを除いた文字。
    pub text: String,
    /// 章の見出しを 0 とした深さ。文書の題名は None とする。
    pub depth: Option<usize>,
}

/// 新しいページから始まる、ひと続きの本文。
#[derive(Debug, Default, PartialEq)]
pub struct Section {
    pub body: Text,
    pub insets: Vec<Inset>,
    pub items: Vec<Item>,
    /// `body` にある見出し。出る順に並ぶ。
    pub headings: Vec<Heading>,
    /// `body` の `FRAME` の場所に書いてある枠。出る順に並ぶ。
    pub frames: Vec<Frame>,
}

#[derive(Debug, Default)]
pub struct Document {
    pub sections: Vec<Section>,
    /// 書式と読みを除いた題名。
    pub title: Option<String>,
    /// 表紙に置く題名の XHTML。
    pub cover: String,
    /// ページを指定した枠。
    pub pinned: Vec<Frame>,
}

/// 原稿の読み方。
#[derive(Clone, Copy, Default)]
pub struct Reading<'a> {
    pub vertical: bool,
    pub colors: &'a [Swatch],
    /// リンクの文字の色。
    pub link: Option<[u8; 3]>,
    /// 書式で段落の先頭を字下げする。
    pub indented: bool,
    /// 一行に入る文字の数。
    pub room: f32,
    /// 文書の題名。空なら、原稿の最初の見出しを使う。
    pub title: &'a str,
    /// 表紙を付ける。題名を本文の最初で繰り返さない。
    pub cover: bool,
    /// 章の見出しを新しいページから始める。
    pub chapter_breaks: bool,
    /// 編集しているカーソルの位置。空の行でも、カーソルのある行には一行分の場所を取る。
    pub caret: Option<usize>,
}

/// 引用の字下げ。本文の文字の大きさに対する倍率。
const QUOTE: f32 = 2.;

/// `> 文章` の行の、文章の部分。
fn quote_line(line: &str) -> Option<&str> {
    line.strip_prefix('>')?.strip_prefix([' ', '　'])
}

/// `# 見出し` の行を、段階と文章に分ける。
fn heading_line(line: &str) -> Option<(usize, &str)> {
    let level = line.bytes().take_while(|&b| b == b'#').count();
    let content = (1..=3)
        .contains(&level)
        .then(|| line[level..].strip_prefix([' ', '　']))??;
    Some((level, content.trim())).filter(|(_, content)| !content.is_empty())
}

fn page_break(line: &str) -> bool {
    let line = line.trim();
    (line.len() >= 3 && line.bytes().all(|b| b == b'=')) || line == "［＃改ページ］"
}

/// `<p>` と `</p>` の間に置く XHTML にする。改行した後は次の段落にする。
pub fn inline(text: &str, notation: Notation) -> String {
    let mut out = Out::new(text);
    for (index, line) in text.trim().lines().enumerate() {
        if index > 0 {
            out.push_str("</p><p>");
        }
        inlines(&mut out, line.trim(), notation);
    }
    out.text.html
}

/// 書式と読みのない文字を、段落の中に置く XHTML にする。
pub fn literal(text: &str, vertical: bool) -> String {
    let mut out = Out::new(text);
    plain(&mut out, text, vertical);
    out.text.html
}

/// 書式、読み、改行を除いた文字にする。
pub fn bare(text: &str, colors: &[Swatch]) -> String {
    let notation = Notation {
        vertical: false,
        colors,
        link: None,
    };
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let line = plain_text(&inline(line, notation));
        // 欧文の語がつながらないよう、英数字どうしの間だけに空白を入れる。
        let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_graphic());
        if word(out.chars().last()) && word(line.chars().next()) {
            out.push(' ');
        }
        out.push_str(&line);
    }
    out
}

/// 一行を一段落にする。`#` で始まる行は見出し、`- ` や `1. ` で始まる行は箇条書き、`> ` で始まる行は引用、
/// `---` だけの行は区切りの線、`===` だけの行は改ページにする。両端が `|` の行が続くところは表にする。
pub fn parse(text: &str, reading: &Reading) -> Document {
    let vertical = reading.vertical;
    let notation = Notation {
        vertical,
        colors: reading.colors,
        link: reading.link,
    };
    // カーソルのある行では、書きかけの空白も残す。
    let here = |line: &str| reading.here(text, line);
    let lines = text.split('\n').map(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if here(line) {
            line
        } else {
            line.trim_end()
        }
    });
    let lines: Vec<_> = lines.collect();
    let mut lines = lines.as_slice();

    let mut title = Some(bare(reading.title, reading.colors)).filter(|title| !title.is_empty());
    let named = title.is_some();
    let mut cover = inline(reading.title, notation);
    if reading.cover {
        let first = lines.iter().position(|line| !line.trim().is_empty());
        let ahead = first.map_or(lines, |first| &lines[first + 1..]);
        let first = first.and_then(|first| heading_line(lines[first]));
        if let Some((1, content)) = first {
            let text = bare(content, reading.colors);
            if title.as_ref().is_none_or(|title| *title == text) {
                if !named {
                    cover = inline(content, notation);
                    title = Some(text);
                }
                lines = ahead;
            }
        }
    }
    let mut headings = vec![];
    let mut rest = lines;
    while let Some((line, after)) = rest.split_first() {
        rest = after;
        headings.extend(heading_line(line));
        // 囲みの中の見出しは、文書の題名や章ではない。
        if let Some(end) = box_line(line).and_then(|_| closing(rest)) {
            rest = &rest[end + 1..];
        }
    }
    let mut title_at = None;
    if let Some(&(level, content)) = headings.first() {
        let text = bare(content, reading.colors);
        let only = headings.iter().filter(|heading| heading.0 == 1).count() == 1;
        if title.is_none() {
            cover = inline(content, notation);
        }
        let title = title.get_or_insert_with(|| text.clone());
        // 題名の見出しは、章として数えない。
        if level == 1 && *title == text && (named || only) {
            title_at = Some(0);
        }
    }
    let chapter = headings
        .iter()
        .skip(usize::from(title_at.is_some()))
        .map(|heading| heading.0)
        .min();

    let mut story = Story {
        text,
        reading,
        notation,
        titled: title_at.is_some(),
        chapter,
        nested: false,
        pinned: vec![],
    };
    let sections = story.sections(lines);
    Document {
        sections,
        title,
        cover,
        pinned: story.pinned,
    }
}

impl Reading<'_> {
    fn here(&self, text: &str, line: &str) -> bool {
        let start = offset(text, line);
        self.caret
            .is_some_and(|caret| (start..=start + line.len()).contains(&caret))
    }
}

/// 続いた行を読むための条件と、本文から離した枠。
struct Story<'a> {
    text: &'a str,
    reading: &'a Reading<'a>,
    notation: Notation<'a>,
    /// 最初の見出しが、文書の題名である。
    titled: bool,
    /// 章とみなす見出しの段階。
    chapter: Option<usize>,
    /// 囲みの中を読んでいる。
    nested: bool,
    pinned: Vec<Frame>,
}

impl Story<'_> {
    fn frame(&mut self, frame: Frame, section: &mut Section) {
        if frame.placement.sheet.is_some() {
            self.pinned.push(frame);
        } else {
            section.body.push_str(FRAME);
            section.frames.push(frame);
        }
    }

    /// 囲みを始める行の後の部分と、囲みの中の行から、枠を作る。
    fn boxed(&mut self, open: &str, inside: &[&str], place: Place) -> Frame {
        let (title, placement) = placed(open);
        let title = title.trim();
        let mut sections = Story {
            nested: true,
            pinned: vec![],
            ..*self
        }
        .sections(inside);
        let mut section = if sections.is_empty() {
            Section::default()
        } else {
            sections.remove(0)
        };
        if !title.is_empty() {
            let mut out = Out::new(self.text);
            out.push_str("<h3>");
            inlines(&mut out, title, self.notation);
            out.push_str("</h3>");
            out.text.append(std::mem::take(&mut section.body));
            section.body = out.text;
            section.headings.insert(
                0,
                Heading {
                    text: String::new(),
                    depth: None,
                },
            );
        }
        Frame {
            name: bare(title, self.reading.colors),
            content: Framed::Story(section),
            placement,
            place,
        }
    }

    /// 一行ずつ読み、改ページで分ける。
    fn sections(&mut self, lines: &[&str]) -> Vec<Section> {
        let &mut Self {
            text,
            reading,
            notation,
            titled,
            chapter,
            nested,
            ..
        } = self;
        let (vertical, indented) = (reading.vertical, reading.indented);
        let here = |line: &str| reading.here(text, line);
        let mut lines = lines.iter().copied().peekable();
        let mut sections = vec![Section::default()];
        let mut seen = 0;
        while let Some(line) = lines.next() {
            if line.trim().is_empty() && !here(line) {
                continue;
            }
            let xhtml = |content: &str| {
                if content.is_empty() {
                    return Text::blank(offset(text, content) as u32);
                }
                let mut out = Out::new(text);
                inlines(&mut out, content, notation);
                out.text
            };
            let heading = heading_line(line).map(|(level, content)| {
                let depth =
                    (!nested && !(titled && seen == 0)).then(|| level - chapter.unwrap_or(level));
                seen += 1;
                (level, content, depth)
            });
            let section = &sections[sections.len() - 1];
            // 題名だけのページを作らないよう、題名の直後の章は続けて置く。
            let alone = section.headings.len() == 1
                && section.headings[0].depth.is_none()
                && (section.body.html.trim_end_matches(FRAME)).ends_with("</h1>");
            let chapter_break = reading.chapter_breaks
                && !alone
                && heading.is_some_and(|(_, _, depth)| depth == Some(0));
            if nested && page_break(line) {
                continue;
            }
            if page_break(line) || chapter_break {
                if !section.body.html.is_empty() {
                    sections.push(Section::default());
                }
                if heading.is_none() {
                    continue;
                }
            }
            let last = sections.len() - 1;
            let section = &mut sections[last];
            if let Some(open) = box_line(line).filter(|_| !nested) {
                let rest: Vec<_> = lines.clone().collect();
                if let Some(end) = closing(&rest) {
                    let closed = offset(text, rest[end]) + rest[end].len();
                    let place = (offset(text, line) as u32, closed as u32);
                    let frame = self.boxed(open, &rest[..end], place);
                    self.frame(frame, section);
                    lines.nth(end);
                    continue;
                }
            }
            let shown = images(text, line, notation).unwrap_or_default();
            let whole = shown
                .iter()
                .all(|(_, placement)| nested || placement.is_none());
            if !shown.is_empty() {
                let mut kept = vec![];
                for (image, placement) in shown {
                    match placement.filter(|_| !whole) {
                        Some(placement) => {
                            let frame = Frame {
                                name: image.name.clone(),
                                place: image.place,
                                content: Framed::Photo(image),
                                placement,
                            };
                            self.frame(frame, section);
                        }
                        None => kept.push(image),
                    }
                }
                if !kept.is_empty() {
                    section.body.push_str(&inset_mark(section.insets.len()));
                    section.insets.push(Inset::Figure(kept));
                }
                continue;
            }
            let Section {
                body,
                insets,
                items,
                headings,
                ..
            } = section;
            if let Some((level, content, depth)) = heading {
                body.push_str(&format!("<h{level}>"));
                body.append(xhtml(content));
                body.push_str(&format!("</h{level}>"));
                headings.push(Heading {
                    text: bare(content, reading.colors),
                    depth,
                });
                continue;
            }
            // 書きかけの見出し。題名や目次には数えない。
            let level = line.bytes().take_while(|&b| b == b'#').count();
            if here(line) && (1..=3).contains(&level) && line[level..].trim().is_empty() {
                if let Some(space) = line[level..].chars().next() {
                    body.push_str(&format!("<h{level}>"));
                    body.append(xhtml(&line[level + space.len_utf8()..][..0]));
                    body.push_str(&format!("</h{level}>"));
                    headings.push(Heading {
                        text: String::new(),
                        depth: None,
                    });
                    continue;
                }
            }
            if let Some(first) = item_line(line) {
                let mut found = vec![first];
                while let Some(line) = lines.peek() {
                    if let Some(next) = item_line(line) {
                        found.push(next);
                    } else if !line.trim().is_empty() || here(line) {
                        break;
                    }
                    lines.next();
                }
                let base = f32::from(u8::from(indented));
                for (item, (.., content)) in list(&found, base, reading.room, vertical)
                    .into_iter()
                    .zip(&found)
                {
                    body.push_str(&format!(
                        "{ITEM} style=\"margin-inline-start:{}em;text-indent:0\">",
                        item.indent
                    ));
                    body.append(xhtml(content));
                    body.push_str("</p>");
                    items.push(item);
                }
                continue;
            }
            if line == "---" {
                body.push_str("<hr/>");
                continue;
            }
            if let Some(first) = table_cells(line, offset(text, line)) {
                let mut rows = vec![first];
                while let Some(row) = lines
                    .peek()
                    .and_then(|line| table_cells(line, offset(text, line)))
                {
                    rows.push(row);
                    lines.next();
                }
                body.push_str(&inset_mark(insets.len()));
                let start = offset(text, line) as u32;
                insets.push(Inset::Table(table(rows, start, notation)));
                continue;
            }
            // 続く行が表でなければ、書いた文字のまま段落にする。
            if let Some(found) = chart_line(line) {
                let mut rows = vec![];
                let mut end = 0;
                let mut ahead = lines.clone();
                while ahead.next_if(|line| line.trim().is_empty()).is_some() {}
                if ahead
                    .peek()
                    .is_some_and(|line| table_cells(line, 0).is_some())
                {
                    lines = ahead;
                }
                while let Some(row) = lines
                    .peek()
                    .and_then(|line| table_cells(line, offset(text, line)))
                {
                    rows.push(row);
                    end = lines
                        .next()
                        .map_or(end, |line| offset(text, line) + line.len());
                }
                if !rows.is_empty() {
                    let place = (offset(text, line) as u32, end as u32);
                    body.push_str(&inset_mark(insets.len()));
                    insets.push(Inset::Chart(chart(found, text, rows, notation, place)));
                    continue;
                }
            }
            // 続く行を一つの引用とする。
            if let Some(content) = quote_line(line) {
                let indent = QUOTE.min((reading.room - 4.).max(0.));
                body.push_str(&format!("<p style=\"margin-inline-start:{indent}em\">"));
                body.append(xhtml(content));
                body.push_str("</p>");
                continue;
            }
            // 引用の中の空の行。
            if line == ">" && !here(line) {
                continue;
            }
            // 書式で字下げするときは、原稿の字下げを重ねない。
            let content = match indented {
                true => line.strip_prefix('　').unwrap_or(line),
                false => line,
            };
            body.push_str("<p>");
            body.append(xhtml(content));
            body.push_str("</p>");
        }
        sections.retain(|section| !section.body.html.is_empty());
        sections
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

    struct One {
        body: String,
        insets: Vec<Inset>,
        items: Vec<Item>,
        title: Option<String>,
    }

    fn parse(text: &str, vertical: bool, indented: bool, room: f32) -> One {
        let reading = Reading {
            vertical,
            indented,
            room,
            ..Reading::default()
        };
        let mut document = super::parse(text, &reading);
        assert_eq!(document.sections.len(), 1);
        let section = document.sections.remove(0);
        One {
            body: section.body.html,
            insets: section.insets,
            items: section.items,
            title: document.title,
        }
    }

    #[test]
    fn titles_chapters_and_page_breaks() {
        let shape = |text: &str, title: &str, cover: bool, chapter_breaks: bool| {
            let reading = Reading {
                title,
                cover,
                chapter_breaks,
                ..Reading::default()
            };
            let document = super::parse(text, &reading);
            let sections: Vec<Vec<_>> = document
                .sections
                .iter()
                .map(|section| {
                    let headings = section.headings.iter();
                    headings.map(|h| (h.text.clone(), h.depth)).collect()
                })
                .collect();
            (document.title.unwrap_or_default(), sections)
        };
        let head = |text: &str, depth| (text.to_owned(), depth);
        let text = "# 題《だい》\n## 甲\n文\n### 子\n## 乙\n===\n===\n文";
        // 題名は章に数えない。題名だけのページは作らない。
        assert_eq!(
            shape(text, "", false, true),
            (
                "題".into(),
                vec![
                    vec![head("題", None), head("甲", Some(0)), head("子", Some(1))],
                    vec![head("乙", Some(0))],
                    vec![],
                ]
            )
        );
        // 表紙に置いた題名は、本文から除く。
        for title in ["", "**題**"] {
            let (name, sections) = shape(text, title, true, false);
            assert_eq!(name, "題");
            assert_eq!(sections[0][0], head("甲", Some(0)));
        }
        // 別の題名を付けたときと、大見出しが二つ以上あるときは、大見出しを章とする。
        assert_eq!(shape(text, "別", true, false).1[0][0], head("題", Some(0)));
        let (name, sections) = shape("# 一\n文\n# 二\n## 三", "上\n下", false, true);
        assert_eq!(name, "上下");
        assert_eq!(
            sections,
            [
                vec![head("一", Some(0))],
                vec![head("二", Some(0)), head("三", Some(1))]
            ]
        );
        assert_eq!(
            bare("Annual\nReport 2026\n年版", &[]),
            "Annual Report 2026年版"
        );
    }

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
        assert_eq!(
            body("《《｜東京《とうきょう》》》だ"),
            format!(
                "<p><em>{}</em>だ</p>",
                body("東京《とうきょう》")[3..].trim_end_matches("</p>")
            )
        );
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
    fn size_and_family_follow_the_text_in_brackets() {
        let styled = |style: &str, text: &str| {
            format!("<p><span data-kumi-style=\"{style}\">{text}</span></p>")
        };
        assert_eq!(body("[大]{size=150%}"), styled("font-size:150%", "大"));
        assert_eq!(
            body("[大]{赤 size = 80 % font=ゴシック}"),
            styled("color:#c00000;font-size:80%;font-family:gothic", "大")
        );
        // 対になる括弧までを、書式を変える範囲とする。
        assert_eq!(
            body("[1] [甲[乙]]{font=明朝}"),
            "<p>[1] <span data-kumi-style=\"font-family:mincho\">甲[乙]</span></p>"
        );
        // 括弧の数が合わない文字にも、書式を付けられる。
        assert_eq!(body("[甲]乙]{size=50%}"), styled("font-size:50%", "甲]乙"));
        for text in [
            "[大]{size=900%}",
            "[大]{size=12pt}",
            "[大]{font=謎}",
            "[大]{x=右}",
            "[大]{}",
        ] {
            assert_eq!(body(text), format!("<p>{text}</p>"));
        }
        let (title, placement) = placed("[題]{size=150%}");
        assert_eq!(
            (title, placement),
            ("[題]{size=150%}", Placement::default())
        );
        assert_eq!(placed("[題]{size=150%}{x=右}").0, "[題]{size=150%}");
    }

    #[test]
    fn links_open_only_web_pages_and_mail() {
        assert_eq!(
            body("前[次[1]](https://example.com/a_(b)?c=1&d=日)後"),
            "<p>前<a href=\"https://example.com/a_(b)?c=1&amp;d=%E6%97%A5\">次[1]</a>後</p>"
        );
        assert_eq!(
            body("[[赤]{赤}[内](https://b.example/)](mailto:a@example.com)"),
            "<p><a href=\"mailto:a@example.com\"><span data-kumi-style=\"color:#c00000\">赤</span>\
             [内](https://b.example/)</a></p>"
        );
        for text in [
            "[a](javascript:alert)",
            "[a](https://)",
            "[a](https://a b)",
            "文![図](https://a.example/)",
        ] {
            assert!(!body(text).contains("<a "), "{text}");
        }
    }

    #[test]
    fn quotes_are_indented() {
        assert_eq!(
            body("> 甲\n>\n> 乙\n>丙"),
            "<p style=\"margin-inline-start:2em\">甲</p>\
             <p style=\"margin-inline-start:2em\">乙</p><p>&gt;丙</p>"
        );
    }

    #[test]
    fn weight_and_color_can_be_nested() {
        let bold = |text: &str| format!("<span data-kumi-style=\"font-weight:bold\">{text}</span>");
        let red = |text: &str| format!("<span data-kumi-style=\"color:#c00000\">{text}</span>");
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
                red(&bold("<span data-kumi-tcy=\"true\">a</span>"))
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
        let cell = |text: &str| Spanned {
            text: text.into(),
            rows: 1,
            columns: 1,
        };
        let row = |cells: [&str; 3]| cells.map(cell).to_vec();
        assert_eq!(
            doc.insets[0],
            Inset::Table(Table {
                header: vec![row(["<ruby>品<rt>しな</rt></ruby>", "数", "　"])],
                rows: vec![
                    row(["a|b", "<span data-kumi-tcy=\"true\">12</span>", "余り"]),
                    row(["&lt;", "　", "　"]),
                ],
                align: vec![Align::Start, Align::End, Align::Start],
                widths: vec![None; 3],
                // 左にセルがない「<」は、文字として残す。
                broken: true,
                start: 4,
            })
        );
        let plain = Table {
            rows: vec![vec![cell("一")]],
            align: vec![Align::Start],
            widths: vec![None],
            start: 70,
            ..Table::default()
        };
        assert_eq!(doc.insets[1], Inset::Table(plain));
    }

    /// 占める行と列の数を添えて、含まれる場所を除いたセルを並べる。
    fn joined(source: &str) -> (Table, Vec<String>) {
        let Some(Inset::Table(table)) = parse(source, false, true, 30.).insets.pop() else {
            panic!("表がない");
        };
        let cells = table.header.iter().chain(&table.rows).flatten();
        let cells = cells.filter(|cell| cell.rows > 0);
        let cells = cells
            .map(|cell| format!("{}{}{}", cell.text.html, cell.rows, cell.columns))
            .collect();
        (table, cells)
    }

    #[test]
    fn marks_join_cells() {
        let (table, cells) = joined(
            "|年|売上|<|\n|^|上|下|\n|---|--: 30%|:---:12.5％|\n|甲|あ|\\<|\n|^|い|\\^|\n|広|<|う|\n|^|<|え|",
        );
        assert_eq!((table.header.len(), table.rows.len()), (2, 4));
        assert_eq!(table.widths, [None, Some(0.3), Some(0.125)]);
        assert!(!table.broken);
        assert_eq!(
            cells,
            [
                "年21", "売上12", "上11", "下11", "甲21", "あ11", "&lt;11", "い11", "^11", "広22",
                "う11", "え11"
            ]
        );
        // 見出しと本文はつながない。長方形にならない結合もしない。
        let (table, cells) = joined("|A|B|\n|---|---|\n|^|<|\n|C|^|");
        assert!(table.broken);
        assert_eq!(cells, ["A11", "B11", "^11", "&lt;11", "C11", "^11"]);
        // 最初の行に置いた境は、見出しのない表の列を決める。
        let (table, cells) = joined("|--- 20%|--:|\n|A|<|\n|B|C|");
        assert!(table.header.is_empty() && cells == ["A12", "B11", "C11"]);
        assert_eq!((table.widths[0], table.align[1]), (Some(0.2), Align::End));
        // 中身の「-」は、見出しの境にしない。
        for source in [
            "|A|\n|B|\n|-|",
            "|A|\n|B|\n|--- 0|",
            "|A|\n|--- 120%|",
            "|-|\n|A|",
            "|---|",
        ] {
            assert!(joined(source).0.header.is_empty(), "{source}");
        }
    }

    #[test]
    fn lines_of_images_make_figures() {
        let source =
            "![海《うみ》](海 1.jpg){width= 60 %}\n![](a.png) ![b](b.png)\n文![c](c.png)\n![d](d.png){width=x%}";
        let doc = parse(source, false, true, 30.);
        let shown = |name: &str, caption: &str, width| Shown {
            name: name.into(),
            caption: caption.into(),
            width,
            place: Default::default(),
        };
        let mut doc = doc;
        let mut places = vec![];
        for inset in &mut doc.insets {
            if let Inset::Figure(shown) = inset {
                places.extend(shown.iter_mut().map(|s| std::mem::take(&mut s.place)));
            }
        }
        let marks: Vec<_> = places
            .iter()
            .map(|place| &source[place.0 as usize..place.1 as usize])
            .collect();
        assert_eq!(
            marks,
            [
                "![海《うみ》](海 1.jpg){width= 60 %}",
                "![](a.png)",
                "![b](b.png)"
            ]
        );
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
        // 読み取りの途中で語を分けない。
        assert_eq!(super::literal("Résumé", true), "Résumé");
        assert_eq!(
            body("12月3.5度2026年"),
            "<p><span data-kumi-tcy=\"true\">12</span>月3.5度2026年</p>"
        );
        assert_eq!(parse("12月", false, true, 30.).body, "<p>12月</p>");
    }

    #[test]
    fn markup_is_escaped() {
        assert_eq!(body("<b>&\u{1}"), "<p>&lt;b&gt;&amp;</p>");
    }
}
