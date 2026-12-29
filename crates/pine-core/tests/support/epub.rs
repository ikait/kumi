//! テストの中で組み立てる EPUB。文章は自作で、外部の書籍は使わない。

pub const CONTAINER: &str = r#"<?xml version="1.0"?>
<container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container">
  <rootfiles><rootfile full-path="OEBPS/book.opf" media-type="application/oebps-package+xml"/></rootfiles>
</container>"#;

pub const OPF: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier>urn:other</dc:identifier>
    <dc:identifier id="id">urn:uuid:rain</dc:identifier>
    <dc:title id="t">雨の
      停車場</dc:title>
    <dc:creator>山田 灯</dc:creator>
    <dc:creator>佐藤 澪</dc:creator>
    <dc:language>ja</dc:language>
    <dc:publisher>松の木文庫</dc:publisher>
    <meta property="dcterms:modified">2026-12-28T00:00:00Z</meta>
    <meta refines="#t" property="title-type">main</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="one" href="text/%E4%B8%80.xhtml" media-type="application/xhtml+xml"/>
    <item id="two" href="text/two.xhtml" media-type="application/xhtml+xml"/>
    <item id="note" href="text/note.xhtml" media-type="application/xhtml+xml"/>
    <item id="css" href="style/book.css" media-type="text/css"/>
    <item id="cover" href="image/cover.png" media-type="image/png" properties="cover-image"/>
  </manifest>
  <spine page-progression-direction="rtl">
    <itemref idref="one"/><itemref idref="two"/><itemref idref="note" linear="no"/>
  </spine>
</package>"##;

pub const NAV: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body>
<nav epub:type="landmarks"><ol><li><a href="text/two.xhtml">違う一覧</a></li></ol></nav>
<nav epub:type="toc"><h1>目次</h1><ol>
  <li><a href="text/%E4%B8%80.xhtml">第一章　<ruby>始発<rt>しはつ</rt></ruby>の傘</a></li>
  <li><span>第二部</span><ol>
    <li><a href="text/two.xhtml#station">停車場</a></li>
    <li><a href="https://example.org/">外部の案内</a></li>
  </ol></li>
</ol></nav></body></html>"#;

pub const ONE: &str = r##"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE html>
<html xmlns="http://www.w3.org/1999/xhtml">
<head>
  <title>始発の傘</title>
  <link rel="stylesheet" type="text/css" href="../style/book.css"/>
  <link rel="stylesheet" href="https://example.org/remote.css"/>
  <link rel="alternate stylesheet" href="../style/base.css"/>
  <style>p { text-indent: 1em }</style>
</head>
<body>
<section id="top"><h1>始発の傘</h1>
<p>始発の<ruby>汽笛<rt>きてき</rt></ruby>が聞こえ、澪は&amp;駅に着いた。</p></section>
<p id="picture"><img src="../image/cover.png" alt="雨の駅"/></p>
<p>傘の印<img src="../image/cover.png" width="20" height="10"/>を見て、<a href="two.xhtml#station">次の駅</a>と<a href="https://example.org/a?b=1&amp;c=2">案内</a>へ。<a href="#picture">注</a></p>
</body></html>"##;

pub const TWO: &str = r#"<html xmlns="http://www.w3.org/1999/xhtml"><head><title>二</title></head><body>
<p>前の段落。</p>
<h2 id="station">停車場</h2><p>雨が止んだ。</p>
<div><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 40 20"><title>地図</title><image xlink:href="../image/cover.png" width="40" height="20"/></svg></div>
<p><img src="../../../outside.png"/></p><p id="end"></p>
</body></html>"#;

pub const NOTE: &str = "<html><body><p>作り話の注。</p></body></html>";

pub const BOOK_CSS: &str = "@charset \"UTF-8\";\n@import url('base.css');\n/* 本文 */\nbody { font-size: 18px }\np { text-indent: 2em; color: #112233 }";
pub const BASE_CSS: &str =
    "html { writing-mode: vertical-rl } h1 { font-weight: bold } p { color: #445566 }";

/// 横 4、縦 2 の単色の PNG。
pub const PNG: &[u8] = b"\x89\x50\x4e\x47\x0d\x0a\x1a\x0a\x00\x00\x00\x0d\x49\x48\x44\x52\x00\x00\x00\x04\x00\x00\x00\x02\x08\x02\x00\x00\x00\xf0\xca\xea\x34\x00\x00\x00\x10\x49\x44\x41\x54\x78\x9c\x63\x38\xa1\xa1\x01\x47\x0c\xc8\x1c\x00\x76\xda\x08\xc1\xf4\xba\xfd\x50\x00\x00\x00\x00\x49\x45\x4e\x44\xae\x42\x60\x82";

#[derive(Clone)]
pub struct ZipFile {
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub deflate: bool,
    /// 一覧に書く展開後のサイズ。実際と違う値を書くときに使う。
    pub declared: Option<u32>,
    pub flags: u16,
}

#[derive(Clone)]
pub struct Book(pub Vec<ZipFile>);

impl Default for Book {
    fn default() -> Self {
        let mut book = Self(Vec::new());
        for (name, data) in [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/book.opf", OPF),
            ("OEBPS/nav.xhtml", NAV),
            ("OEBPS/text/一.xhtml", ONE),
            ("OEBPS/text/two.xhtml", TWO),
            ("OEBPS/text/note.xhtml", NOTE),
            ("OEBPS/style/book.css", BOOK_CSS),
            ("OEBPS/style/base.css", BASE_CSS),
        ] {
            book.set(name, data);
        }
        book.set("OEBPS/image/cover.png", PNG);
        book.0[0].deflate = false;
        book
    }
}

#[allow(dead_code)]
impl Book {
    pub fn set(&mut self, name: &str, data: impl AsRef<[u8]>) -> &mut ZipFile {
        self.0.retain(|file| file.name != name.as_bytes());
        self.0.push(ZipFile {
            name: name.into(),
            data: data.as_ref().to_vec(),
            deflate: true,
            declared: None,
            flags: 1 << 11,
        });
        self.0.last_mut().unwrap()
    }

    pub fn with(mut self, name: &str, data: impl AsRef<[u8]>) -> Self {
        self.set(name, data);
        self
    }

    pub fn replace(self, name: &str, from: &str, to: &str) -> Self {
        let file = self.0.iter().find(|f| f.name == name.as_bytes()).unwrap();
        let text = String::from_utf8(file.data.clone()).unwrap();
        assert!(text.contains(from), "{from}");
        let text = text.replace(from, to);
        self.with(name, text)
    }

    pub fn zip(&self) -> Vec<u8> {
        let mut output = Vec::new();
        let mut directory = Vec::new();
        for file in &self.0 {
            let data = if file.deflate {
                miniz_oxide::deflate::compress_to_vec(&file.data, 6)
            } else {
                file.data.clone()
            };
            let offset = output.len() as u32;
            let mut header = Vec::new();
            for value in [20, file.flags, if file.deflate { 8 } else { 0 }, 0, 0] {
                header.extend(u16::to_le_bytes(value));
            }
            for value in [
                crc32(&file.data),
                data.len() as u32,
                file.declared.unwrap_or(file.data.len() as u32),
            ] {
                header.extend(value.to_le_bytes());
            }
            header.extend((file.name.len() as u16).to_le_bytes());
            header.extend([0; 2]);
            output.extend(b"PK\x03\x04");
            output.extend(&header);
            output.extend(&file.name);
            output.extend(&data);
            directory.extend(b"PK\x01\x02\x14\0");
            directory.extend(&header);
            directory.extend([0; 10]);
            directory.extend(offset.to_le_bytes());
            directory.extend(&file.name);
        }
        let start = output.len() as u32;
        output.extend(&directory);
        output.extend(b"PK\x05\x06\0\0\0\0");
        for _ in 0..2 {
            output.extend((self.0.len() as u16).to_le_bytes());
        }
        output.extend((directory.len() as u32).to_le_bytes());
        output.extend(start.to_le_bytes());
        output.extend([0; 2]);
        output
    }
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb8_8320 * (crc & 1));
        }
    }
    !crc
}
