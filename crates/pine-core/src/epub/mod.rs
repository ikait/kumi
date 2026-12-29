//! 暗号化されていない EPUB 3 を読む。
//!
//! 書誌、読み順、目次を開いた時点で読み、章と画像は求められたときだけ展開する。ディスクへの書き出しや
//! 通信はしない。DRM、固定レイアウト、メディアオーバーレイ、スクリプト、EPUB 2 は対象外。

mod archive;
mod chapter;
mod css;
mod image;
mod package;
mod path;
mod xml;

use archive::Archive;
pub use chapter::EpubChapter;
use package::Package;
pub use package::{EpubMetadata, EpubTocEntry, PageProgression, SpineItem};
use std::io::{Read, Seek};
use thiserror::Error;

/// 上限。信頼できないファイルを開いても、スマートフォンのメモリーと時間を使い切らない値にする。
/// 理由は `docs/design-decisions.md` に記す。
pub mod limits {
    /// EPUB ファイル自体の大きさ。
    pub const MAX_ARCHIVE: u64 = 512 << 20;
    /// 入れ物の中のファイル数。
    pub const MAX_FILES: usize = 10_000;
    /// ZIP の一覧の大きさ。
    pub const MAX_DIRECTORY: usize = 4 << 20;
    /// 本の中の位置を表す名前の長さ（バイト）。
    pub const MAX_NAME: usize = 1_024;
    /// 宣言された展開後のサイズの合計。
    pub const MAX_TOTAL: u64 = 1 << 30;
    /// XML、XHTML、CSS の 1 ファイル。
    pub const MAX_TEXT: u32 = 4 << 20;
    /// 画像などの 1 ファイル。
    pub const MAX_RESOURCE: u32 = 64 << 20;
    /// 一枚の画像の画素数。
    pub const MAX_PIXELS: u64 = 100_000_000;
    /// 一章に適用する CSS の合計。
    pub const MAX_CSS: usize = 1 << 20;
    /// 一章で読む CSS の延べ数。
    pub const MAX_SHEETS: usize = 64;
    /// 一章の画像とリンクに書き込む参照の合計。
    pub const MAX_REFERENCES: usize = 16 << 20;
    /// 一つの XML の要素や文字列の数。
    pub const MAX_NODES: u32 = 200_000;
    /// XML の入れ子の深さ。
    pub const MAX_DEPTH: u32 = 100;
    /// 一つのタグの属性の数。
    pub const MAX_TAG_ATTRIBUTES: usize = 4_000;
    /// 一つの XML の名前空間の宣言の数。
    pub const MAX_NAMESPACES: usize = 10_000;
}

pub type Result<T> = std::result::Result<T, EpubError>;

#[derive(Debug, Error)]
pub enum EpubError {
    #[error("EPUB を読み込めない: {0}")]
    Io(#[from] std::io::Error),
    #[error("EPUB が壊れている: {0}")]
    Invalid(String),
    #[error("対応していない EPUB: {0}")]
    Unsupported(String),
    #[error("暗号化されている: {0}")]
    Encrypted(String),
    #[error("上限を超えている: {0}")]
    TooLarge(&'static str),
    #[error("本の中に見つからない: {0}")]
    NotFound(String),
}

/// 開いた本。複数のスレッドから同時に読める。
pub struct Epub {
    archive: Archive,
    package: Package,
}

impl Epub {
    pub fn open(source: impl Read + Seek + Send + 'static) -> Result<Self> {
        let archive = Archive::open(Box::new(source))?;
        let package = Package::read(&archive)?;
        Ok(Self { archive, package })
    }

    pub fn metadata(&self) -> &EpubMetadata {
        &self.package.metadata
    }

    /// 読み順に並べた章。`path` を章の識別子として使う。
    pub fn spine(&self) -> &[SpineItem] {
        &self.package.spine
    }

    pub fn page_progression(&self) -> PageProgression {
        self.package.page_progression
    }

    /// 入れ子を深さ付きの一列に並べた目次。目次のない本では空。
    pub fn toc(&self) -> &[EpubTocEntry] {
        &self.package.toc
    }

    /// 表紙に指定された画像の、本の中の位置。
    pub fn cover(&self) -> Option<&str> {
        self.package.cover.as_deref()
    }

    /// 章の CSS と画像の参照を解決し、単独で組版できる XHTML にする。
    pub fn chapter(&self, path: &str) -> Result<EpubChapter> {
        if !self.package.spine.iter().any(|item| item.path == path) {
            return Err(EpubError::NotFound(path.into()));
        }
        chapter::read(self, path)
    }

    /// 本の中のファイルをそのまま読む。
    pub fn resource(&self, path: &str) -> Result<Vec<u8>> {
        self.check_readable(path)?;
        self.archive
            .read(path, limits::MAX_RESOURCE, "画像などのファイル")
    }

    /// 本文のリンクを、章の位置と断片に分ける。本の外や、読み順にない文書は `None`。
    pub fn link(&self, target: &str) -> Option<(String, Option<String>)> {
        match path::resolve("", target) {
            path::Target::Local { path, fragment }
                if self.package.spine.iter().any(|item| item.path == path) =>
            {
                Some((path, fragment))
            }
            _ => None,
        }
    }

    fn check_readable(&self, path: &str) -> Result<()> {
        if self.package.obfuscated.contains(path) {
            return Err(EpubError::Encrypted(path.into()));
        }
        Ok(())
    }
}
