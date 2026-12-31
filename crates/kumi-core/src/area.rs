//! 本文がよける場所と、行ごとに使える長さ。
//!
//! 位置は、章全体を続けて組んだときの座標で表す。行の進む向きと行の向きに分けるので、
//! 縦書きと横書きの違いはここに現れない。

use crate::geometry::Rect;
use crate::layout::ViewportSpec;

const EPSILON: f32 = 0.01;

/// よける場所。
#[derive(Clone, Copy, Debug)]
struct Band {
    /// 行の進む向きの範囲。
    start: f32,
    end: f32,
    /// 行の向きの範囲。
    from: f32,
    to: f32,
}

/// 始まりの分かっているページ。
#[derive(Clone, Copy, Debug)]
struct Sheet {
    /// これより後ろに終わる行は、次のページに置く。
    limit: f32,
    next: f32,
}

/// 一行の中で、文字のある帯。
#[derive(Clone, Copy, Debug)]
pub(crate) struct Line {
    /// 次の行までの長さ。
    pub pitch: f32,
    /// 行の始まりから帯までの長さと、帯の太さ。
    pub inset: f32,
    pub thick: f32,
    /// 行の向きの字下げ。
    pub indent: f32,
}

/// 行を置く場所。
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Slot {
    pub at: f32,
    pub from: f32,
    pub length: f32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Area {
    bands: Vec<Band>,
    sheets: Vec<Sheet>,
    /// 行の向きの長さ。
    length: f32,
    /// 使える長さがこれより短い場所には、行を置かない。
    least: f32,
    /// 置けないときに進む長さ。
    step: f32,
}

impl Area {
    /// よける場所のない紙面。
    pub fn open(length: f32) -> Self {
        Self {
            length,
            ..Self::default()
        }
    }

    /// `origins` は、始まりの分かっているページの位置。`obstacles` はページごとのよける場所で、ページの左上から測る。
    pub fn new(
        origins: &[f32],
        obstacles: &[Vec<Rect>],
        viewport: ViewportSpec,
        vertical: bool,
    ) -> Self {
        let (length, capacity) = if vertical {
            (viewport.height, viewport.width)
        } else {
            (viewport.width, viewport.height)
        };
        let mut area = Self::open(length);
        for (index, &origin) in origins.iter().enumerate() {
            let next = origins.get(index + 1).copied();
            let limit = next.map_or(origin + capacity, |next| next.min(origin + capacity));
            area.sheets.extend(next.map(|next| Sheet { limit, next }));
            for rect in obstacles.get(index).into_iter().flatten() {
                let (start, end, from, to) = if vertical {
                    (
                        viewport.width - rect.right(),
                        viewport.width - rect.origin.x,
                        rect.origin.y,
                        rect.bottom(),
                    )
                } else {
                    (rect.origin.y, rect.bottom(), rect.origin.x, rect.right())
                };
                let band = Band {
                    start: origin + start.max(0.),
                    end: (origin + end).min(limit),
                    from: from.max(0.),
                    to: to.min(length),
                };
                if band.end > band.start + EPSILON && band.to > band.from + EPSILON {
                    area.bands.push(band);
                }
            }
        }
        area
    }

    /// 行を置く最小の長さと、行を送る単位を、本文の書式に合わせる。
    pub fn fitted(mut self, least: f32, step: f32) -> Self {
        (self.least, self.step) = (least.min(self.length), step.max(1.));
        self
    }

    /// 分けられない長さが必ず入るように、行を置く最小の長さを広げる。
    pub fn widened(&self, least: f32) -> Self {
        let least = self.least.max(least).min(self.length);
        Self {
            least,
            ..self.clone()
        }
    }

    pub fn is_open(&self) -> bool {
        self.bands.is_empty() && self.sheets.is_empty()
    }

    pub fn length(&self) -> f32 {
        self.length
    }

    /// どの行にも必ず入る長さ。
    pub fn least(&self) -> f32 {
        if self.is_open() {
            self.length
        } else {
            self.least
        }
    }

    /// `at` 以降で、最初に一行を置ける場所。
    pub fn slot(&self, at: f32, line: Line) -> Slot {
        self.find(at, line, self.least)
    }

    /// `at` 以降で、分けられない `length` × `extent` のものを最初に置ける場所。
    pub fn block(&self, at: f32, length: f32, extent: f32) -> Slot {
        let line = Line {
            pitch: extent,
            inset: 0.,
            thick: extent,
            indent: 0.,
        };
        self.find(at, line, length)
    }

    fn find(&self, mut at: f32, line: Line, least: f32) -> Slot {
        if self.is_open() {
            return Slot {
                at,
                from: 0.,
                length: (self.length - line.indent).max(0.),
            };
        }
        loop {
            for sheet in &self.sheets {
                if at < sheet.next - EPSILON && at + line.pitch > sheet.limit + EPSILON {
                    at = sheet.next;
                }
            }
            let start = at + line.inset;
            let end = start + line.thick;
            let mut blocked: Vec<_> = self
                .bands
                .iter()
                .filter(|band| band.start < end - EPSILON && band.end > start + EPSILON)
                .map(|band| (band.from, band.to))
                .collect();
            blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
            // 一行を左右に分けると読む順が分かりにくいので、いちばん長い場所だけを使う。
            let (mut from, mut length, mut open) = (0., 0., 0f32);
            for &(start, end) in blocked.iter().chain([&(self.length, self.length)]) {
                if start - open > length + EPSILON {
                    (from, length) = (open, start - open);
                }
                open = open.max(end);
            }
            if blocked.is_empty() || length - line.indent >= least - EPSILON {
                return Slot {
                    at,
                    from,
                    length: (length - line.indent).max(0.),
                };
            }
            // 行を一行ずつ送り、隣の段と行の位置をそろえる。
            at += self.step;
        }
    }

    /// `at` から続く段落の、行ごとの長さと、正しい長さが分かっている行の数。
    /// 最後の値は、それより後ろのすべての行に使う。よける場所をすべて過ぎれば、行の数に限りはない。
    /// `total` は段落を一行に置いたときの長さで、必要な行の数を見積もるために使う。
    pub fn lengths(&self, mut at: f32, line: Line, total: f32, em: f32) -> (Vec<f32>, usize) {
        let after = self.bands.iter().map(|band| band.end).fold(0., f32::max);
        let mut lengths = vec![];
        let mut room = 0.;
        let known = loop {
            let slot = self.slot(at, line);
            lengths.push(slot.length);
            // 行末に空きが残ることを見込んで、多めに用意する。
            room += (slot.length - em * 4.).max(em);
            at = slot.at + line.pitch;
            if at >= after {
                break usize::MAX;
            }
            if room > total {
                break lengths.len();
            }
        };
        lengths.push((self.length - line.indent).max(0.));
        while lengths.len() > 1 && lengths[lengths.len() - 1] == lengths[lengths.len() - 2] {
            lengths.pop();
        }
        (lengths, known)
    }

    /// 新しいページから始めるものの位置。次のページの始まりが分かっていれば、そこまで送る。
    pub fn next_page(&self, at: f32) -> f32 {
        let mut start = 0.;
        for sheet in &self.sheets {
            if at < sheet.next - EPSILON {
                return if (at - start).abs() < EPSILON {
                    at
                } else {
                    sheet.next
                };
            }
            start = sheet.next;
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(rects: Vec<Rect>) -> Area {
        let viewport = ViewportSpec {
            width: 200.,
            height: 100.,
        };
        Area::new(&[0.], &[rects], viewport, false).fitted(60., 20.)
    }

    const LINE: Line = Line {
        pitch: 20.,
        inset: 2.,
        thick: 16.,
        indent: 0.,
    };

    #[test]
    fn uses_the_longest_side_and_skips_narrow_ones() {
        let slot = |rect, at| {
            let slot = area(vec![rect]).slot(at, LINE);
            (slot.at, slot.from, slot.length)
        };
        let left = Rect::new(0., 0., 80., 40.);
        assert_eq!(slot(left, 0.), (0., 80., 120.));
        assert_eq!(slot(left, 40.), (40., 0., 200.));
        // 文字の帯に触れなければ、行の空きと重なってもよい。
        assert_eq!(slot(Rect::new(0., 0., 80., 41.), 40.), (40., 0., 200.));
        let middle = Rect::new(70., 0., 80., 40.);
        assert_eq!(slot(middle, 0.), (0., 0., 70.));
        let wide = Rect::new(30., 10., 140., 40.);
        assert_eq!(slot(wide, 0.), (60., 0., 200.));
    }

    #[test]
    fn keeps_lines_and_blocks_inside_known_pages() {
        let viewport = ViewportSpec {
            width: 200.,
            height: 100.,
        };
        let area = Area::new(&[0., 90.], &[], viewport, false).fitted(60., 20.);
        assert_eq!(area.slot(80., LINE).at, 90.);
        assert_eq!(area.block(50., 200., 60.).at, 90.);
        assert_eq!((area.next_page(0.), area.next_page(20.)), (0., 90.));
    }

    #[test]
    fn repeats_the_last_length() {
        let area = area(vec![Rect::new(0., 20., 80., 20.)]);
        assert_eq!(
            area.lengths(0., LINE, 1000., 10.),
            (vec![200., 120., 200.], usize::MAX)
        );
        assert_eq!(area.lengths(0., LINE, 100., 10.), (vec![200.], 1));
        assert_eq!(
            area.lengths(40., LINE, 1000., 10.),
            (vec![200.], usize::MAX)
        );
    }
}
