//! ブラウザーを使わずに紙面を PDF で確かめる。
//! cargo run --release --example render -- フォントのフォルダー 設定.json 原稿.txt 出力.pdf 画像…

use pine_web_engine::Engine;

const FONTS: [&str; 4] = [
    "NotoSerifJP-Regular",
    "NotoSerifJP-Bold",
    "NotoSansJP-Regular",
    "NotoSansJP-Bold",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [fonts, options, text, output, images @ ..] = args.as_slice() else {
        panic!("引数: フォントのフォルダー 設定.json 原稿.txt 出力.pdf 画像…");
    };
    let mut engine = Engine::default();
    for (slot, name) in FONTS.iter().enumerate() {
        let bytes = std::fs::read(format!("{fonts}/{name}.otf")).expect("フォントを読めない");
        engine.add_font(slot, bytes, 0, None).unwrap();
    }
    let mut options: serde_json::Value =
        serde_json::from_str(options).expect("設定が JSON ではない");
    options["text"] = std::fs::read_to_string(text)
        .expect("原稿を読めない")
        .into();
    for path in images {
        let name = path.rsplit('/').next().unwrap();
        let bytes = std::fs::read(path).expect("画像を読めない");
        engine.add_image(name, bytes).unwrap();
        options["images"][name] = name.into();
    }
    let start = std::time::Instant::now();
    let result: serde_json::Value =
        serde_json::from_str(&engine.compose(&options.to_string()).unwrap()).unwrap();
    let composed = start.elapsed();
    let pdf = engine.pdf().unwrap();
    println!(
        "{} ページ、組版 {composed:?}、PDF {:?}（{} バイト）、字形のない文字 {}",
        result["pages"].as_array().map_or(0, Vec::len),
        start.elapsed() - composed,
        pdf.len(),
        result["missing"]
    );
    std::fs::write(output, pdf).expect("PDF を書けない");
}
