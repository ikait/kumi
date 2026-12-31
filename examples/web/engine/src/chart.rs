//! 表の数値から作るグラフ。
//!
//! 文字の大きさを `LABEL` とした座標で組み、置く場所が決まってから紙面の座標に直す。
//! 縦書きの文書でも、グラフの中は横書きにする。

use crate::block::on;
use crate::compose::{label_length, Options, Shape, Sheet, Step};
use crate::markup::{Place, Text};
use crate::text::Fonts;

/// グラフの中の文字の、本文に対する大きさ。
pub(crate) const LABEL_SCALE: f32 = 0.8;
/// 標準の系列の色。隣り合う色を、色覚の違いや白黒に近い印刷でも見分けられる順に並べてある。
const COLORS: [[u8; 3]; 8] = [
    [0x25, 0x7d, 0xe0],
    [0xf4, 0x72, 0x30],
    [0x00, 0xb8, 0x94],
    [0xf2, 0xa6, 0x00],
    [0xee, 0x7f, 0xac],
    [0x00, 0x8a, 0x17],
    [0x6a, 0x4c, 0xe2],
    [0xec, 0x46, 0x47],
];
/// 用意した色を使い切った後の、残りの系列の色。
const REST: [[u8; 3]; 2] = [[0x8c; 3], [0xbd; 3]];
const GRID: [u8; 3] = [0xdd; 3];
const AXIS: [u8; 3] = [0x8c; 3];
const WHITE: [u8; 3] = [255; 3];
/// 円グラフで見分けやすい項目の数。
const SLICES: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Columns,
    Stacked,
    Bars,
    Lines,
    Pie,
}

impl Kind {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name.trim() {
            "棒グラフ" => Self::Columns,
            "積み上げ棒グラフ" => Self::Stacked,
            "横棒グラフ" => Self::Bars,
            "折れ線グラフ" => Self::Lines,
            "円グラフ" => Self::Pie,
            _ => return None,
        })
    }
}

/// 数値と、原稿に書いたままの文字。
#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub number: f64,
    pub shown: String,
    prefix: String,
    suffix: String,
}

#[derive(Debug, PartialEq)]
pub struct Series {
    pub name: String,
    /// 項目と同じ長さ。空のセルと、数値として読めないセルは None とする。
    pub values: Vec<Option<Value>>,
}

#[derive(Debug, PartialEq)]
pub struct Chart {
    pub kind: Kind,
    pub title: Text,
    /// 書式のない題名。
    pub name: String,
    /// 本文の幅に対する割合。
    pub width: Option<f32>,
    pub labels: Vec<String>,
    pub series: Vec<Series>,
    /// 数値として読めないセル。
    pub unread: Vec<String>,
    /// 原稿の中の、グラフの指定から表の最後までの範囲。
    pub place: Place,
}

/// 直したほうがよい点。
#[derive(Clone, Debug, PartialEq)]
pub struct Trouble {
    pub kind: &'static str,
    /// グラフの題名。
    pub chart: String,
    pub place: Place,
    pub message: String,
}

fn is_missing(text: &str) -> bool {
    let dash = |c: char| matches!(c, '-' | '–' | '—' | '―' | 'ー' | '－' | '…' | '　' | ' ');
    text.chars().all(dash) || matches!(text, "なし" | "不明" | "N/A" | "n/a")
}

/// `1,200`、`▲3.5%`、`¥980`、`12万人` のような文字から数値を読む。
fn value(text: &str) -> Option<Value> {
    let shown = text.trim();
    let half: String = shown
        .chars()
        .map(|c| match c {
            '０'..='９' | '．' | '，' | '％' | '＋' | '￥' => {
                char::from_u32(c as u32 - 0xfee0)
                    .filter(char::is_ascii)
                    .unwrap_or('¥')
            }
            '−' | '－' | '▲' | '△' => '-',
            c => c,
        })
        .collect();
    let from = half.find(|c: char| c.is_ascii_digit())?;
    let (before, rest) = half.split_at(from);
    let known = |c: char| matches!(c, '-' | '+' | '¥' | '$' | '€' | '£' | '約' | ' ');
    if !before.chars().all(known) || before.matches('-').count() > 1 {
        return None;
    }
    let end = rest
        .find(|c: char| !c.is_ascii_digit() && c != ',' && c != '.')
        .unwrap_or(rest.len());
    let (digits, suffix) = rest.split_at(end);
    if suffix
        .chars()
        .any(|c| c.is_ascii_digit() || matches!(c, '-' | '~' | '〜' | '～' | '/' | ':'))
        || suffix.chars().count() > 8
    {
        return None;
    }
    let number: f64 = digits.replace(',', "").parse().ok()?;
    let number = if before.contains('-') {
        -number
    } else {
        number
    };
    Some(Value {
        number,
        shown: shown.into(),
        prefix: before
            .chars()
            .filter(|c| matches!(c, '¥' | '$' | '€' | '£'))
            .collect(),
        suffix: suffix.trim().into(),
    })
}

impl Chart {
    /// `rows` は書式のない文字のセル。`ruled` は、一行目を見出しとする指定があることを示す。
    pub(crate) fn new(
        kind: Kind,
        title: Text,
        name: String,
        width: Option<f32>,
        mut rows: Vec<Vec<String>>,
        ruled: bool,
        place: Place,
    ) -> Self {
        let columns = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
        for row in &mut rows {
            row.resize(columns, String::new());
        }
        let headed =
            ruled || rows.len() > 1 && rows[0][1..].iter().all(|cell| value(cell).is_none());
        let names = if headed {
            rows.remove(0)
        } else {
            vec![String::new(); columns]
        };
        // 書きかけの空の行は、項目に数えない。
        rows.retain(|row| row.iter().any(|cell| !cell.trim().is_empty()));
        let mut unread = vec![];
        let mut series: Vec<_> = names
            .into_iter()
            .enumerate()
            .skip(1)
            .map(|(column, name)| Series {
                name: name.trim().into(),
                values: rows
                    .iter()
                    .map(|row| {
                        let cell = row[column].trim();
                        let value = value(cell);
                        if value.is_none() && !is_missing(cell) {
                            unread.push(cell.to_owned());
                        }
                        value
                    })
                    .collect(),
            })
            .collect();
        rescale(&mut series);
        Self {
            kind,
            title,
            name,
            width,
            labels: rows.into_iter().map(|mut row| row.swap_remove(0)).collect(),
            series,
            unread,
            place,
        }
    }

    fn values(&self) -> impl Iterator<Item = &Value> {
        self.series
            .iter()
            .flat_map(|series| series.values.iter().flatten())
    }
}

/// 「800」と「1.2万」が混ざるときは、桁を示す文字の分を数値に掛けてそろえる。
fn rescale(series: &mut [Series]) {
    let values = || {
        series
            .iter()
            .flat_map(|series| series.values.iter().flatten())
    };
    let unit = |value: &Value| match value.suffix.chars().next() {
        Some('千') => 1e3,
        Some('万') => 1e4,
        Some('億') => 1e8,
        Some('兆') => 1e12,
        _ => 1.,
    };
    let Some(first) = values().next().map(unit) else {
        return;
    };
    if values().all(|value| unit(value) == first) {
        return;
    }
    for value in series
        .iter_mut()
        .flat_map(|series| series.values.iter_mut().flatten())
    {
        let scale = unit(value);
        value.number *= scale;
        if scale > 1. {
            value.suffix.remove(0);
        }
    }
}

// ---- 色

fn linear(color: [u8; 3]) -> [f64; 3] {
    color.map(|value| {
        let value = f64::from(value) / 255.;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    })
}

/// OKLab での色の距離の 100 倍。`vision` は、色覚の違いを表す変換（Machado ほか、2009）。
fn distance(a: [u8; 3], b: [u8; 3], vision: Option<&[[f64; 3]; 3]>) -> f64 {
    let lab = |color| {
        let mut rgb = linear(color);
        if let Some(rows) = vision {
            rgb = rows.map(|row| {
                row.iter()
                    .zip(rgb)
                    .map(|(m, c)| m * c)
                    .sum::<f64>()
                    .clamp(0., 1.)
            });
        }
        let [r, g, b] = rgb;
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        [
            0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        ]
    };
    let (a, b) = (lab(a), lab(b));
    100. * a
        .iter()
        .zip(b)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        .sqrt()
}

const PROTAN: [[f64; 3]; 3] = [
    [0.152286, 1.052583, -0.204868],
    [0.114503, 0.786281, 0.099216],
    [-0.003882, -0.048116, 1.051998],
];
const DEUTAN: [[f64; 3]; 3] = [
    [0.367322, 0.860646, -0.227968],
    [0.280085, 0.672501, 0.047413],
    [-0.011820, 0.042940, 0.968881],
];

/// 系列の色。差し色、文書に加えた色、標準の色の順に、前の色と見分けにくいものを飛ばして選ぶ。
fn palette(options: &Options) -> Vec<[u8; 3]> {
    let own = options.colors.iter().map(|color| Some(color.name.clone()));
    // 差し色が文字と同じ色なら、色を決めていないものとみなす。
    let accent = options
        .accent_color
        .clone()
        .filter(|_| options.accent_ink() != options.text_ink());
    let mut wanted: Vec<_> = [accent]
        .into_iter()
        .chain(own)
        .flatten()
        .filter(|name| options.notation().color(name).is_some())
        .map(|name| options.color(&Some(name)))
        // 白い紙で見えない色は使わない。
        .filter(|&color| distance(color, WHITE, None) > 15.)
        .collect();
    wanted.extend(COLORS);
    let mut chosen: Vec<[u8; 3]> = vec![];
    while chosen.len() < COLORS.len() {
        let fits = |color: &[u8; 3]| {
            let apart = |other: &[u8; 3], normal: f64, other_vision: f64| {
                distance(*color, *other, None) >= normal
                    && [&PROTAN, &DEUTAN]
                        .iter()
                        .all(|vision| distance(*color, *other, Some(vision)) >= other_vision)
            };
            chosen.iter().all(|other| apart(other, 8., 0.))
                && chosen.last().is_none_or(|last| apart(last, 15., 8.))
        };
        let Some(at) = wanted.iter().position(fits) else {
            break;
        };
        chosen.push(wanted.remove(at));
    }
    chosen
}

// ---- 図を組む

/// 組んだグラフ。文字の大きさを 1 とした座標で持つ。
#[derive(Default)]
pub(crate) struct Drawing {
    pub width: f32,
    pub height: f32,
    lines: Vec<([f32; 4], [u8; 3])>,
    shapes: Vec<Shape>,
    labels: Vec<(String, f32, f32, [u8; 3])>,
    pub troubles: Vec<Trouble>,
}

impl Drawing {
    /// 左上を `corner` に合わせて置く。`size` は文字の大きさ（pt）。
    pub fn draw(&self, sheet: &mut Sheet, corner: (f32, f32), size: f32) {
        let at = |x: f32, y: f32| (corner.0 + x * size, corner.1 + y * size);
        for &([x, y, width, height], color) in &self.lines {
            // 線の太さは、文字の大きさによらずに見える太さにする。
            let (x, y) = at(x, y);
            let rect = [x, y, (width * size).max(0.4), (height * size).max(0.4)];
            sheet.page.rules.push((rect, color));
        }
        for shape in &self.shapes {
            let steps = shape.steps.iter().map(|step| match *step {
                Step::Move(x, y) => {
                    let (x, y) = at(x, y);
                    Step::Move(x, y)
                }
                Step::Line(x, y) => {
                    let (x, y) = at(x, y);
                    Step::Line(x, y)
                }
                Step::Curve([ax, ay, bx, by, x, y]) => {
                    let ((ax, ay), (bx, by), (x, y)) = (at(ax, ay), at(bx, by), at(x, y));
                    Step::Curve([ax, ay, bx, by, x, y])
                }
                Step::Close => Step::Close,
            });
            sheet.page.shapes.push(Shape {
                steps: steps.collect(),
                color: shape.color,
                stroke: shape.stroke.map(|width| width * size),
            });
        }
        for (text, x, y, color) in &self.labels {
            let (x, y) = at(*x, *y);
            sheet.label(text, x, y, size, *color);
        }
        sheet.page.troubles.extend(self.troubles.iter().cloned());
    }
}

/// 中心から見た角度の範囲を、時計回りの曲線で表す。0 を真上とする。
fn arc(steps: &mut Vec<Step>, (x, y): (f32, f32), radius: f32, from: f32, to: f32) {
    let count = ((to - from) / std::f32::consts::FRAC_PI_2).ceil().max(1.);
    let turn = (to - from) / count;
    let handle = 4. / 3. * (turn / 4.).tan() * radius;
    for index in 0..count as usize {
        let (a, b) = (from + turn * index as f32, from + turn * (index + 1) as f32);
        steps.push(Step::Curve([
            x + radius * a.sin() + handle * a.cos(),
            y - radius * a.cos() + handle * a.sin(),
            x + radius * b.sin() - handle * b.cos(),
            y - radius * b.cos() - handle * b.sin(),
            x + radius * b.sin(),
            y - radius * b.cos(),
        ]));
    }
}

/// 系列の印。白黒でも見分けられるよう、色とともに形も変える。
fn marker(index: usize, (x, y): (f32, f32), radius: f32) -> Vec<Step> {
    let corners = |points: &[(f32, f32)]| {
        let mut steps: Vec<_> = points
            .iter()
            .map(|(dx, dy)| Step::Line(x + dx * radius, y + dy * radius))
            .collect();
        steps[0] = Step::Move(x + points[0].0 * radius, y + points[0].1 * radius);
        steps.push(Step::Close);
        steps
    };
    match index % 4 {
        1 => corners(&[(-0.88, -0.88), (0.88, -0.88), (0.88, 0.88), (-0.88, 0.88)]),
        2 => corners(&[(0., -1.15), (1.1, 0.8), (-1.1, 0.8)]),
        3 => corners(&[(0., -1.25), (1.25, 0.), (0., 1.25), (-1.25, 0.)]),
        _ => {
            let mut steps = vec![Step::Move(x, y - radius)];
            arc(&mut steps, (x, y), radius, 0., std::f32::consts::TAU);
            steps.push(Step::Close);
            steps
        }
    }
}

/// 目盛り。切りのよい間隔で `low` から `high` までを含む。
fn ticks(low: f64, high: f64, count: f64) -> Vec<f64> {
    let span = if high > low {
        high - low
    } else {
        high.abs().max(1.)
    };
    let rough = span / count.max(1.);
    let power = 10f64.powf(rough.log10().floor());
    let step = [1., 2., 5., 10.]
        .into_iter()
        .map(|unit| unit * power)
        .find(|step| *step >= rough * 0.999)
        .unwrap_or(10. * power);
    let (first, last) = ((low / step + 1e-9).floor(), (high / step - 1e-9).ceil());
    (0..=(last - first).max(1.) as usize)
        .map(|index| (first + index as f64) * step)
        .collect()
}

/// 三桁ごとに区切った数。`step` の桁までを書く。
fn written(number: f64, step: f64) -> String {
    let places = (-step.log10().floor()).clamp(0., 6.) as usize;
    let text = format!("{:.places$}", number.abs());
    let (whole, fraction) = text.split_at(text.find('.').unwrap_or(text.len()));
    let mut out = String::new();
    if number < 0. && text.bytes().any(|b| (b'1'..=b'9').contains(&b)) {
        out.push('−');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out + fraction
}

/// 白を混ぜた、目盛りや凡例のための控えめな色。
fn soft(color: [u8; 3]) -> [u8; 3] {
    color.map(|value| (f32::from(value) * 0.68 + 255. * 0.32).round() as u8)
}

struct Artist<'a> {
    chart: &'a Chart,
    fonts: &'a Fonts<'a>,
    ink: [u8; 3],
    colors: Vec<[u8; 3]>,
    out: Drawing,
}

/// 文字を置く位置と、横棒の始まりなどの間。文字の大きさに対する倍率。
const GAP: f32 = 0.45;
/// 行の間隔。
const LEADING: f32 = 1.25;

/// `chart` を `width` の幅に組む。高さは内容から決め、`limit` を超えない。どちらも文字の大きさに対する倍率。
pub(crate) fn compose(
    chart: &Chart,
    fonts: &Fonts,
    options: &Options,
    width: f32,
    limit: f32,
) -> Drawing {
    // 縦書きの紙面は、行の長さの分だけ縦に広い。
    let tall = if options.vertical { 0.7 } else { 0.46 };
    let mut artist = Artist {
        chart,
        fonts,
        ink: options.text_ink(),
        colors: palette(options),
        out: Drawing {
            width,
            ..Drawing::default()
        },
    };
    artist.check();
    if chart.values().next().is_none() {
        artist.empty(limit);
        return artist.out;
    }
    match chart.kind {
        Kind::Columns | Kind::Stacked | Kind::Lines => artist.upright(limit, tall),
        Kind::Bars => artist.bars(limit),
        Kind::Pie => artist.pie(limit),
    }
    artist.out
}

impl Artist<'_> {
    fn trouble(&mut self, kind: &'static str, message: impl Into<String>) {
        self.out.troubles.push(Trouble {
            kind,
            chart: self.chart.name.clone(),
            place: self.chart.place,
            message: message.into(),
        });
    }

    /// 形によらず調べられる点を挙げる。
    fn check(&mut self) {
        let chart = self.chart;
        if chart.values().next().is_none() {
            self.trouble("empty_chart", "グラフにする数値がありません。一列目に項目の名前、二列目から後に数値を書いてください。");
        }
        if !chart.unread.is_empty() {
            let cells: Vec<_> = chart
                .unread
                .iter()
                .take(5)
                .map(|cell| format!("「{cell}」"))
                .collect();
            self.trouble("not_a_number", format!("数値として読めないセルを、グラフから除いています（{}）。一つのセルには数を一つだけ書いてください。", cells.join("")));
        }
        if chart.kind == Kind::Pie {
            if chart.series.len() > 1 {
                self.trouble("extra_columns", "円グラフは、数値の一列目だけを使います。残りの列は紙面に出ません。列を減らすか、積み上げ棒グラフにしてください。");
            }
            let first = chart
                .series
                .first()
                .map_or(&[][..], |series| &series.values);
            if first.iter().flatten().any(|value| value.number < 0.) {
                self.trouble(
                    "negative_slice",
                    "円グラフは負の数を表せないので、除いています。棒グラフにしてください。",
                );
            }
            if chart
                .labels
                .last()
                .is_some_and(|label| matches!(label.trim(), "合計" | "計" | "総計"))
            {
                self.trouble("total_slice", "合計の行も項目の一つとして描いています。円グラフの表からは、合計の行を除いてください。");
            }
            if chart.labels.len() > SLICES {
                self.trouble("many_slices", format!("項目が {} 個あり、見分けにくい円グラフです。小さな項目を「その他」にまとめて {SLICES} 個以下にするか、横棒グラフにしてください。", chart.labels.len()));
            }
        } else if chart.series.len() > self.colors.len() {
            self.trouble("many_series", format!("系列が {} 個あり、色で見分けられません。{} 個以下に減らすか、グラフを分けてください。", chart.series.len(), self.colors.len()));
        }
    }

    fn color(&self, index: usize) -> [u8; 3] {
        let rest = || REST[(index - self.colors.len()) % REST.len()];
        self.colors.get(index).copied().unwrap_or_else(rest)
    }

    fn length(&self, text: &str) -> f32 {
        label_length(self.fonts, text, 1.)
    }

    /// `x` に、文字の始まり（0）、中央（0.5）、終わり（1）を合わせる。`y` は文字の高さの中央。
    fn label(&mut self, text: &str, x: f32, y: f32, anchor: f32, color: [u8; 3]) {
        let x = x - self.length(text) * anchor;
        self.out.labels.push((text.into(), x, y + 0.37, color));
    }

    fn fill(&mut self, steps: Vec<Step>, color: [u8; 3]) {
        self.out.shapes.push(Shape {
            steps,
            color,
            stroke: None,
        });
    }

    fn stroke(&mut self, steps: Vec<Step>, color: [u8; 3], width: f32) {
        self.out.shapes.push(Shape {
            steps,
            color,
            stroke: Some(width),
        });
    }

    /// 値の始まりから終わりまでの棒。終わりの角だけを丸める。
    fn bar(&mut self, from: (f32, f32), to: (f32, f32), round: bool, color: [u8; 3]) {
        let upright = self.chart.kind != Kind::Bars;
        // 棒の向きと太さの向きに分けて組み立てる。
        let (start, end, side, other) = if upright {
            (from.1, to.1, from.0, to.0)
        } else {
            (from.0, to.0, from.1, to.1)
        };
        let point = |along: f32, across: f32| {
            if upright {
                (across, along)
            } else {
                (along, across)
            }
        };
        let radius = if round {
            0.3f32.min((other - side) / 2.).min((end - start).abs())
        } else {
            0.
        };
        let inner = end - radius * (end - start).signum();
        let mut steps = vec![];
        let (x, y) = point(start, side);
        steps.push(Step::Move(x, y));
        let (x, y) = point(inner, side);
        steps.push(Step::Line(x, y));
        // 四分の一の円を表す曲線の、取っ手の位置。
        let near = inner + (end - inner) * 0.5523;
        let bend = radius * (1. - 0.5523);
        let mut curve = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
            steps.push(Step::Curve([a.0, a.1, b.0, b.1, c.0, c.1]));
        };
        curve(
            point(near, side),
            point(end, side + bend),
            point(end, side + radius),
        );
        let (x, y) = point(end, other - radius);
        let last = (
            point(end, other - bend),
            point(near, other),
            point(inner, other),
        );
        steps.push(Step::Line(x, y));
        steps.push(Step::Curve([
            last.0 .0, last.0 .1, last.1 .0, last.1 .1, last.2 .0, last.2 .1,
        ]));
        let (x, y) = point(start, other);
        steps.push(Step::Line(x, y));
        steps.push(Step::Close);
        self.fill(steps, color);
    }

    /// `width` に収まるように、`most` 行までに分ける。収まらない分は「…」にし、true を返す。
    fn wrap(&self, text: &str, width: f32, most: usize) -> (Vec<String>, bool) {
        let first = self.split(text, width, most);
        if first.1 || first.0.len() < 2 {
            return first;
        }
        // 最後の行に一字だけ残らないよう、同じ行数のまま、できるだけ長さをそろえる。
        let count = first.0.len();
        (5..10)
            .map(|tenth| self.split(text, width * tenth as f32 / 10., most))
            .find(|(lines, cut)| !cut && lines.len() == count)
            .unwrap_or(first)
    }

    fn split(&self, text: &str, width: f32, most: usize) -> (Vec<String>, bool) {
        let mut lines = vec![];
        let mut rest = text.trim();
        while !rest.is_empty() {
            if self.length(rest) <= width {
                lines.push(rest.to_owned());
                break;
            }
            let last = lines.len() + 1 == most;
            let room = if last { width - 1. } else { width };
            let mut end = 0;
            for (at, c) in rest.char_indices() {
                let next = at + c.len_utf8();
                if self.length(&rest[..next]) > room {
                    break;
                }
                end = next;
            }
            if last {
                lines.push(format!("{}…", rest[..end].trim_end()));
                return (lines, true);
            }
            end = end.max(rest.chars().next().map_or(1, char::len_utf8));
            // 英数字の語と、行の先頭に置けない文字の前では分けない。
            let splits = |at: usize| {
                let (before, after) = (rest[..at].chars().last(), rest[at..].chars().next());
                let word = |c: Option<char>| {
                    c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ',' | '%'))
                };
                let clings = after.is_some_and(|c| {
                    "ー、。，．）」』］・％ぁぃぅぇぉっゃゅょァィゥェォッャュョ)%".contains(c)
                });
                let opens = before.is_some_and(|c| "（「『［(".contains(c));
                !(word(before) && word(after)) && !clings && !opens
            };
            let better = (1..=end)
                .rev()
                .find(|&at| rest.is_char_boundary(at) && splits(at));
            let end = better.unwrap_or(end);
            lines.push(rest[..end].trim_end().to_owned());
            rest = rest[end..].trim_start();
        }
        (lines, false)
    }

    /// 数値がないグラフの代わりに、枠を置く。
    fn empty(&mut self, limit: f32) {
        let (width, height) = (self.out.width, 8f32.min(limit));
        self.out.height = height;
        self.out.lines.extend([
            ([0., 0., width, 0.], AXIS),
            ([0., height, width, 0.], AXIS),
            ([0., 0., 0., height], AXIS),
            ([width, 0., 0., height], AXIS),
        ]);
        let (lines, _) = self.wrap("表に数値を書くと、グラフになります", width - 2., 3);
        let top = (height - LEADING * lines.len() as f32) / 2.;
        for (index, line) in lines.iter().enumerate() {
            self.label(
                line,
                width / 2.,
                top + LEADING * (index as f32 + 0.5),
                0.5,
                soft(self.ink),
            );
        }
    }

    /// 系列の名前と印を並べる。使った高さを返す。
    fn legend(&mut self) -> f32 {
        let (width, line) = (self.out.width, self.chart.kind == Kind::Lines);
        let key = if line { 2. } else { 0.8 };
        let (mut x, mut y) = (0., 0.7);
        let names: Vec<_> = self.names();
        for (index, name) in names.iter().enumerate() {
            let (name, cut) = self.wrap(name, width - key - GAP, 1);
            let name = name.first().cloned().unwrap_or_default();
            if cut {
                self.trouble(
                    "cut_label",
                    format!("系列の名前「{name}」が収まりません。名前を短くしてください。"),
                );
            }
            let length = key + GAP + self.length(&name);
            if x > 0. && x + length > width {
                (x, y) = (0., y + LEADING * 1.1);
            }
            let color = self.color(index);
            if line {
                self.stroke(vec![Step::Move(x, y), Step::Line(x + key, y)], color, 0.2);
                self.point(index, (x + key / 2., y), 0.34);
            } else {
                self.bar_key(x, y, key, color);
            }
            self.label(&name, x + key + GAP, y, 0., self.ink);
            x += length + 1.4;
        }
        y + 1.3
    }

    fn bar_key(&mut self, x: f32, y: f32, size: f32, color: [u8; 3]) {
        let (top, end) = (y - size / 2., x + size);
        let steps = vec![
            Step::Move(x, top),
            Step::Line(end, top),
            Step::Line(end, top + size),
            Step::Line(x, top + size),
            Step::Close,
        ];
        self.fill(steps, color);
    }

    /// 線の上の印。線や別の印と重なっても見えるよう、周りを白く抜く。
    fn point(&mut self, index: usize, at: (f32, f32), radius: f32) {
        self.stroke(marker(index, at, radius), WHITE, 0.3);
        self.fill(marker(index, at, radius), self.color(index));
    }

    fn names(&self) -> Vec<String> {
        let names = self.chart.series.iter().enumerate();
        names
            .map(|(index, series)| match series.name.as_str() {
                "" => format!("系列{}", index + 1),
                name => name.into(),
            })
            .collect()
    }

    /// 数値の範囲。積み上げるときは、正と負をそれぞれ合計する。
    fn range(&self) -> (f64, f64) {
        if self.chart.kind != Kind::Stacked {
            let numbers = || self.chart.values().map(|value| value.number);
            return (
                numbers().fold(f64::INFINITY, f64::min),
                numbers().fold(f64::NEG_INFINITY, f64::max),
            );
        }
        let (mut low, mut high) = (0f64, 0f64);
        for item in 0..self.chart.labels.len() {
            let numbers = self
                .chart
                .series
                .iter()
                .filter_map(|series| series.values[item].as_ref());
            let (mut down, mut up) = (0., 0.);
            for value in numbers {
                *(if value.number < 0. {
                    &mut down
                } else {
                    &mut up
                }) += value.number;
            }
            (low, high) = (low.min(down), high.max(up));
        }
        (low, high)
    }

    /// 目盛りの文字。どの数値にも付く単位は、目盛りにも付ける。
    fn scale(&self, ticks: &[f64]) -> Vec<String> {
        let shared = |part: fn(&Value) -> &str| {
            let mut parts = self.chart.values().map(part);
            let first = parts.next().unwrap_or("");
            if parts.all(|part| part == first) {
                first.to_owned()
            } else {
                String::new()
            }
        };
        let (prefix, suffix) = (shared(|value| &value.prefix), shared(|value| &value.suffix));
        // 長い単位を目盛りごとに繰り返すと、図が狭くなる。
        let suffix = if suffix.chars().count() > 2 {
            String::new()
        } else {
            suffix
        };
        let step = ticks[1] - ticks[0];
        let write = |tick: &f64| {
            let text = written(*tick, step);
            match text.strip_prefix('−') {
                Some(rest) => format!("−{prefix}{rest}{suffix}"),
                None => format!("{prefix}{text}{suffix}"),
            }
        };
        ticks.iter().map(write).collect()
    }

    /// 縦の棒と折れ線。
    fn upright(&mut self, limit: f32, tall: f32) {
        let chart = self.chart;
        let (width, lines, stacked) = (
            self.out.width,
            chart.kind == Kind::Lines,
            chart.kind == Kind::Stacked,
        );
        let (count, items) = (chart.series.len(), chart.labels.len());
        let (mut low, mut high) = self.range();
        // 棒の長さは量を表すので、必ず 0 から始める。折れ線は、変化が見えないときだけ途中から始める。
        if !lines || low < 0. || (high - low) > high * 0.3 {
            (low, high) = (low.min(0.), high.max(0.));
        }
        let names = self.names();
        let plot = (width * tall).clamp(11., tall * 48.);

        // 棒の上に全部の値を書けるなら、目盛りの代わりにする。
        let band = width / items as f32;
        let thick = |band: f32| {
            let group = if stacked || lines { 1 } else { count } as f32;
            (band * if group > 1. { 0.78 } else { 0.62 } / group).min(3.2)
        };
        let widest = chart
            .values()
            .map(|value| self.length(&value.shown))
            .fold(0., f32::max);
        let room = if count == 1 {
            band * 0.94
        } else {
            thick(band) * 0.98
        };
        let direct = !lines && !stacked && widest <= room;

        // 折れ線の名前は、右の端が離れていれば線の横に書き、凡例を省く。
        let last = |series: &Series| {
            series
                .values
                .last()
                .and_then(|value| value.as_ref())
                .map(|value| (value.number, value.shown.clone()))
        };
        let ends: Vec<_> = chart.series.iter().map(last).collect();
        let marks = ticks(low, high, (plot as f64 / 3.6).min(6.));
        let (floor, ceiling) = if direct {
            (low, high)
        } else {
            (marks[0], marks[marks.len() - 1])
        };
        let ceiling = if ceiling > floor { ceiling } else { floor + 1. };
        let height_of = |number: f64| ((number - floor) / (ceiling - floor)) as f32;
        let mut near: Vec<_> = ends
            .iter()
            .flatten()
            .map(|end| height_of(end.0) * plot)
            .collect();
        near.sort_by(f32::total_cmp);
        let apart = near.windows(2).all(|pair| pair[1] - pair[0] >= LEADING);
        let end_label = |index: usize, named: bool| {
            ends[index].as_ref().map(|(_, shown)| {
                if named {
                    format!("{} {shown}", names[index])
                } else {
                    shown.clone()
                }
            })
        };
        let longest = |artist: &Self, named: bool| {
            (0..count)
                .filter_map(|index| end_label(index, named))
                .map(|text| artist.length(&text))
                .fold(0., f32::max)
        };
        let named = lines
            && count > 1
            && apart
            && ends.iter().all(Option::is_some)
            && longest(self, true) <= width * 0.3;
        let valued = lines && apart;
        let margin = if lines && (named || valued) {
            longest(self, named) + GAP + 0.4
        } else {
            0.
        };

        let mut top = if count > 1 && !named {
            self.legend()
        } else {
            0.
        };
        let scale = self.scale(&marks);
        let left = if direct {
            0.
        } else {
            scale
                .iter()
                .map(|text| self.length(text))
                .fold(0., f32::max)
                + GAP
        };
        // 最も上の値か目盛りの文字の分を空ける。
        top += if direct { 1.4 } else { 0.6 };
        let below = if direct && low < 0. { 1.4 } else { 0. };
        let right = width - margin;
        let band = (right - left) / items as f32;

        // 項目の名前は三行までに分け、それでも入らなければ間を飛ばす。
        let mut every = 1;
        let mut texts: Vec<_> = chart
            .labels
            .iter()
            .map(|label| self.wrap(label, band * 0.94, 3))
            .collect();
        let broken = |(lines, cut): &(Vec<String>, bool)| {
            *cut || lines.len() > 1 && lines.iter().any(|line| line.chars().count() < 2)
        };
        if texts.iter().any(broken) {
            let longest = chart
                .labels
                .iter()
                .map(|label| self.length(label))
                .fold(0., f32::max);
            let cut = texts.iter().any(|text| text.1);
            let single = longest.min(width * 0.3);
            let step = (((single + 0.6) / band).ceil() as usize).max(1);
            // 棒の名前は省かずに、行を分けてでも残す。
            if lines || step == 1 || cut {
                every = step;
                texts = chart
                    .labels
                    .iter()
                    .map(|label| self.wrap(label, single.max(band), 1))
                    .collect();
            }
            if every > 1 && !lines || texts.iter().any(|text| text.1) {
                self.trouble("crowded_labels", "項目の名前が、棒や点の下に収まりません。横棒グラフにするか、名前を短くしてください。");
            }
        }
        let rows = texts
            .iter()
            .step_by(every)
            .map(|text| text.0.len())
            .max()
            .unwrap_or(1)
            .max(1);
        let foot = 0.35 + LEADING * rows as f32;
        let plot = plot.min((limit - top - below - foot).max(4.));
        let bottom = top + plot;
        self.out.height = bottom + below + foot;
        let y = |number: f64| bottom - height_of(number) * plot;

        if !direct {
            for (mark, text) in marks.iter().zip(&scale) {
                self.out
                    .lines
                    .push(([left, y(*mark), right - left, 0.], GRID));
                self.label(text, left - GAP, y(*mark), 1., soft(self.ink));
            }
        }
        let center = |item: usize| left + band * (item as f32 + 0.5);
        let mut filled = f32::NEG_INFINITY;
        for (item, (text, _)) in texts.iter().enumerate().step_by(every) {
            let half = text.iter().map(|line| self.length(line)).fold(0., f32::max) / 2.;
            // 両端の長い名前は、図の端に寄せる。寄せて前の名前と重なるなら省く。
            let middle = center(item).min(width - half).max(half);
            if every > 1 && middle - half < filled + 0.3 {
                continue;
            }
            filled = middle + half;
            for (row, line) in text.iter().enumerate() {
                let at = bottom + below + 0.35 + LEADING * (row as f32 + 0.5);
                self.label(line, middle, at, 0.5, self.ink);
            }
        }
        if lines {
            self.lines(&y, &center, items);
            for (index, end) in ends.iter().enumerate() {
                let Some(text) = end_label(index, named).filter(|_| named || valued) else {
                    continue;
                };
                let end = end.as_ref().map_or(0., |end| end.0);
                self.label(&text, center(items - 1) + GAP + 0.3, y(end), 0., self.ink);
            }
        } else if stacked {
            let thick = thick(band);
            for item in 0..items {
                let side = center(item) - thick / 2.;
                let present: Vec<_> = (0..count)
                    .filter(|&index| {
                        chart.series[index].values[item]
                            .as_ref()
                            .is_some_and(|value| value.number != 0.)
                    })
                    .collect();
                let (mut up, mut down) = (0., 0.);
                for &index in &present {
                    let Some(value) = &chart.series[index].values[item] else {
                        continue;
                    };
                    let sum = if value.number < 0. {
                        &mut down
                    } else {
                        &mut up
                    };
                    let from = *sum;
                    *sum += value.number;
                    let to = *sum;
                    let outer = !present.iter().any(|&next| {
                        next > index
                            && chart.series[next].values[item]
                                .as_ref()
                                .is_some_and(|next| (next.number < 0.) == (value.number < 0.))
                    });
                    // 重なる色の間に、紙の白を少し残す。
                    let gap = if from == 0. {
                        0.
                    } else {
                        0.12f32.min((y(from) - y(to)).abs() / 2.)
                    };
                    let start = y(from) - gap * (y(from) - y(to)).signum();
                    let color = self.color(index);
                    self.bar((side, start), (side + thick, y(to)), outer, color);
                    if (y(from) - y(to)).abs() >= 1.1 && self.length(&value.shown) <= thick * 0.94 {
                        self.label(
                            &value.shown,
                            center(item),
                            (start + y(to)) / 2.,
                            0.5,
                            on(color),
                        );
                    }
                }
            }
        } else {
            let thick = thick(band);
            for item in 0..items {
                for (index, series) in chart.series.iter().enumerate() {
                    let Some(value) = &series.values[item] else {
                        continue;
                    };
                    let side = center(item) + thick * (index as f32 - count as f32 / 2.);
                    let gap = if count > 1 { 0.06 } else { 0. };
                    let color = self.color(index);
                    if value.number != 0. {
                        self.bar(
                            (side + gap, y(0.)),
                            (side + thick - gap, y(value.number)),
                            true,
                            color,
                        );
                    }
                    if direct {
                        let away = if value.number < 0. { 0.75 } else { -0.75 };
                        self.label(
                            &value.shown,
                            side + thick / 2.,
                            y(value.number) + away,
                            0.5,
                            self.ink,
                        );
                    }
                }
            }
        }
        // 基準の線は棒より手前に描く。
        let base = y(0f64.clamp(floor, ceiling));
        self.stroke(
            vec![Step::Move(left, base), Step::Line(right, base)],
            AXIS,
            0.08,
        );
    }

    fn lines(&mut self, y: &dyn Fn(f64) -> f32, center: &dyn Fn(usize) -> f32, items: usize) {
        let chart = self.chart;
        for (index, series) in chart.series.iter().enumerate() {
            let points: Vec<_> = series
                .values
                .iter()
                .enumerate()
                .map(|(item, value)| value.as_ref().map(|value| (center(item), y(value.number))))
                .collect();
            // 数値のないところで線を切る。
            for part in points.split(Option::is_none) {
                let steps: Vec<_> = part
                    .iter()
                    .flatten()
                    .enumerate()
                    .map(|(at, &(x, y))| {
                        if at == 0 {
                            Step::Move(x, y)
                        } else {
                            Step::Line(x, y)
                        }
                    })
                    .collect();
                if steps.len() > 1 {
                    self.stroke(steps, self.color(index), 0.22);
                }
            }
        }
        // 点が多いと印がつながって見えるので、線の端と、線にならない点だけに付ける。
        let dense = items > 1 && center(1) - center(0) < 2.2;
        for (index, series) in chart.series.iter().enumerate() {
            let has = |item: Option<usize>| {
                item.and_then(|item| series.values.get(item))
                    .is_some_and(Option::is_some)
            };
            for (item, value) in series.values.iter().enumerate() {
                let Some(value) = value else { continue };
                let inner = has(item.checked_sub(1)) && has(Some(item + 1));
                let alone = !has(item.checked_sub(1)) && !has(Some(item + 1));
                if !dense || !inner && (item + 1 == items || alone) {
                    self.point(index, (center(item), y(value.number)), 0.36);
                }
            }
        }
    }

    /// 横の棒。長い名前と多くの項目に向く。
    fn bars(&mut self, limit: f32) {
        let chart = self.chart;
        let (width, count, items) = (self.out.width, chart.series.len(), chart.labels.len());
        let (low, high) = self.range();
        let (low, high) = (low.min(0.), high.max(0.));
        let top = if count > 1 { self.legend() } else { 0. };
        let texts: Vec<_> = chart
            .labels
            .iter()
            .map(|label| self.wrap(label, width * 0.36, 2))
            .collect();
        if texts.iter().any(|text| text.1) {
            self.trouble(
                "cut_label",
                "項目の名前が長く、二行に収まりません。名前を短くしてください。",
            );
        }
        let names = texts
            .iter()
            .flat_map(|text| &text.0)
            .map(|line| self.length(line))
            .fold(0., f32::max);
        let rows = texts.iter().map(|text| text.0.len()).max().unwrap_or(1) as f32;
        let longest = |artist: &Self, negative: bool| {
            chart
                .values()
                .filter(|value| (value.number < 0.) == negative)
                .map(|value| artist.length(&value.shown) + GAP)
                .fold(0., f32::max)
        };
        let left = names + GAP * 1.4 + longest(self, true);
        let right = (width - longest(self, false)).max(left + 2.);
        let wanted = (if count == 1 {
            2.3
        } else {
            1.35 * count as f32 + 0.9
        })
        .max(rows * LEADING + 0.5);
        let band = wanted.min((limit - top) / items as f32);
        if band < 1.25 * (count as f32).max(1.) {
            self.trouble("crowded_labels", format!("項目が {items} 個あり、グラフの文字が重なります。項目を減らすか、グラフを分けてください。"));
        }
        self.out.height = top + band * items as f32;
        let x = |number: f64| {
            left + ((number - low) / (high - low).max(f64::MIN_POSITIVE)) as f32 * (right - left)
        };
        let thick =
            (band * if count == 1 { 0.64 } else { 0.8 }).min(1.6 * count as f32) / count as f32;
        for (item, (text, _)) in texts.iter().enumerate() {
            let middle = top + band * (item as f32 + 0.5);
            for (row, line) in text.iter().enumerate() {
                let at = middle + LEADING * (row as f32 - (text.len() - 1) as f32 / 2.);
                self.label(line, names, at, 1., self.ink);
            }
            for (index, series) in chart.series.iter().enumerate() {
                let Some(value) = &series.values[item] else {
                    continue;
                };
                let side = middle + thick * (index as f32 - count as f32 / 2.);
                let gap = if count > 1 { 0.06 } else { 0. };
                if value.number != 0. {
                    self.bar(
                        (x(0.), side + gap),
                        (x(value.number), side + thick - gap),
                        true,
                        self.color(index),
                    );
                }
                let (away, anchor) = if value.number < 0. {
                    (-GAP, 1.)
                } else {
                    (GAP, 0.)
                };
                self.label(
                    &value.shown,
                    x(value.number) + away,
                    side + thick / 2.,
                    anchor,
                    self.ink,
                );
            }
        }
        let height = self.out.height;
        self.stroke(
            vec![Step::Move(x(0.), top), Step::Line(x(0.), height)],
            AXIS,
            0.08,
        );
    }

    /// 円と、項目の名前、値、割合の一覧。
    fn pie(&mut self, limit: f32) {
        let chart = self.chart;
        let slices: Vec<_> = chart
            .labels
            .iter()
            .zip(&chart.series[0].values)
            .filter_map(|(label, value)| Some((label, value.as_ref()?)))
            .filter(|(_, value)| value.number >= 0.)
            .collect();
        let total: f64 = slices.iter().map(|(_, value)| value.number).sum();
        if total <= 0. {
            if chart.values().all(|value| value.number == 0.) {
                self.trouble(
                    "empty_chart",
                    "数値がすべて 0 なので、円グラフを描けません。",
                );
            }
            return self.empty(limit);
        }
        let shares: Vec<_> = slices
            .iter()
            .map(|(_, value)| value.number / total * 100.)
            .collect();
        // 初めから割合が書いてあれば、同じ数を二度書かない。
        let percent =
            slices.iter().all(|(_, value)| value.suffix == "%") && (total - 100.).abs() < 1.;
        let whole = shares
            .iter()
            .all(|share| (share - share.round()).abs() < 0.05);
        let share = |index: usize| match (percent, whole) {
            (true, _) => slices[index].1.shown.clone(),
            (_, true) => format!("{:.0}%", shares[index]),
            _ => format!("{:.1}%", shares[index]),
        };
        let width = self.out.width;
        let count = slices.len();
        let widest = |artist: &Self, texts: &mut dyn Iterator<Item = String>| {
            texts.map(|text| artist.length(&text)).fold(0., f32::max)
        };
        let values = if percent {
            0.
        } else {
            widest(self, &mut slices.iter().map(|slice| slice.1.shown.clone())) + 1.2
        };
        let parts = widest(self, &mut (0..count).map(share)) + 1.2;
        let full = widest(
            self,
            &mut slices.iter().map(|slice| slice.0.trim().to_owned()),
        );
        let round = 15f32.min(width * 0.42).min(limit);
        // 円の横に名前が収まらない狭い段では、一覧を円の下に置く。
        let around = 0.8 + GAP + values + parts;
        let below = full > width - round - 2.2 - around;
        let (round, row, room) = if below {
            let row = 1.6f32.min(limit * 0.5 / count as f32);
            let round = 14f32.min(width * 0.7).min(limit - row * count as f32 - 0.8);
            (round, row, width - around)
        } else {
            let row = 1.75f32.min(limit / count as f32);
            (round, row, width - round - 2.2 - around)
        };
        let room = room.max(2.);
        let names: Vec<_> = slices
            .iter()
            .map(|(label, _)| self.wrap(label, room, 1))
            .collect();
        if names.iter().any(|name| name.1) {
            self.trouble(
                "cut_label",
                "項目の名前が長く、収まりません。名前を短くするか、横棒グラフにしてください。",
            );
        }
        let longest = widest(
            self,
            &mut names.iter().filter_map(|name| name.0.first().cloned()),
        );
        let (rows, radius) = (row * count as f32, round / 2.);
        let listed = longest + around;
        let center = |used: f32| ((width - used) / 2.).max(0.);
        let (height, middle, list, first) = if below {
            let middle = (width / 2., radius);
            (round + 0.8 + rows, middle, center(listed), round + 0.8)
        } else {
            let (height, left) = (round.max(rows), center(round + 2.2 + listed));
            let middle = (left + radius, height / 2.);
            (height, middle, left + round + 2.2, (height - rows) / 2.)
        };
        self.out.height = height;
        let shown = shares.iter().filter(|share| **share > 0.).count();
        let mut angle = 0f32;
        for index in 0..count {
            let color = self.color(index);
            let next = angle + (shares[index] / 100.) as f32 * std::f32::consts::TAU;
            let mut steps = vec![
                Step::Move(middle.0, middle.1),
                Step::Line(
                    middle.0 + radius * angle.sin(),
                    middle.1 - radius * angle.cos(),
                ),
            ];
            arc(&mut steps, middle, radius, angle, next);
            steps.push(Step::Close);
            if next > angle {
                self.fill(steps.clone(), color);
                if shown > 1 {
                    self.stroke(steps, WHITE, 0.14);
                }
            }
            let (text, turn) = (share(index), (angle + next) / 2.);
            let reach = if shown > 1 { radius * 0.66 } else { 0. };
            if (next - angle).min(std::f32::consts::PI) * reach >= self.length(&text) * 1.15
                || shown == 1 && next > angle
            {
                self.label(
                    &text,
                    middle.0 + reach * turn.sin(),
                    middle.1 - reach * turn.cos(),
                    0.5,
                    on(color),
                );
            }
            angle = next;
            let y = first + row * (index as f32 + 0.5);
            self.bar_key(list, y, 0.8, color);
            let mut x = list + 0.8 + GAP;
            self.label(
                names[index].0.first().map_or("", String::as_str),
                x,
                y,
                0.,
                self.ink,
            );
            x += longest + values;
            if !percent {
                self.label(&slices[index].1.shown, x, y, 1., self.ink);
            }
            self.label(&text, x + parts, y, 1., soft(self.ink));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compose::hex;

    #[test]
    fn reads_numbers_as_people_write_them() {
        let read =
            |text| value(text).map(|value| (value.number, value.prefix + "|" + &value.suffix));
        for (text, number, units) in [
            ("1,200", 1200., "|"),
            ("▲3.5%", -3.5, "|%"),
            ("−12", -12., "|"),
            ("￥９８０", 980., "¥|"),
            ("約12万人", 12., "|万人"),
        ] {
            assert_eq!(read(text), Some((number, units.into())), "{text}");
        }
        for text in ["", "未定", "10〜20", "1/2", "1億2000万", "第3期", "3-4"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn puts_mixed_units_on_one_scale() {
        let rows = [["", "数"], ["甲", "800"], ["乙", "1.2万"]];
        let rows = rows.map(|row| row.map(String::from).to_vec()).to_vec();
        let chart = Chart::new(
            Kind::Columns,
            Text::default(),
            String::new(),
            None,
            rows,
            true,
            (0, 0),
        );
        let numbers: Vec<_> = chart.values().map(|value| value.number).collect();
        assert_eq!(numbers, [800., 12000.]);
    }

    #[test]
    fn chooses_round_ticks() {
        assert_eq!(ticks(0., 47., 5.), [0., 10., 20., 30., 40., 50.]);
        assert_eq!(ticks(-3., 8., 4.), [-5., 0., 5., 10.]);
        assert_eq!(ticks(0., 0.4, 4.).len(), 5);
        assert_eq!(written(-1234567., 500.), "−1,234,567");
        assert_eq!(written(0.30000000000000004, 0.1), "0.3");
        assert_eq!(written(-0.0, 1.), "0");
    }

    #[test]
    fn keeps_neighbouring_colors_apart() {
        assert_eq!(palette(&Options::default()), COLORS);
        for accent in [
            "#1f3a5f", "#0b5d4e", "#c8102e", "#f2a600", "#257de1", "#5a5a5a",
        ] {
            let options = Options {
                accent_color: Some(accent.into()),
                ..Options::default()
            };
            let colors = palette(&options);
            assert_eq!(hex(colors[0]), accent);
            assert!(colors.len() >= 6, "{accent}: {colors:?}");
            for pair in colors.windows(2) {
                assert!(distance(pair[0], pair[1], None) >= 15., "{accent}");
                assert!(distance(pair[0], pair[1], Some(&PROTAN)) >= 8., "{accent}");
                assert!(distance(pair[0], pair[1], Some(&DEUTAN)) >= 8., "{accent}");
            }
        }
    }
}
