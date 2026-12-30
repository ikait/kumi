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
            lookups(self.gsub, b"vert", 1, 7)
        } else {
            vec![]
        };
        let tag = if vertical { b"vpal" } else { b"palt" };
        let metrics = lookups(self.gpos, tag, 1, 9);
        let em = f32::from(self.units_per_em.max(1));
        glyphs.iter().map(move |&glyph| {
            let Ok(glyph) = u16::try_from(glyph) else {
                return Trim::default();
            };
            // 一つの参照表では最初に合う副表だけを使い、別の参照表の結果は重ねる。
            let glyph = vert.iter().fold(glyph, |glyph, tables| {
                let found = tables.iter().find_map(|table| substitute(table, glyph));
                found.unwrap_or(glyph)
            });
            let (placement, advance) = metrics
                .iter()
                .filter_map(|tables| {
                    tables
                        .iter()
                        .find_map(|table| adjustment(table, glyph, vertical))
                })
                .fold((0., 0.), |sum, value| (sum.0 + value.0, sum.1 + value.1));
            Trim {
                // 値がないときに -0 を返さない。
                start: 0. - placement / em,
                end: (placement - advance) / em,
            }
        })
    }
}

/// 日本語の文章に使う機能の番号。同じ機能でも、文字体系や言語ごとに別の参照表を持つ書体がある。
/// すべてを合わせると二重に詰まるので、OS の字形処理と同じ優先順で一組だけを選ぶ。
fn japanese_features(data: &[u8]) -> Option<Vec<usize>> {
    let scripts = table(data, 4)?;
    let find = |list: &'_ [u8], base: usize, count: u16, tag: &[u8; 4]| {
        (0..usize::from(count))
            .map(|i| base + 6 * i)
            .find(|&at| list.get(at..at + 4) == Some(tag))
    };
    let count = u16_at(scripts, 0)?;
    let record = [b"kana", b"hani", b"DFLT", b"latn"]
        .into_iter()
        .find_map(|tag| find(scripts, 2, count, tag))?;
    let script = table(scripts, record + 4)?;
    let language = match find(script, 4, u16_at(script, 2)?, b"JAN ") {
        Some(record) => table(script, record + 4)?,
        None if u16_at(script, 0)? != 0 => table(script, 0)?,
        None => return None,
    };
    (0..usize::from(u16_at(language, 4)?))
        .map(|i| u16_at(language, 6 + 2 * i).map(usize::from))
        .collect()
}

/// 機能が使う参照表を適用する順に並べ、それぞれの副表を返す。拡張形式は中身まで進める。
fn lookups<'a>(data: &'a [u8], tag: &[u8; 4], kind: u16, extension: u16) -> Vec<Vec<&'a [u8]>> {
    let (Some(chosen), Some(features), Some(list)) =
        (japanese_features(data), table(data, 6), table(data, 8))
    else {
        return vec![];
    };
    let mut indices = std::collections::BTreeSet::new();
    for i in chosen {
        let record = 2 + 6 * i;
        if features.get(record..record + 4) != Some(tag) {
            continue;
        }
        let Some(feature) = table(features, record + 4) else {
            continue;
        };
        let count = usize::from(u16_at(feature, 2).unwrap_or(0));
        indices.extend((0..count).map_while(|j| u16_at(feature, 4 + 2 * j)));
    }
    let subtables = |index: u16| {
        let lookup = table(list, 2 + 2 * usize::from(index))?;
        let found = u16_at(lookup, 0)?;
        let count = usize::from(u16_at(lookup, 4)?);
        let tables = (0..count).filter_map(|k| {
            let sub = table(lookup, 6 + 2 * k)?;
            if found == kind {
                Some(sub)
            } else if found == extension && u16_at(sub, 2) == Some(kind) {
                sub.get(u32_at(sub, 4)?..)
            } else {
                None
            }
        });
        Some(tables.collect())
    };
    indices.into_iter().filter_map(subtables).collect()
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

    /// 日本語用と既定の文字体系を持つ表。日本語用は先頭の linked 個の参照表を使い、
    /// 既定は最後の参照表だけを使う。
    fn layout(tag: &[u8; 4], kind: u16, linked: u16, subs: &[&[u16]]) -> Vec<u8> {
        let count = subs.len() as u16;
        let mut scripts = be(&[2]);
        scripts.extend(b"DFLT");
        scripts.extend(be(&[14]));
        scripts.extend(b"kana");
        scripts.extend(be(&[26]));
        for feature in [1, 0] {
            scripts.extend(be(&[4, 0, 0, 0xffff, 1, feature]));
        }
        let mut features = be(&[2]);
        for at in [14, 18 + 2 * linked] {
            features.extend(tag);
            features.extend(be(&[at]));
        }
        features.extend(be(&[0, linked]));
        features.extend(be(&(0..linked).collect::<Vec<_>>()));
        features.extend(be(&[0, 1, count - 1]));
        let (mut offsets, mut tables) = (vec![count], vec![]);
        for sub in subs {
            offsets.push(2 + 2 * count + tables.len() as u16);
            tables.extend(be(&[kind, 0, 1, 8]));
            tables.extend(be(sub));
        }
        let feature_at = 10 + scripts.len() as u16;
        let mut out = be(&[1, 0, 10, feature_at, feature_at + features.len() as u16]);
        out.extend(scripts);
        out.extend(features);
        out.extend(be(&offsets));
        out.extend(tables);
        out
    }

    #[test]
    fn adds_lookups_of_the_japanese_script_only() {
        // 日本語用の二つの参照表は重ね、既定の文字体系だけが使う三つめは加えない。
        let sub = |advance: i16| [1, 8, 4, advance as u16, 1, 1, 5];
        let gpos = layout(b"palt", 1, 2, &[&sub(-100), &sub(-200), &sub(-400)]);
        let font = FontTables {
            gpos: &gpos,
            gsub: &[],
            units_per_em: 1000,
        };
        assert_eq!(
            font.trims(&[5], false).next(),
            Some(Trim {
                start: 0.,
                end: 0.3
            })
        );
    }

    #[test]
    fn reads_horizontal_placement_and_advance() {
        // 対象は字形 5 と 9。位置と送りを持つ。
        let gpos = layout(
            b"palt",
            1,
            1,
            &[&[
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
            ]],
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
        let gpos = layout(
            b"vpal",
            1,
            1,
            &[&[1, 10, 10, 60, -200i16 as u16, 1, 1, 105]],
        );
        let gsub = layout(b"vert", 1, 1, &[&[1, 6, 100, 2, 1, 5, 5, 0]]);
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
        let gpos = layout(b"palt", 1, 1, &[&[2, 16, 5, 2, 1, 2, 3, 4, 1, 2, 5, 9]]);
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
