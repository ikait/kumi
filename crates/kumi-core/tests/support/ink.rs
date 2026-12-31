use kumi_core::geometry::Rect;

/// 描画枠の両端にある約物の空きを除く。空きは隣の字や行の外に重なってもよいが、墨は重ならない。
pub fn ink_box(text: &str, mut rect: Rect, em: f32, vertical: bool) -> Rect {
    let (origin, size) = if vertical {
        (&mut rect.origin.y, &mut rect.size.height)
    } else {
        (&mut rect.origin.x, &mut rect.size.width)
    };
    if text.starts_with(['「', '『', '（', '〈', '《', '【', '〔']) {
        *origin += em * 0.5;
        *size -= em * 0.5;
    }
    if text.ends_with([
        '、', '。', '，', '．', '」', '』', '）', '〉', '》', '】', '〕',
    ]) {
        *size -= em * 0.5;
    }
    // 中黒は前後に四分の一字ずつ空きを持つ。
    let middle = ['・', '：', '；'];
    if text.starts_with(middle) {
        *origin += em * 0.25;
        *size -= em * 0.25;
    }
    if text.ends_with(middle) {
        *size -= em * 0.25;
    }
    rect
}
