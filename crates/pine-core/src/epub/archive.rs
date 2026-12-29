//! EPUB の入れ物として使う ZIP。ディスクには展開せず、必要なファイルだけをメモリーに読む。
//!
//! 一覧に書かれたサイズや位置は信用せず、読む前に上限と、読んだ後に実際の長さと CRC を確かめる。

use super::limits::{MAX_ARCHIVE, MAX_DIRECTORY, MAX_FILES, MAX_NAME, MAX_TOTAL};
use super::{path, EpubError, Result};
use std::collections::BTreeMap;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Mutex, PoisonError};

const LOCAL_HEADER: usize = 30;
const CENTRAL_HEADER: usize = 46;
const END_RECORD: usize = 22;
/// 暗号化を示すビット。通常の暗号化、強い暗号化、一覧の暗号化。
const ENCRYPTED: u16 = 1 | 1 << 6 | 1 << 13;

pub(super) trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

struct Entry {
    offset: u32,
    compressed: u32,
    size: u32,
    crc: u32,
    deflated: bool,
}

pub(super) struct Archive {
    // 本文を背景で読む間に、画面側から画像を読むことがある。
    source: Mutex<Box<dyn Source>>,
    entries: BTreeMap<String, Entry>,
    directory: u32,
}

fn invalid<T>(message: &str) -> Result<T> {
    Err(EpubError::Invalid(message.into()))
}

fn u16_at(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

fn u32_at(data: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]])
}

fn read_at(source: &mut dyn Source, offset: u64, len: usize) -> Result<Vec<u8>> {
    source.seek(SeekFrom::Start(offset))?;
    let mut data = vec![0; len];
    source.read_exact(&mut data)?;
    Ok(data)
}

impl Archive {
    pub fn open(mut source: Box<dyn Source>) -> Result<Self> {
        let len = source.seek(SeekFrom::End(0))?;
        if len > MAX_ARCHIVE {
            return Err(EpubError::TooLarge("EPUB ファイル"));
        }
        if len < END_RECORD as u64 {
            return invalid("ZIP の終端がない");
        }
        let tail_len = len.min((END_RECORD + usize::from(u16::MAX)) as u64) as usize;
        let tail_start = len - tail_len as u64;
        let tail = read_at(&mut *source, tail_start, tail_len)?;
        // コメントの長さがファイルの末尾と一致するものだけを終端とみなす。
        let Some(end) = (0..=tail_len - END_RECORD).rev().find(|&at| {
            tail[at..].starts_with(b"PK\x05\x06")
                && at + END_RECORD + usize::from(u16_at(&tail, at + 20)) == tail_len
        }) else {
            return invalid("ZIP の終端がない");
        };
        let count = u16_at(&tail, end + 10);
        let size = u32_at(&tail, end + 12);
        let directory = u32_at(&tail, end + 16);
        if count == u16::MAX || size == u32::MAX || directory == u32::MAX {
            return Err(EpubError::Unsupported("ZIP64".into()));
        }
        if u32_at(&tail, end + 4) != 0 || u16_at(&tail, end + 8) != count {
            return invalid("分割された ZIP");
        }
        if usize::from(count) > MAX_FILES {
            return Err(EpubError::TooLarge("ファイル数"));
        }
        if size as usize > MAX_DIRECTORY {
            return Err(EpubError::TooLarge("ファイルの一覧"));
        }
        if u64::from(directory) + u64::from(size) > tail_start + end as u64 {
            return invalid("ZIP の一覧の位置");
        }
        let data = read_at(&mut *source, directory.into(), size as usize)?;
        let entries = parse_directory(&data, count, directory)?;
        Ok(Self {
            source: Mutex::new(source),
            entries,
            directory,
        })
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// 宣言されたサイズが上限を超える場合は、展開せずに拒否する。
    pub fn read(&self, name: &str, limit: u32, what: &'static str) -> Result<Vec<u8>> {
        let entry = self.entry(name)?;
        // 展開後を小さく偽っても、圧縮データの読み込みでメモリーを使い切らせない。
        // Deflate は縮まない内容を最大で 8 分の 1 ほど大きくする。
        if entry.size > limit || entry.compressed > limit + limit / 8 {
            return Err(EpubError::TooLarge(what));
        }
        let data = self.raw(name, entry, entry.compressed)?;
        let data = if entry.deflated {
            // 宣言より長い中身を見分けられるよう、1 バイトだけ余分に許す。
            miniz_oxide::inflate::decompress_to_vec_with_limit(&data, entry.size as usize + 1)
                .map_err(|_| EpubError::Invalid(format!("展開できない: {name}")))?
        } else {
            data
        };
        if data.len() != entry.size as usize || crc32(&data) != entry.crc {
            return invalid(&format!("内容が一覧と一致しない: {name}"));
        }
        Ok(data)
    }

    /// 画像の寸法を調べるための先頭部分。途中までなので内容の一致は確かめない。
    pub fn prefix(&self, name: &str, len: u32) -> Result<Vec<u8>> {
        let entry = self.entry(name)?;
        let data = self.raw(name, entry, entry.compressed.min(len))?;
        if !entry.deflated {
            return Ok(data);
        }
        Ok(
            miniz_oxide::inflate::decompress_to_vec_with_limit(&data, len as usize)
                .unwrap_or_else(|error| error.output),
        )
    }

    fn entry(&self, name: &str) -> Result<&Entry> {
        self.entries
            .get(name)
            .ok_or_else(|| EpubError::NotFound(name.into()))
    }

    fn raw(&self, name: &str, entry: &Entry, len: u32) -> Result<Vec<u8>> {
        let mut source = self.source.lock().unwrap_or_else(PoisonError::into_inner);
        let header = read_at(
            &mut **source,
            entry.offset.into(),
            LOCAL_HEADER + name.len(),
        )?;
        // 一覧と個別の見出しで名前や方式が違うと、読む道具ごとに別の内容に見える。
        if !header.starts_with(b"PK\x03\x04")
            || u16_at(&header, 6) & ENCRYPTED != 0
            || (u16_at(&header, 8) == 8) != entry.deflated
            || usize::from(u16_at(&header, 26)) != name.len()
            || &header[LOCAL_HEADER..] != name.as_bytes()
        {
            return invalid(&format!("ZIP の見出しが一覧と一致しない: {name}"));
        }
        let start = u64::from(entry.offset)
            + (LOCAL_HEADER + name.len()) as u64
            + u64::from(u16_at(&header, 28));
        if start + u64::from(entry.compressed) > self.directory.into() {
            return invalid(&format!("ZIP の範囲外: {name}"));
        }
        read_at(&mut **source, start, len as usize)
    }
}

fn parse_directory(data: &[u8], count: u16, directory: u32) -> Result<BTreeMap<String, Entry>> {
    let mut entries = BTreeMap::new();
    let mut ranges = Vec::new();
    let mut total = 0u64;
    let mut rest = data;
    for _ in 0..count {
        if rest.len() < CENTRAL_HEADER || !rest.starts_with(b"PK\x01\x02") {
            return invalid("ZIP の一覧");
        }
        let [name_len, extra, comment] = [28, 30, 32].map(|at| usize::from(u16_at(rest, at)));
        let len = CENTRAL_HEADER + name_len + extra + comment;
        if rest.len() < len {
            return invalid("ZIP の一覧");
        }
        if name_len > MAX_NAME {
            return Err(EpubError::TooLarge("ファイル名の長さ"));
        }
        let name = std::str::from_utf8(&rest[CENTRAL_HEADER..CENTRAL_HEADER + name_len])
            .map_err(|_| EpubError::Invalid("ファイル名が UTF-8 ではない".into()))?;
        let (flags, method) = (u16_at(rest, 8), u16_at(rest, 10));
        let [crc, compressed, size] = [16, 20, 24].map(|at| u32_at(rest, at));
        let offset = u32_at(rest, 42);
        if flags & ENCRYPTED != 0 {
            return Err(EpubError::Encrypted(name.into()));
        }
        if [compressed, size, offset].contains(&u32::MAX) {
            return Err(EpubError::Unsupported("ZIP64".into()));
        }
        if !matches!(method, 0 | 8) {
            return Err(EpubError::Unsupported(format!("ZIP の圧縮方式 {method}")));
        }
        if method == 0 && compressed != size {
            return invalid(&format!("無圧縮のサイズが一致しない: {name}"));
        }
        let folder = name.ends_with('/');
        if !path::is_safe(name.strip_suffix('/').unwrap_or(name)) || (folder && size != 0) {
            return invalid(&format!("使えないファイル名: {name:?}"));
        }
        total += u64::from(size);
        if total > MAX_TOTAL {
            return Err(EpubError::TooLarge("展開後の合計"));
        }
        ranges.push((
            u64::from(offset),
            u64::from(offset) + (LOCAL_HEADER + name_len) as u64 + u64::from(compressed),
        ));
        let entry = Entry {
            offset,
            compressed,
            size,
            crc,
            deflated: method == 8,
        };
        if entries.insert(name.to_owned(), entry).is_some() {
            return invalid(&format!("ファイル名の重複: {name}"));
        }
        rest = &rest[len..];
    }
    if !rest.is_empty() {
        return invalid("ZIP の一覧に余分な内容がある");
    }
    // 同じ圧縮データを何度も参照させ、小さなファイルを巨大に見せる ZIP を防ぐ。
    ranges.sort_unstable();
    let ends = ranges.iter().skip(1).map(|r| r.0).chain([directory.into()]);
    if ranges.iter().zip(ends).any(|(range, end)| range.1 > end) {
        return invalid("ZIP の中身が重なっている");
    }
    entries.retain(|name, _| !name.ends_with('/'));
    Ok(entries)
}

const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = (value >> 1) ^ (0xedb8_8320 * (value & 1));
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
};

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |crc, byte| {
        (crc >> 8) ^ CRC_TABLE[((crc ^ u32::from(*byte)) & 255) as usize]
    })
}

#[test]
fn crc_matches_the_standard_check_value() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
}
