//! 組版済みの縦書き領域に字形を置く。ここで改行・縦中横の判定はやり直さない。
use icu_properties::{props::VerticalOrientation as Vo, CodePointMapData};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Form {
    Upright = 0,
    Rotated = 1,
    Corner = 2,
}

pub fn form(c: char) -> Form {
    // 中黒や半角の欧文記号には和文の句読点の補正を適用しない。
    if matches!(c, '、' | '。' | '，' | '．' | '､' | '｡') {
        return Form::Corner;
    }
    match CodePointMapData::<Vo>::new().get(c) {
        Vo::Rotated | Vo::TransformedRotated => Form::Rotated,
        _ => Form::Upright,
    }
}

/// 両ホストから文字列を同じ位置で切り出せるよう、終端を UTF-16 単位で返す。
pub fn segments(text: &str) -> impl Iterator<Item = (usize, Form)> + '_ {
    text.graphemes(true).scan(0, |end, glyph| {
        *end += glyph.encode_utf16().count();
        Some((*end, form(glyph.chars().next()?)))
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Metric {
    pub advance: f32,
    pub ink_x: f32,
    pub ink_y: f32,
    pub ink_width: f32,
    pub ink_height: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub struct Placement {
    pub start_y: f32,
    pub end_y: f32,
    pub offset_x: f32,
    pub offset_y: f32,
}

// 標準の全角枠では右上の四分領域の中央に置く。詰め組みで枠が狭い
// 場合や太い字形の場合は、墨が隣の文字に出ない範囲まで寄せる。
fn corner(extent: f32, ink: f32) -> f32 {
    (extent * 0.25).min(((extent - ink) * 0.5).max(0.0))
}

pub fn positions(
    metrics: &[Metric],
    height: f32,
    em: f32,
) -> Option<impl Iterator<Item = Placement> + '_> {
    if !height.is_finite() || height <= 0.0 || !em.is_finite() || em <= 0.0 {
        return None;
    }
    let mut total = 0.0_f64;
    for m in metrics {
        if ![m.advance, m.ink_x, m.ink_y, m.ink_width, m.ink_height]
            .iter()
            .all(|x| x.is_finite())
            || m.advance < 0.0
            || m.ink_width < 0.0
            || m.ink_height < 0.0
            || m.ink_x.abs() > f32::MAX / 2.0
            || m.ink_y.abs() > f32::MAX / 2.0
        {
            return None;
        }
        total += f64::from(m.advance.max(0.01));
    }
    let mut cursor = 0.0_f64;
    let mut end = 0.0;
    Some(metrics.iter().map(move |m| {
        let start = end;
        cursor += f64::from(m.advance.max(0.01));
        end = (f64::from(height) * (cursor / total)) as f32;
        let mut p = Placement {
            start_y: start,
            end_y: end,
            ..Placement::default()
        };
        if m.ink_width > 0.0 && m.ink_height > 0.0 {
            // 実際の描画原点からの墨の中心を引く。縦字形で既に移動済みの場合も同じ式になる。
            p.offset_x = corner(em, m.ink_width) - m.ink_x;
            p.offset_y = -corner(em.min(end - start), m.ink_height) - m.ink_y;
        }
        p
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grapheme_orientation_and_utf16_ends() {
        use Form::*;
        assert_eq!(
            segments("か\u{3099}Aー「」👩‍💻。").collect::<Vec<_>>(),
            [
                (2, Upright),
                (3, Rotated),
                (4, Rotated),
                (5, Rotated),
                (6, Rotated),
                (11, Upright),
                (12, Corner)
            ]
        );
        for c in "、。，．｡､".chars() {
            assert_eq!(form(c), Corner);
        }
        for c in "・あ漢々😀".chars() {
            assert_eq!(form(c), Upright);
        }
        for c in ".,!?1".chars() {
            assert_eq!(form(c), Rotated);
        }
    }

    #[test]
    fn ink_moves_only_once_and_stays_inside_compact_cell() {
        let mark = Metric {
            advance: 16.,
            ink_x: 4.,
            ink_y: -4.,
            ink_width: 4.,
            ink_height: 4.,
        };
        let fallback = Metric {
            ink_x: -4.,
            ink_y: 4.,
            ..mark
        };
        let normal = Metric {
            advance: 8.,
            ..Metric::default()
        };
        let input = [normal, mark, fallback];
        let p: Vec<_> = positions(&input, 40., 16.).unwrap().collect();
        assert_eq!(
            (p[0].start_y, p[0].end_y, p[1].start_y, p[2].end_y),
            (0., 8., 8., 40.)
        );
        assert_eq!((p[1].offset_x, p[1].offset_y), (0., 0.));
        assert_eq!((p[2].offset_x, p[2].offset_y), (8., -8.));
        let short = positions(&[mark], 6., 16.).unwrap().next().unwrap();
        assert_eq!(short.offset_y + mark.ink_y, -1.);
        assert!(positions(
            &[Metric {
                advance: f32::NAN,
                ..mark
            }],
            6.,
            16.
        )
        .is_none());
    }
}
