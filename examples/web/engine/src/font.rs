//! 利用者の書体ファイルから、選ぶときに使う名前や太さを読む。

use serde_json::json;
use skrifa::raw::tables::name::Name;
use skrifa::raw::{FileRef, TableProvider};
use skrifa::{FontRef, MetadataProvider, Tag};

const FULL: u16 = 4;
/// 太さなどを除いた書体の名前。前のものを先に探す。
const FAMILY: [u16; 2] = [16, 1];

/// 日本語、英語、そのほかの順に探す。
fn name(table: &Name, id: u16) -> Option<String> {
    let records = table.name_record().iter();
    let mut found: Vec<_> = records
        .filter(|record| record.name_id().to_u16() == id)
        .filter_map(|record| {
            let order = match (record.platform_id(), record.language_id()) {
                (3, 0x411) => 0,
                (3, 0x409) => 1,
                (0 | 3, _) => 2,
                // 古い形式の名前は、欧文だけを正しく読める。
                (1, _) if record.encoding_id() == 0 => 3,
                _ => return None,
            };
            let text = record.string(table.string_data()).ok()?;
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            let text = text.trim().to_owned();
            (!text.is_empty()).then_some((order, text))
        })
        .collect();
    found.sort_by_key(|(order, _)| *order);
    found.into_iter().next().map(|(_, text)| text)
}

/// PDF に入れることを、書体が禁じている理由。
fn forbidden(kind: u16) -> Option<&'static str> {
    // OpenType の仕様の OS/2 表、fsType。
    if kind & 0xf == 2 {
        Some("PDF に入れることを許していない書体です。")
    } else if kind & 0x300 != 0 {
        Some("使う文字だけを PDF に入れることを許していない書体です。")
    } else {
        None
    }
}

/// 分類の情報がない書体では、名前から推し量る。
fn sans(panose: &[u8], name: &str) -> bool {
    match panose {
        [2, 11..=15, ..] => true,
        [2, 2..=10, ..] => false,
        _ => {
            let name = name.to_lowercase();
            let serif = ["明朝", "楷書", "教科書", "行書", "mincho", "ming", "song"];
            let serif = serif.iter().any(|word| name.contains(word));
            !serif && (!name.contains("serif") || name.contains("sans"))
        }
    }
}

fn face(font: &FontRef, index: usize) -> Result<serde_json::Value, String> {
    let broken = || String::from("書体の情報を読めませんでした。");
    let names = font.name().map_err(|_| broken())?;
    let family = FAMILY.iter().find_map(|&id| name(&names, id));
    let family = family.ok_or_else(broken)?;
    let axis = font.axes().get_by_tag(Tag::new(b"wght"));
    // 太さを変えられる書体の名前には、初めの太さが入っていることがある。
    let full = name(&names, FULL).filter(|_| axis.is_none());
    let full = full.unwrap_or_else(|| family.clone());
    let os2 = font.os2().ok();
    let kind = os2.as_ref().map_or(0, |table| table.fs_type());
    if let Some(reason) = forbidden(kind) {
        return Err(format!("「{full}」は、{reason}"));
    }
    if font.outline_glyphs().iter().next().is_none() {
        return Err(format!("「{full}」には、文字の輪郭がありません。"));
    }
    let panose = os2.as_ref().map_or(&[][..], |table| table.panose_10());
    let attributes = font.attributes();
    Ok(json!({
        "index": index,
        "name": full,
        "family": family,
        "weight": attributes.weight.value(),
        "italic": attributes.style != skrifa::attribute::Style::Normal,
        "variable": axis.is_some(),
        "sans": sans(panose, &format!("{full} {family}")),
        "japanese": font.charmap().map('あ').is_some_and(|id| id.to_u32() != 0),
    }))
}

/// ファイルの中の、使える書体を JSON で返す。使えるものがなければ理由を返す。
pub fn read(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(b"wOF") {
        return Err("WOFF と WOFF2 は使えません。同じ書体の OTF か TTF を選んでください。".into());
    }
    let unknown = "書体のファイルではありません。OTF、TTF、TTC のどれかを選んでください。";
    let fonts: Vec<_> = match FileRef::new(bytes).map_err(|_| unknown)? {
        FileRef::Font(font) => vec![Ok(font)],
        FileRef::Collection(fonts) => fonts.iter().collect(),
    };
    let mut found = vec![];
    let mut reason = unknown.to_owned();
    for (index, font) in fonts.iter().enumerate() {
        let Ok(font) = font else { continue };
        match face(font, index) {
            Ok(value) => found.push(value),
            Err(error) => reason = error,
        }
    }
    if found.is_empty() {
        return Err(reason);
    }
    Ok(json!(found).to_string())
}
