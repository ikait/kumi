//! 本文と段落用の限定した CSS。外部リソースの取得はホストが担当する。
use crate::model::InlineStyle;
use crate::style::{Kinsoku, LineEnd, OpeningBracket, ResolvedStyle, TextAlign, WritingMode};

fn number(s: &str, lo: f32, hi: f32) -> Option<f32> {
    s.parse::<f32>().ok().filter(|v| (lo..=hi).contains(v))
}

fn color(s: &str) -> Option<u32> {
    let hex = s.strip_prefix('#')?;
    let n = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some((n << 8) | 255),
        8 => Some(n),
        _ => None,
    }
}

/// 文中の一部に指定できる、文字の太さと色を読む。
pub(crate) fn inline_style(input: &str) -> InlineStyle {
    let mut style = InlineStyle::default();
    for (name, value) in input.split(';').filter_map(|entry| entry.split_once(':')) {
        let raw = value.trim();
        let value = raw.to_ascii_lowercase();
        match name.trim().to_ascii_lowercase().as_str() {
            "font-weight" => style.font_weight = font_weight(&value).or(style.font_weight),
            "color" => style.color_rgba = color(&value).or(style.color_rgba),
            "font-size" => style.font_scale = font_scale(&value).or(style.font_scale),
            "font-family" => style.font_family = font_family(raw).or(style.font_family),
            _ => {}
        }
    }
    style
}

/// 外側の文字に対する倍率。`150%` か `1.5em` と書く。
fn font_scale(value: &str) -> Option<f32> {
    let scale = match value.strip_suffix('%') {
        Some(value) => value.trim().parse::<f32>().ok()? / 100.,
        None => value.strip_suffix("em")?.trim().parse().ok()?,
    };
    (0.25..=4.).contains(&scale).then_some(scale)
}

fn font_family(value: &str) -> Option<String> {
    let names = value
        .split(',')
        .map(|s| s.trim().trim_matches(['\'', '"']))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(",");
    (!names.is_empty() && names.len() <= 128).then_some(names)
}

fn font_weight(value: &str) -> Option<u16> {
    match value {
        "bold" => Some(700),
        "normal" => Some(400),
        _ => value.parse().ok().filter(|n| (100..=900).contains(n)),
    }
}

pub(crate) fn declarations(style: &mut ResolvedStyle, input: &str) {
    let mut spacing = style.line_height / style.font_size;
    for entry in input.split(';') {
        let Some((name, value)) = entry.split_once(':') else {
            continue;
        };
        let raw = value.trim();
        let v = raw.to_ascii_lowercase();
        let v = v.as_str();
        let em = v.strip_suffix("em").unwrap_or(v);
        let t = &mut style.typography;
        match name.trim().to_ascii_lowercase().as_str() {
            "writing-mode" | "-webkit-writing-mode" | "-epub-writing-mode" => match v {
                "vertical-rl" => style.writing_mode = WritingMode::VerticalRl,
                "horizontal-tb" => style.writing_mode = WritingMode::HorizontalTb,
                _ => {}
            },
            "font-size" => {
                if let Some(x) = number(v.strip_suffix("px").unwrap_or(v), 12., 32.) {
                    style.font_size = x
                }
            }
            "line-height" => {
                if let Some(x) = number(v, 1.5, 2.5) {
                    spacing = x
                }
            }
            "font-family" => {
                if let Some(names) = font_family(raw) {
                    style.font_family = names
                }
            }
            "font-weight" => style.font_weight = font_weight(v).unwrap_or(style.font_weight),
            "color" => {
                if let Some(x) = color(v) {
                    style.color_rgba = x
                }
            }
            "text-indent" => {
                if let Some(x) = number(em, 0., 8.) {
                    style.text_indent = x
                }
            }
            "text-align" => {
                style.text_align = match v {
                    "start" => TextAlign::Start,
                    "center" => TextAlign::Center,
                    "end" => TextAlign::End,
                    "justify" => TextAlign::Justify,
                    _ => continue,
                }
            }
            "line-break" => {
                t.kinsoku = match v {
                    "loose" => Kinsoku::Loose,
                    "strict" => Kinsoku::Strict,
                    "normal" => Kinsoku::Normal,
                    _ => continue,
                }
            }
            "letter-spacing" => {
                if let Some(x) = number(em, -0.1, 1.) {
                    t.letter_spacing = x
                }
            }
            "text-autospace" => match v {
                "normal" | "ideograph-alpha ideograph-numeric" => t.mixed_spacing = 0.125,
                "no-autospace" => t.mixed_spacing = 0.,
                _ => {}
            },
            "--kumi-mixed-spacing" => {
                if let Some(x) = number(em, 0., 1.) {
                    t.mixed_spacing = x
                }
            }
            "--kumi-paragraph-spacing" => {
                if let Some(x) = number(em, 0., 5.) {
                    t.paragraph_spacing = x
                }
            }
            "--kumi-ruby-scale" => {
                if let Some(x) = number(v, 0.25, 0.75) {
                    t.ruby_scale = Some(x)
                }
            }
            "--kumi-ruby-overhang" => {
                if let Some(x) = number(em, 0., 1.) {
                    t.ruby_overhang = x
                }
            }
            "word-break" => match v {
                "keep-all" => t.keep_words = true,
                "normal" | "break-all" => t.keep_words = false,
                _ => {}
            },
            "column-count" => {
                if let Ok(n @ 1..=8) = v.parse::<usize>() {
                    t.columns = n
                }
            }
            "column-gap" => {
                if let Some(x) = number(em, 0., 8.) {
                    t.column_gap = x
                }
            }
            "--kumi-ruby-gap" => {
                if let Some(x) = number(em, 0., 0.5) {
                    t.ruby_gap = x
                }
            }
            "hanging-punctuation" => {
                t.hanging = match v {
                    "allow-end" => true,
                    "none" => false,
                    _ => continue,
                }
            }
            "font-feature-settings" => {
                if let Some((palt, vpal)) = proportional_features(v) {
                    t.palt = palt;
                    t.vpal = vpal;
                }
            }
            "text-spacing-trim" => {
                let (first, wrapped, adjacent, end) = match v {
                    "normal" => (false, false, true, LineEnd::TrimToFit),
                    "space-all" => (false, false, false, LineEnd::FullWidth),
                    "space-first" => (false, true, true, LineEnd::TrimToFit),
                    "trim-start" => (true, true, true, LineEnd::TrimToFit),
                    "trim-both" => (true, true, true, LineEnd::Trim),
                    _ => continue,
                };
                let bracket = |trim| {
                    if trim {
                        OpeningBracket::Flush
                    } else {
                        OpeningBracket::FullWidth
                    }
                };
                t.first_bracket = bracket(first);
                t.wrapped_bracket = bracket(wrapped);
                t.compress_adjacent = adjacent;
                t.line_end = end;
            }
            "--kumi-punctuation" => {
                (t.compress_adjacent, t.line_end) = match v {
                    "compress-adjacent" => (true, LineEnd::TrimToFit),
                    "full-width" => (false, LineEnd::FullWidth),
                    _ => continue,
                }
            }
            "--kumi-first-bracket" | "--kumi-wrap-bracket" => {
                let mode = match v {
                    "flush" => OpeningBracket::Flush,
                    "half-width" => OpeningBracket::HalfWidth,
                    "full-width" => OpeningBracket::FullWidth,
                    _ => continue,
                };
                if name.trim().eq_ignore_ascii_case("--kumi-first-bracket") {
                    t.first_bracket = mode;
                } else {
                    t.wrapped_bracket = mode;
                }
            }
            "--kumi-page-extent" => {
                if let Some(n) = number(v, 1., 65536.) {
                    t.page_extent = Some(n);
                }
            }
            "--kumi-oversized-table" => match v {
                "stack" => t.stack_tables = true,
                "error" => t.stack_tables = false,
                _ => {}
            },
            "--kumi-max-lines" => {
                if let Ok(n) = v.parse() {
                    t.max_lines = n
                }
            }
            "text-overflow" => match v {
                "ellipsis" => t.ellipsis = true,
                "clip" => t.ellipsis = false,
                _ => {}
            },
            "widows" => {
                if let Ok(n @ 1..=8) = v.parse::<usize>() {
                    t.widows = n
                }
            }
            "orphans" => {
                if let Ok(n @ 1..=8) = v.parse::<usize>() {
                    t.orphans = n
                }
            }
            _ => {}
        }
    }
    style.line_height = style.font_size * spacing;
}

/// 機能の並びから palt と vpal を読む。書き方が正しくない宣言は、CSS と同じく全体を無視する。
fn proportional_features(value: &str) -> Option<(bool, bool)> {
    let (mut palt, mut vpal) = (false, false);
    if value.eq_ignore_ascii_case("normal") {
        return Some((palt, vpal));
    }
    for item in value.split(',') {
        let item = item.trim();
        let quote = item.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (tag, state) = item[1..].split_once(quote)?;
        if tag.len() != 4 {
            return None;
        }
        let on = match state.trim() {
            "" => true,
            s if s.eq_ignore_ascii_case("on") => true,
            s if s.eq_ignore_ascii_case("off") => false,
            s => s.parse::<u32>().ok()? != 0,
        };
        match tag {
            "palt" => palt = on,
            "vpal" => vpal = on,
            _ => {}
        }
    }
    Some((palt, vpal))
}

pub(crate) fn sheet(style: &mut ResolvedStyle, css: &str) {
    parse_rules(css, |selectors, rules| {
        // 同じ対象が列挙されても宣言の適用と保存は一度だけにする。
        let mut applied = [false; 7];
        for name in selectors.split(',').map(str::trim) {
            match name {
                "body" | "html" | ":root" | "*" if !applied[0] => {
                    applied[0] = true;
                    declarations(style, rules);
                }
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                    let level = name.as_bytes()[1] - b'0';
                    if applied[level as usize] {
                        continue;
                    }
                    applied[level as usize] = true;
                    let entry = style.typography.heading_rules.entry(level).or_default();
                    entry.push_str(rules);
                    entry.push(';');
                }
                _ => {}
            }
        }
    });
}

fn parse_rules(css: &str, mut visit: impl FnMut(&str, &str)) {
    let mut rest = css;
    let mut clean = String::new();
    while let Some((prefix, tail)) = rest.split_once("/*") {
        clean.push_str(prefix);
        rest = tail.split_once("*/").map_or("", |(_, after)| after);
    }
    clean.push_str(rest);
    let mut depth = 0usize;
    let mut start = 0;
    let mut selector = None;
    for (pos, ch) in clean.char_indices() {
        match ch {
            '{' => {
                selector = if depth == 0 {
                    Some(&clean[start..pos])
                } else {
                    None
                };
                start = pos + 1;
                depth += 1;
            }
            '}' => {
                if let Some(selectors) = selector.filter(|_| depth == 1) {
                    let rules = &clean[start..pos];
                    visit(selectors, rules);
                }
                depth = depth.saturating_sub(1);
                start = pos + 1;
            }
            _ => {}
        }
    }
}

pub(crate) struct HeadingStyle {
    pub text: ResolvedStyle,
    pub before: f32,
    pub after: f32,
    /// 行の始まりの側の余白。
    pub indent: f32,
    pub new_page: bool,
}

impl HeadingStyle {
    pub fn resolve(body: &ResolvedStyle, rules: &str) -> Self {
        let mut text = body.clone();
        let (mut before, mut after, mut indent, mut new_page) = (0., 0., 0., false);
        for rule in rules.split(';') {
            let Some((key, value)) = rule.split_once(':') else {
                continue;
            };
            let value = value.trim();
            let margin = || number(value.strip_suffix("em").unwrap_or(value), 0., 8.);
            // 組み方向とページ寸法は段落をまたいで共通なので見出しでは変更しない。
            match key.trim().to_ascii_lowercase().as_str() {
                "font-size" if value.ends_with("em") => {
                    if let Some(scale) = number(&value[..value.len() - 2], 0.5, 3.) {
                        let size = (body.font_size * scale).clamp(12., 32.);
                        text.line_height = size * (text.line_height / text.font_size);
                        text.font_size = size;
                    }
                }
                "font-size"
                | "font-family"
                | "font-weight"
                | "text-indent"
                | "line-height"
                | "text-align"
                | "color"
                | "letter-spacing"
                | "line-break"
                | "word-break"
                | "text-spacing-trim"
                | "font-feature-settings"
                | "hanging-punctuation" => declarations(&mut text, rule),
                "margin-block-start" => before = margin().unwrap_or(before),
                "margin-block-end" => after = margin().unwrap_or(after),
                "margin-inline-start" => indent = margin().unwrap_or(indent),
                "break-before" if value == "page" || value == "auto" => new_page = value == "page",
                _ => {}
            }
        }
        Self {
            before: before * text.font_size,
            after: after * text.font_size,
            indent: indent * text.font_size,
            text,
            new_page,
        }
    }

    /// 本文に対する見出しの倍率を保つため、12〜32 の範囲で書式を決めた後に端末の倍率を掛ける。
    pub fn scaled(self) -> Self {
        let scale = self.text.typography.text_scale;
        Self {
            text: self.text.scaled(),
            before: self.before * scale,
            after: self.after * scale,
            indent: self.indent * scale,
            new_page: self.new_page,
        }
    }
}

/// 端末が換算した文字サイズの対応表（`元:換算後` を小さい順に空白で区切る）から本文の倍率を求める。
/// 本文の大きさは CSS を解決するまで決まらず、端末の換算は大きさごとに倍率が異なるため、
/// ホストから一つの倍率ではなく表を受け取る。
pub(crate) fn text_scale(table: &str, size: f32) -> Option<f32> {
    let points = table
        .split_whitespace()
        .map(|entry| {
            let (from, to) = entry.split_once(':')?;
            Some((number(from, 1., 100.)?, number(to, 1., 400.)?))
        })
        .collect::<Option<Vec<_>>>()?;
    let &(first, last) = &(points.first()?, points.last()?);
    let scaled = if size <= first.0 {
        size * first.1 / first.0
    } else if size >= last.0 {
        size * last.1 / last.0
    } else {
        let pair = points
            .windows(2)
            .find(|p| p[0].0 < p[1].0 && size <= p[1].0)?;
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        y0 + (y1 - y0) * (size - x0) / (x1 - x0)
    };
    Some((scaled / size).clamp(0.5, 4.))
}

#[derive(Default)]
pub(crate) struct Cascade {
    rules: Vec<(String, String)>,
    work: std::cell::Cell<usize>,
}

/// 照合の手間の上限。短い文書でも、大量のセレクタや長い class と要素を掛け合わせると終わらないため、
/// 実際の書籍に十分な値で止める。
const MAX_MATCHING_WORK: usize = 200_000_000;

impl Cascade {
    pub fn extend(&mut self, css: &str) {
        parse_rules(css, |selectors, rules| {
            self.rules.push((selectors.to_owned(), rules.to_owned()))
        });
    }

    /// 上限に達した後の照合は途中で終わるので、結果を使わずに失敗させる。
    pub fn exhausted(&self) -> bool {
        self.work.get() > MAX_MATCHING_WORK
    }

    /// 一回の照合に、走査する文字列の長さに応じた手間を足す。
    fn spend(&self, len: usize) {
        self.work.set(self.work.get().saturating_add(1 + len / 16));
    }

    pub fn matched(&self, node: roxmltree::Node<'_, '_>) -> String {
        self.collect(node, None)
    }

    pub fn rules(&self, node: roxmltree::Node<'_, '_>) -> String {
        self.collect(node, node.attribute("style"))
    }

    fn collect(&self, node: roxmltree::Node<'_, '_>, inline: Option<&str>) -> String {
        let mut entries = Vec::new();
        let mut add = |priority, css: &str| {
            for rule in css.split(';').map(str::trim).filter(|r| r.contains(':')) {
                let value = rule.strip_suffix("!important");
                entries.push((
                    (value.is_some(), priority),
                    value.unwrap_or(rule).to_owned(),
                ));
            }
        };
        for (selectors, css) in &self.rules {
            if let Some(priority) = selectors
                .split(',')
                .take_while(|_| !self.exhausted())
                .filter_map(|s| self.specificity(s, node))
                .max()
            {
                // 宣言は一つずつ切り出して複製するので、一文字ごとに数える。
                self.spend(css.len() * 16);
                add(priority, css)
            }
        }
        if let Some(css) = inline {
            add((true, 0, 0, 0), css)
        }
        // 安定ソートで詳細度が同じ宣言だけ記述順を保つ。
        entries.sort_by_key(|e| e.0);
        entries.into_iter().map(|(_, r)| r + ";").collect()
    }

    fn specificity(
        &self,
        selector: &str,
        node: roxmltree::Node<'_, '_>,
    ) -> Option<(bool, usize, usize, usize)> {
        self.spend(selector.len());
        let mut parts = selector.split_whitespace().rev();
        let mut current = node;
        if !self.matches_simple(parts.next()?, current) {
            return None;
        }
        for part in parts {
            current = current
                .ancestors()
                .skip(1)
                .find(|n| n.is_element() && self.matches_simple(part, *n))?;
        }
        Some((
            false,
            selector.matches('#').count(),
            selector.matches('.').count() + selector.matches(":root").count(),
            selector
                .split_whitespace()
                .filter(|s| !s.starts_with(['.', '#', '*', ':']))
                .count(),
        ))
    }

    fn matches_simple(&self, s: &str, node: roxmltree::Node<'_, '_>) -> bool {
        self.spend(s.len());
        if s == ":root" {
            return node.parent().is_some_and(|n| n.is_root());
        }
        let mut rest = s;
        let tag = &s[..s.find(['.', '#']).unwrap_or(s.len())];
        if !tag.is_empty() && tag != "*" && !node.tag_name().name().eq_ignore_ascii_case(tag) {
            return false;
        }
        rest = &rest[tag.len()..];
        while !rest.is_empty() {
            // 長い class を多数の条件で走査すると、セレクタ一つでも終わらない。
            if self.exhausted() {
                return false;
            }
            let id = rest.starts_with('#');
            rest = &rest[1..];
            let len = rest.find(['.', '#']).unwrap_or(rest.len());
            let token = &rest[..len];
            let ok = if id {
                node.attribute("id") == Some(token)
            } else {
                node.attribute("class").is_some_and(|v| {
                    // 空白で区切る処理は、単純な比較より遅い。重みは、手間 1 あたりの実測時間が
                    // ほかの照合とそろう値にする。
                    self.spend(v.len() * 4);
                    v.split_ascii_whitespace().any(|c| c == token)
                })
            };
            if token.is_empty() || !ok {
                return false;
            }
            rest = &rest[len..];
        }
        true
    }
}
