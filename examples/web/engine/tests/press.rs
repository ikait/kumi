//! 入稿用の PDF の色、寸法、規格に必要な情報を、書き出したファイルの中身から確かめる。
//! 色の定義は tests/press/make.py で作った検査用のもの。
use std::collections::BTreeMap;
use std::io::Read;
use std::path::Path;

use kumi_web_engine::press::{Press, Settings};
use kumi_web_engine::Engine;
use serde_json::{json, Value};

const PROFILE: &[u8] = include_bytes!("press/test-cmyk.icc");
const POINTS: f32 = 72. / 25.4;

fn engine() -> Engine {
    let mut engine = Engine::default();
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.tmp/web-fonts");
    let names = [
        "NotoSerifJP-Regular",
        "NotoSerifJP-Bold",
        "NotoSansJP-Regular",
        "NotoSansJP-Bold",
    ];
    for (slot, name) in names.iter().enumerate() {
        let font = std::fs::read(folder.join(format!("{name}.otf")))
            .expect("先に scripts/build-web-demo.sh を実行して書体を取得してください");
        engine.add_font(slot, font, 0, None).unwrap();
    }
    engine
}

fn compose(engine: &mut Engine, text: &str, images: Value) {
    let options = json!({
        "text": text, "vertical": false, "width": 100, "height": 150,
        "marginTop": 20, "marginBottom": 20, "marginSide": 15,
        "fontSize": 10, "lineHeight": 1.75, "columns": 1,
        "sans": false, "justify": true, "indent": true,
        "proportional": false, "hanging": false, "pageNumbers": true,
        "contents": true, "images": images,
    });
    engine.compose(&options.to_string()).unwrap();
}

fn picture(size: (u32, u32), rgb: [u8; 3]) -> Vec<u8> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, size.0, size.1);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels = rgb.repeat((size.0 * size.1) as usize);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    bytes
}

/// 番号の付いた部品ごとの、辞書と、圧縮を解いたデータ。相互参照表の位置が正しいことも確かめる。
fn objects(pdf: &[u8]) -> BTreeMap<usize, (String, Vec<u8>)> {
    let tail = String::from_utf8_lossy(&pdf[pdf.len() - 40..]).into_owned();
    let start = tail.split("startxref\n").nth(1).unwrap();
    let start: usize = start.lines().next().unwrap().parse().unwrap();
    let table = std::str::from_utf8(&pdf[start..]).unwrap();
    let mut rows = table.lines();
    assert_eq!(rows.next(), Some("xref"));
    let size: usize = rows.next().unwrap()[2..].parse().unwrap();
    let rows: Vec<&str> = rows.take(size).collect();
    let mut found = BTreeMap::new();
    for (number, row) in rows.iter().enumerate().skip(1) {
        let at: usize = row[..10].parse().unwrap();
        let head = format!("{number} 0 obj\n");
        let body = pdf[at..].strip_prefix(head.as_bytes()).unwrap();
        let find = |mark: &[u8]| body.windows(mark.len()).position(|part| part == mark);
        let end = find(b"\nendobj").unwrap();
        let Some(split) = find(b"\nstream\n").filter(|split| *split < end) else {
            let text = String::from_utf8_lossy(&body[..end]).into_owned();
            found.insert(number, (text, vec![]));
            continue;
        };
        let dictionary = String::from_utf8_lossy(&body[..split]).into_owned();
        let length = dictionary.split("/Length ").nth(1).unwrap();
        let length: String = length.chars().take_while(char::is_ascii_digit).collect();
        let data = &body[split + 8..][..length.parse().unwrap()];
        let mut plain = vec![];
        if dictionary.contains("/FlateDecode") && !dictionary.contains("/DCTDecode") {
            flate2::read::ZlibDecoder::new(data)
                .read_to_end(&mut plain)
                .unwrap();
        } else {
            plain = data.to_vec();
        }
        found.insert(number, (dictionary, plain));
    }
    found
}

fn numbers(dictionary: &str, key: &str) -> Vec<f32> {
    let (_, rest) = dictionary.split_once(&format!("/{key}[")).unwrap();
    let (values, _) = rest.split_once(']').unwrap();
    values
        .split_whitespace()
        .map(|value| value.parse().unwrap())
        .collect()
}

/// 描く命令の並びから、色を決める命令とその値を取り出す。
fn colors(data: &[u8]) -> Vec<(String, Vec<f32>)> {
    let text = String::from_utf8_lossy(data).into_owned();
    let mut values = vec![];
    let mut found = vec![];
    for word in text.split_whitespace() {
        if let Ok(value) = word.parse() {
            values.push(value);
            continue;
        }
        if ["g", "G", "rg", "RG", "k", "K", "cs", "CS", "scn", "SCN"].contains(&word) {
            found.push((word.to_owned(), values.clone()));
        }
        values.clear();
    }
    found
}

const PAGE: &str = "![](photo.png){全面 page=1}\n[囲み] 題{x=右端 y=下端 width=50% background=#0b4f9e}\n白い文字。\n[囲み終わり]\n# 見出し\n墨の文字と、[赤い字]{赤}。\n![](gray.png){width=20%}\n";

fn press(settings: Value) -> BTreeMap<usize, (String, Vec<u8>)> {
    let mut engine = engine();
    assert!(engine.press_pdf("{}").is_err());
    engine
        .add_image("a", picture((300, 450), [200, 60, 30]))
        .unwrap();
    engine
        .add_image("b", picture((900, 900), [128; 3]))
        .unwrap();
    compose(
        &mut engine,
        PAGE,
        json!({ "photo.png": "a", "gray.png": "b" }),
    );
    assert!(engine.press_pdf("{}").is_err());
    assert_eq!(
        engine.add_profile(PROFILE.to_vec()).unwrap(),
        "Kumi test CMYK"
    );
    objects(&engine.press_pdf(&settings.to_string()).unwrap())
}

#[test]
fn everything_is_printed_with_inks() {
    let objects = press(json!({}));
    let all: Vec<&str> = objects.values().map(|(text, _)| text.as_str()).collect();
    assert!(!all
        .iter()
        .any(|text| text.contains("DeviceRGB") || text.contains("CalRGB")));
    assert!(all.iter().any(|text| text.contains("/Separation/All")));
    let pages: Vec<_> = objects
        .values()
        .filter(|(text, _)| text.contains("/Type/Page/") || text.contains("/Type/Page>"))
        .collect();
    assert!(pages.len() > 1);
    let mut used = vec![];
    for (page, _) in pages {
        let contents = page.split("/Contents ").nth(1).unwrap();
        let number = contents.split(' ').next().unwrap().parse().unwrap();
        used.extend(colors(&objects[&number].1));
    }
    let known = ["k", "K", "cs", "CS", "scn", "SCN"];
    assert!(
        used.iter().all(|(word, _)| known.contains(&word.as_str())),
        "{used:?}"
    );
    // 本文の黒は墨だけで刷り、白い文字にはインクを使わない。
    for ink in [[0., 0., 0., 1.], [0., 0., 0., 0.]] {
        assert!(used
            .iter()
            .any(|(word, values)| word == "k" && values == &ink));
    }
    // 墨だけの文字は、下の色に重ねて刷る。
    let over: Vec<_> = all
        .iter()
        .filter(|text| text.contains("/OP true"))
        .collect();
    assert_eq!(over.len(), 1);
    assert!(over[0].contains("/op true/OPM 1") && !over[0].contains("/ca"));
    // 灰色の画像は墨だけ、色のある画像は四色にする。
    let images = |space: &str| {
        let kind = format!("/ColorSpace/{space}");
        let image =
            |text: &&&str| text.contains("/Subtype/Image") && text.replace(' ', "").contains(&kind);
        all.iter().filter(image).count()
    };
    assert_eq!((images("DeviceCMYK"), images("DeviceGray")), (1, 1));
}

#[test]
fn the_sheet_has_room_for_cutting() {
    // 塗り足しの幅、トンボの有無、紙面の外側の幅（mm）。
    for (bleed, marks, room) in [(3., true, 15.), (5., false, 5.), (0., false, 0.)] {
        let objects = press(json!({ "bleed": bleed, "marks": marks }));
        let pages = objects
            .values()
            .filter(|(text, _)| text.contains("/TrimBox"));
        let pages: Vec<_> = pages.collect();
        assert!(!pages.is_empty());
        for (page, _) in pages {
            let near = |key: &str, wanted: [f32; 4]| {
                let found = numbers(page, key);
                let same = found
                    .iter()
                    .zip(wanted)
                    .all(|(a, b)| (a - b * POINTS).abs() < 0.02);
                assert!(same, "{key} {found:?} {wanted:?}");
            };
            near("MediaBox", [0., 0., 100. + room * 2., 150. + room * 2.]);
            near("TrimBox", [room, room, room + 100., room + 150.]);
            let edge = room - bleed;
            let (right, top) = (room + 100. + bleed, room + 150. + bleed);
            near("BleedBox", [edge, edge, right, top]);
        }
    }
}

/// PDF/X-4 に必要な情報があり、色の定義がそのまま入っている。
#[test]
fn the_file_says_how_to_print_it() {
    let objects = press(json!({ "date": [2026, 4, 5, 6, 7, 8] }));
    let with = |mark: &str| {
        let mut found = objects.values().filter(|(text, _)| text.contains(mark));
        let first = found.next().unwrap_or_else(|| panic!("{mark} がない"));
        assert!(found.next().is_none(), "{mark}");
        first
    };
    let (intent, _) = with("/S/GTS_PDFX/");
    assert!(intent.contains("/OutputConditionIdentifier(Custom)"));
    let number = intent.split("/DestOutputProfile ").nth(1).unwrap();
    let number = number.split(' ').next().unwrap().parse().unwrap();
    assert_eq!(objects[&number].1, PROFILE);
    assert!(with("/OutputIntents[").0.contains("/Type/Catalog"));
    let (info, _) = with("/GTS_PDFXVersion(PDF/X-4)");
    assert!(info.contains("/Trapped/False") && info.contains("D:20260405060708Z"));
    let metadata = String::from_utf8(with("/Subtype/XML").1.clone()).unwrap();
    for wanted in [
        "<pdfxid:GTS_PDFXVersion>PDF/X-4<",
        "<pdf:Trapped>False<",
        "<xmp:MetadataDate>2026-04-05T06:07:08+00:00<",
        "<xmpMM:VersionID>1<",
        "<xmpMM:RenditionClass>default<",
    ] {
        assert!(metadata.contains(wanted), "{wanted}");
    }
    // 目次の行は、紙に刷るときに働かないので、リンクにしない。
    assert!(!objects.values().any(|(text, _)| text.contains("/Annots")));
}

#[test]
fn problems_are_found_before_printing() {
    let mut engine = engine();
    engine
        .add_image("a", picture((100, 100), [200, 60, 30]))
        .unwrap();
    engine.add_image("b", picture((900, 900), [0; 3])).unwrap();
    let text = "はじめ\n![](coarse.png)\n![](fine.png){width=20%}\n![](lost.png){width=20%}\n[囲み] 端の題{x=左端 y=上端 width=40% border=なし}\n端の文字。\n[囲み終わり]\n";
    compose(
        &mut engine,
        text,
        json!({ "coarse.png": "a", "fine.png": "b" }),
    );
    let found: Value = serde_json::from_str(&engine.press_check().unwrap()).unwrap();
    let mut kinds: Vec<_> = found
        .as_array()
        .unwrap()
        .iter()
        .map(|one| (one["kind"].as_str().unwrap(), one["text"].as_str().unwrap()))
        .collect();
    kinds.sort_unstable();
    assert!(kinds.contains(&("low_resolution", "coarse.png")));
    assert!(kinds.contains(&("missing_image", "lost.png")));
    assert!(
        !kinds.iter().any(|(_, text)| *text == "fine.png"),
        "{kinds:?}"
    );
}

#[test]
fn unusable_profiles_and_settings_are_explained() {
    let mut engine = engine();
    let screen = moxcms::ColorProfile::new_srgb().encode().unwrap();
    for bytes in [b"icc".to_vec(), PROFILE[..2000].to_vec(), screen] {
        assert!(engine.add_profile(bytes).unwrap_err().contains("CMYK"));
    }
    engine.add_profile(PROFILE.to_vec()).unwrap();
    compose(&mut engine, "本文", json!({}));
    for settings in [
        r#"{"bleed":-1}"#,
        r#"{"bleed":21}"#,
        r#"{"bleed":null}"#,
        r#"{"other":1}"#,
    ] {
        assert!(engine.press_pdf(settings).is_err(), "{settings}");
    }
    assert!(engine.press_pdf("{}").is_ok());
}

/// 同梱の色の定義で、色の量が印刷の決まりに収まり、登録された印刷条件の名前が入る。
#[test]
fn the_bundled_profile_is_ready_for_japanese_printers() {
    let profile = include_bytes!("../../profiles/JapanColor2011Coated.icc");
    let press = Press::new(profile, Settings::default()).unwrap();
    let percent = |color| {
        press
            .ink(color)
            .map(|ink| (f32::from(ink) / 2.55).round() as i32)
    };
    assert_eq!(percent([255; 3]), [0, 0, 0, 0]);
    assert_eq!(percent([0; 3]), [0, 0, 0, 100]);
    // LittleCMS で同じ定義を使ったときの値。
    for (color, wanted) in [
        ([255, 0, 0], [0, 95, 96, 0]),
        ([0, 0, 255], [95, 84, 0, 0]),
        ([0, 128, 64], [86, 33, 94, 3]),
    ] {
        let found = percent(color);
        let near = found.iter().zip(wanted).all(|(a, b)| (a - b).abs() <= 1);
        assert!(near, "{color:?} {found:?}");
    }
    // 暗い色でも、インクの合計が Japan Color 2011 の上限の 350% を超えない。
    for red in (0..=60).step_by(6) {
        for green in (0..=60).step_by(6) {
            for blue in (0..=60).step_by(6) {
                let total: i32 = percent([red, green, blue]).iter().sum();
                assert!(total <= 351, "{red} {green} {blue} {total}");
            }
        }
    }
    let mut engine = engine();
    engine.add_profile(profile.to_vec()).unwrap();
    compose(&mut engine, "本文", json!({}));
    let objects = objects(&engine.press_pdf("{}").unwrap());
    let intent = "/OutputConditionIdentifier(JCS2011)";
    assert!(objects.values().any(|(text, _)| text.contains(intent)));
    assert!(objects.values().any(|(_, data)| data == profile));
}
