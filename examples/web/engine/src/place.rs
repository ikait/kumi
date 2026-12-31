//! 紙面の文字と、原稿の中の位置の対応。画面で直接編集するときに使う。

use std::cell::Cell;
use std::ops::Range;

use crate::markup::Place;

/// 一つの字形が表す原稿の範囲（バイト数）と、紙面の中で占める場所（pt）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub start: u32,
    pub end: u32,
    /// 左、上、幅、高さ。
    pub rect: [f32; 4],
}

/// XHTML の中の、要素に挟まれた文章。
#[derive(Debug)]
struct Node {
    /// 文字数で数えた範囲。
    start: u32,
    end: u32,
    /// `Origins::places` の中の、最初の文字の番号。
    first: usize,
    /// 文字参照を含み、文字の数と長さが違う。
    escaped: bool,
    /// 前に引いた文字の並びの、次の番号。
    next: Cell<usize>,
}

/// kumi-core が返す XHTML の中の位置から、原稿の中の位置を引く。
#[derive(Debug)]
pub struct Origins {
    nodes: Vec<Node>,
    /// 読みを除いた文字ごとの範囲。
    places: Vec<Place>,
}

impl Origins {
    /// `places` は、`html` の `<body>` の中の文字ごとの範囲。
    pub fn new(html: &str, places: &[Place]) -> Self {
        let body = html.find("<body>").unwrap_or(0);
        let mut at = html[..body].chars().count() as u32;
        let mut nodes = vec![];
        let mut kept = Vec::with_capacity(places.len());
        let mut places = places.iter().copied();
        let mut reading = false;
        let mut rest = &html[body..];
        while !rest.is_empty() {
            let tag = rest.starts_with('<');
            let end = if tag {
                rest.find('>').map_or(rest.len(), |end| end + 1)
            } else {
                rest.find('<').unwrap_or(rest.len())
            };
            let part = &rest[..end];
            let length = part.chars().count() as u32;
            if tag {
                reading = part == "<rt>";
            } else {
                // `&amp;` のような文字参照は、一文字と数える。
                let mut parts = part.split('&');
                let plain = parts.next().unwrap_or_default().chars().count();
                let count = parts
                    .map(|part| part.split_once(';').map_or("", |part| part.1))
                    .fold(plain, |count, part| count + 1 + part.chars().count());
                let own = places.by_ref().take(count);
                if reading {
                    own.for_each(drop);
                } else {
                    nodes.push(Node {
                        start: at,
                        end: at + length,
                        first: kept.len(),
                        escaped: count as u32 != length,
                        next: Cell::new(kept.len()),
                    });
                    kept.extend(own);
                }
            }
            at += length;
            rest = &rest[end..];
        }
        Self {
            nodes,
            places: kept,
        }
    }

    /// 同じ文章をもう一度描く前に、文字の並びを最初から数え直す。
    pub fn restart(&self) {
        for node in &self.nodes {
            node.next.set(node.first);
        }
    }

    /// `source` から始まる `count` 個の文字の並びの、最初の番号。
    ///
    /// kumi-core は、ルビ、縦中横、文字参照を含む文章では、どの部分にも全体の範囲を返す。
    /// その場合は、同じ文章の前の並びの続きとみなす。
    pub fn begin(&self, source: u32, count: usize) -> usize {
        let index = self.nodes.partition_point(|node| node.end <= source);
        let Some(node) = self.nodes.get(index) else {
            return self.places.len();
        };
        let first = if source < node.start || node.escaped {
            node.next.get()
        } else {
            node.first + (source - node.start) as usize
        };
        let end = first + count;
        for node in self.nodes[index..].iter().take_while(|n| n.first < end) {
            node.next.set(node.next.get().max(end));
        }
        first
    }

    /// 番号で選んだ文字の、原稿の中の範囲。
    pub fn range(&self, chars: Range<usize>) -> Option<Place> {
        let start = self.places.get(chars.start)?.0;
        let end = self.places.get(chars.end.checked_sub(1)?)?.1;
        Some((start, end))
    }
}

/// バイトごとに、先頭からの長さを UTF-16 で数えたもの。
pub fn units(text: &str) -> Vec<u32> {
    let mut units = Vec::with_capacity(text.len() + 1);
    let mut count = 0;
    for c in text.chars() {
        units.resize(units.len() + c.len_utf8(), count);
        count += c.len_utf16() as u32;
    }
    units.push(count);
    units
}

/// UTF-16 で数えた位置を、バイト数に直す。
pub fn byte_of(text: &str, unit: usize) -> Option<usize> {
    let mut count = 0;
    for (at, c) in text.char_indices() {
        if count >= unit {
            return Some(at);
        }
        count += c.len_utf16();
    }
    (count >= unit).then_some(text.len())
}
