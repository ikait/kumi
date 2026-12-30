//! OpenType の palt / vpal から、字形の枠の前後にある空きを読む。
//! Android は縦書きの字幅を返さず、Core Text も詰めた位置を枠に対する値では返さない。
//! 両 OS で同じ結果になるよう、書体の表を直接読む。
//! 壊れた書体でも範囲外を読まないよう、どの読み取りも失敗なら None にする。

/// 書体から必要な表だけを取り出したもの。
#[derive(Clone, Copy, Debug, Default)]
pub struct FontTables<'a> {
    pub gpos: &'a [u8],
    pub gsub: &'a [u8],
    pub units_per_em: u16,
}

/// 枠の前後から除く長さ。文字の大きさに対する倍率。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Trim {
    pub start: f32,
    pub end: f32,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let bytes = data.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([bytes[0], bytes[1]]))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(4)?)?;
    usize::try_from(u32::from_be_bytes(bytes.try_into().ok()?)).ok()
}

/// at にある 16 ビットのオフセットが指す位置から後ろ。
fn table(data: &[u8], at: usize) -> Option<&[u8]> {
    data.get(usize::from(u16_at(data, at)?)..)
}

impl<'a> FontTables<'a> {
    /// ttf、otf、ttc のファイル全体から表を探す。
    pub fn from_file(file: &'a [u8], index: u32) -> Option<Self> {
        let directory = if file.starts_with(b"ttcf") {
            if u32_at(file, 8)? <= index as usize {
                return None;
            }
            u32_at(file, 12 + 4 * index as usize)?
        } else {
            0
        };
        let directory = file.get(directory..)?;
        let find = |tag: &[u8; 4]| {
            (0..usize::from(u16_at(directory, 4)?)).find_map(|i| {
                let record = directory.get(12 + 16 * i..28 + 16 * i)?;
                if !record.starts_with(tag) {
                    return None;
                }
                let start = u32_at(record, 8)?;
                file.get(start..start.checked_add(u32_at(record, 12)?)?)
            })
        };
        Some(Self {
            gpos: find(b"GPOS").unwrap_or_default(),
            gsub: find(b"GSUB").unwrap_or_default(),
            units_per_em: u16_at(find(b"head")?, 18)?,
        })
    }

    /// 横書きの字形番号ごとに、palt または vpal が除く空きを返す。
    /// 書体に情報のない字形では 0 になる。
    pub fn trims<'b>(
        &'b self,
        glyphs: &'b [u32],
        vertical: bool,
    ) -> impl Iterator<Item = Trim> + 'b {
        let vert = if vertical {
            subtables(self.gsub, b"vert", 1, 7)
        } else {
            vec![]
        };
        let tag = if vertical { b"vpal" } else { b"palt" };
        let metrics = subtables(self.gpos, tag, 1, 9);
        let em = f32::from(self.units_per_em.max(1));
        glyphs.iter().map(move |&glyph| {
            let Ok(glyph) = u16::try_from(glyph) else {
                return Trim::default();
            };
            let glyph = vert
                .iter()
                .find_map(|table| substitute(table, glyph))
                .unwrap_or(glyph);
            metrics
                .iter()
                .find_map(|table| adjustment(table, glyph, vertical))
                .map_or(Trim::default(), |(placement, advance)| Trim {
                    start: -placement / em,
                    end: (placement - advance) / em,
                })
        })
    }
}

/// 機能が使う参照表のうち、指定した種類の副表。拡張形式は中身まで進める。
/// 文字体系と言語による違いは字幅の情報にないので、区別しない。
fn subtables<'a>(data: &'a [u8], tag: &[u8; 4], kind: u16, extension: u16) -> Vec<&'a [u8]> {
    let mut out = vec![];
    let mut seen = vec![];
    let (Some(features), Some(lookups)) = (table(data, 6), table(data, 8)) else {
        return out;
    };
    for i in 0..usize::from(u16_at(features, 0).unwrap_or(0)) {
        let record = 2 + 6 * i;
        if features.get(record..record + 4) != Some(tag) {
            continue;
        }
        let Some(feature) = table(features, record + 4) else {
            continue;
        };
        for j in 0..usize::from(u16_at(feature, 2).unwrap_or(0)) {
            let Some(index) = u16_at(feature, 4 + 2 * j).filter(|index| !seen.contains(index))
            else {
                continue;
            };
            seen.push(index);
            let Some(lookup) = table(lookups, 2 + 2 * usize::from(index)) else {
                continue;
            };
            let found = u16_at(lookup, 0);
            for k in 0..usize::from(u16_at(lookup, 4).unwrap_or(0)) {
                let Some(sub) = table(lookup, 6 + 2 * k) else {
                    continue;
                };
                if found == Some(kind) {
                    out.push(sub);
                } else if found == Some(extension) && u16_at(sub, 2) == Some(kind) {
                    out.extend(u32_at(sub, 4).and_then(|at| sub.get(at..)));
                }
            }
        }
    }
    out
}

/// 字形が対象の一覧の何番目にあるか。
fn coverage(data: &[u8], glyph: u16) -> Option<usize> {
    let format = u16_at(data, 0)?;
    let size = match format {
        1 => 2,
        2 => 6,
        _ => return None,
    };
    let (mut low, mut high) = (0, usize::from(u16_at(data, 2)?));
    while low < high {
        let middle = (low + high) / 2;
        let at = 4 + size * middle;
        let first = u16_at(data, at)?;
        let last = if format == 1 {
            first
        } else {
            u16_at(data, at + 2)?
        };
        if glyph < first {
            high = middle;
        } else if glyph > last {
            low = middle + 1;
        } else if format == 1 {
            return Some(middle);
        } else {
            return Some(usize::from(u16_at(data, at + 4)?) + usize::from(glyph - first));
        }
    }
    None
}

fn substitute(data: &[u8], glyph: u16) -> Option<u16> {
    let index = coverage(table(data, 2)?, glyph)?;
    match u16_at(data, 0)? {
        1 => Some(glyph.wrapping_add(u16_at(data, 4)?)),
        2 if index < usize::from(u16_at(data, 4)?) => u16_at(data, 6 + 2 * index),
        _ => None,
    }
}

/// 進む向きの位置と送りの増減。縦の位置は上が正なので、進む向きに直して返す。
fn adjustment(data: &[u8], glyph: u16, vertical: bool) -> Option<(f32, f32)> {
    let index = coverage(table(data, 2)?, glyph)?;
    let format = u16_at(data, 4)?;
    let size = 2 * format.count_ones() as usize;
    let record = match u16_at(data, 0)? {
        1 => 6,
        2 if index < usize::from(u16_at(data, 6)?) => 8 + size * index,
        _ => return None,
    };
    // 値は XPlacement、YPlacement、XAdvance、YAdvance の順に、指定のあるものだけが並ぶ。
    let value = |bit: u16| {
        if format & bit == 0 {
            return Some(0.);
        }
        let before = (format & (bit - 1)).count_ones() as usize;
        Some(f32::from(u16_at(data, record + 2 * before)? as i16))
    };
    Some(if vertical {
        (-value(2)?, value(8)?)
    } else {
        (value(1)?, value(4)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }

    /// 機能を一つ、参照表を一つだけ持つ表。
    fn layout(tag: &[u8; 4], kind: u16, sub: &[u16]) -> Vec<u8> {
        let mut out = be(&[1, 0, 0, 10, 24, 1]);
        out.extend(tag);
        out.extend(be(&[8, 0, 1, 0]));
        // 参照表の一覧。
        out.extend(be(&[1, 4, kind, 0, 1, 8]));
        out.extend(be(sub));
        out
    }

    #[test]
    fn reads_horizontal_placement_and_advance() {
        // 対象は字形 5 と 9。位置と送りを持つ。
        let gpos = layout(
            b"palt",
            1,
            &[
                2,
                16,
                5,
                2,
                -50i16 as u16,
                -120i16 as u16,
                0,
                -80i16 as u16,
                1,
                2,
                5,
                9,
            ],
        );
        let font = FontTables {
            gpos: &gpos,
            gsub: &[],
            units_per_em: 1000,
        };
        let trims: Vec<_> = font.trims(&[5, 9, 7, 70000], false).collect();
        assert_eq!(
            trims,
            [
                Trim {
                    start: 0.05,
                    end: 0.07
                },
                Trim {
                    start: 0.,
                    end: 0.08
                },
                Trim::default(),
                Trim::default(),
            ]
        );
        assert!(font.trims(&[5], true).all(|t| t == Trim::default()));
    }

    #[test]
    fn vertical_values_belong_to_the_vertical_form() {
        // 縦組み用の字形 105 が、上へ 60、送りを 200 減らす値を持つ。
        let gpos = layout(b"vpal", 1, &[1, 10, 10, 60, -200i16 as u16, 1, 1, 105]);
        let gsub = layout(b"vert", 1, &[1, 6, 100, 2, 1, 5, 5, 0]);
        let font = FontTables {
            gpos: &gpos,
            gsub: &gsub,
            units_per_em: 1000,
        };
        assert_eq!(
            font.trims(&[5], true).next(),
            Some(Trim {
                start: 0.06,
                end: 0.14
            })
        );
    }

    #[test]
    fn broken_tables_give_no_trim() {
        let gpos = layout(b"palt", 1, &[2, 16, 5, 2, 1, 2, 3, 4, 1, 2, 5, 9]);
        for len in 0..gpos.len() {
            let font = FontTables {
                gpos: &gpos[..len],
                gsub: &gpos[..len],
                units_per_em: 0,
            };
            assert_eq!(font.trims(&[5, 9], false).count(), 2);
            let _ = FontTables::from_file(&gpos[..len], 0);
        }
        assert!(FontTables::from_file(b"ttcf\0\x01\0\0\0\0\0\x01\xff\xff\xff\xff", 0).is_none());
    }
}
