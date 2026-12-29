//! 画像の寸法。展開した画素は扱わず、先頭の情報だけを読む。

/// 幅と高さ。対応しない形式や、途中で切れて分からない場合は `None`。
pub(super) fn size(data: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| {
        Some(u32::from(u16::from_be_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le16 = |at: usize| {
        Some(u32::from(u16::from_le_bytes(
            data.get(at..at + 2)?.try_into().ok()?,
        )))
    };
    let le24 = |at: usize| Some(le16(at)? | u32::from(*data.get(at + 2)?) << 16);
    let size = if data.starts_with(b"\x89PNG\r\n\x1a\n") && data.get(12..16)? == b"IHDR" {
        (be16(16)? << 16 | be16(18)?, be16(20)? << 16 | be16(22)?)
    } else if data.starts_with(b"GIF8") {
        (le16(6)?, le16(8)?)
    } else if data.starts_with(b"RIFF") && data.get(8..12)? == b"WEBP" {
        match data.get(12..16)? {
            b"VP8 " => (le16(26)? & 0x3fff, le16(28)? & 0x3fff),
            b"VP8L" => {
                let bits = le16(21)? | le16(23)? << 16;
                ((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1)
            }
            b"VP8X" => (le24(24)? + 1, le24(27)? + 1),
            _ => return None,
        }
    } else if data.starts_with(b"\xff\xd8") {
        let mut at = 2;
        loop {
            if *data.get(at)? != 0xff {
                return None;
            }
            match *data.get(at + 1)? {
                // 0xff の連続は詰め物。
                0xff => at += 1,
                0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                    break (be16(at + 7)?, be16(at + 5)?)
                }
                0xd9 | 0xda => return None,
                _ => at += 2 + be16(at + 2)? as usize,
            }
        }
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

#[cfg(test)]
mod tests {
    use super::size;

    #[test]
    fn sizes_are_read_from_headers() {
        let jpeg = [
            &b"\xff\xd8\xff\xe1\x00\x06abcd\xff\xff\xc2\x00\x0b\x08"[..],
            &[0, 90, 1, 44, 1, 1, 0x11, 0],
        ]
        .concat();
        let webp =
            |kind: &[u8], body: &[u8]| [&b"RIFF\0\0\0\0WEBP"[..], kind, &[0; 4], body].concat();
        let lossless = (299u32 | 89 << 14).to_le_bytes();
        for data in [
            [
                &b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..],
                &[0, 0, 1, 44, 0, 0, 0, 90],
            ]
            .concat(),
            [&b"GIF89a"[..], &[44, 1, 90, 0]].concat(),
            jpeg,
            webp(b"VP8 ", &[0, 0, 0, 0x9d, 1, 0x2a, 44, 1, 90, 0]),
            webp(b"VP8L", &[&[0x2f][..], &lossless].concat()),
            webp(b"VP8X", &[0, 0, 0, 0, 43, 1, 0, 89, 0, 0]),
        ] {
            assert_eq!(size(&data), Some((300, 90)));
            // どこで切れても、範囲外を読まない。
            for len in 0..data.len() {
                let _ = size(&data[..len]);
            }
        }
        assert_eq!(size(b"<svg/>"), None);
        assert_eq!(size(b"\xff\xd8\xff\xe1\x00\x00"), None);
    }
}
