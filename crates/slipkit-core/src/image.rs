//! Image headers: base64 decoding and PNG/JPEG dimension probes.
//!
//! Layout and validation read an image's size from its header without decoding
//! pixels. Every read is bounds-checked, so any byte string probes to `None`
//! instead of panicking. EXIF orientation is ignored.

use alloc::vec::Vec;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

/// The eight bytes every PNG file starts with.
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1A, b'\n'];

/// The largest dimension a probe reports.
const MAX_DIMENSION: u32 = i32::MAX as u32;

/// Decodes standard padded base64.
///
/// Whitespace and a `data:` prefix are rejected, matching the rules
/// [`Image::data`](crate::model::Image::data) documents.
pub(crate) fn decode(data: &str) -> Option<Vec<u8>> {
    STANDARD.decode(data).ok()
}

/// Returns the pixel size of a PNG or JPEG image, or `None` for any other
/// bytes or a malformed header.
pub(crate) fn probe(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.starts_with(&PNG_SIGNATURE) {
        png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        jpeg(bytes)
    } else {
        None
    }
}

/// Reads width and height from the IHDR chunk, which must come first.
fn png(bytes: &[u8]) -> Option<(u32, u32)> {
    let length = u32::from_be_bytes(bytes.get(8..12)?.try_into().ok()?);
    let kind = bytes.get(12..16)?;
    if length != 13 || kind != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
    let height = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
    valid(width).then_some(())?;
    valid(height).then_some(())?;
    Some((width, height))
}

/// Returns true for a nonzero dimension no larger than `i32::MAX`.
fn valid(value: u32) -> bool {
    value != 0 && value <= MAX_DIMENSION
}

/// Walks the JPEG marker segments up to the first frame header.
fn jpeg(bytes: &[u8]) -> Option<(u32, u32)> {
    let mut offset = 2;
    loop {
        if bytes.get(offset).copied() != Some(0xFF) {
            return None;
        }
        while bytes.get(offset).copied() == Some(0xFF) {
            offset = offset.checked_add(1)?;
        }
        let marker = *bytes.get(offset)?;
        let marker_at = offset;
        offset = offset.checked_add(1)?;
        match marker {
            0xDA | 0xD9 => return None,
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes([
            *bytes.get(offset)?,
            *bytes.get(offset.checked_add(1)?)?,
        ]));
        if length < 2 {
            return None;
        }
        if is_sof(marker) {
            if length < 7 {
                return None;
            }
            let height = u16::from_be_bytes([
                *bytes.get(marker_at.checked_add(4)?)?,
                *bytes.get(marker_at.checked_add(5)?)?,
            ]);
            let width = u16::from_be_bytes([
                *bytes.get(marker_at.checked_add(6)?)?,
                *bytes.get(marker_at.checked_add(7)?)?,
            ]);
            let width = u32::from(width);
            let height = u32::from(height);
            valid(width).then_some(())?;
            valid(height).then_some(())?;
            return Some((width, height));
        }
        offset = marker_at.checked_add(1)?.checked_add(length)?;
    }
}

/// Returns true for a start-of-frame marker. `C4` is a Huffman table, `C8` is
/// reserved and `CC` is arithmetic coding, so none of them is a frame.
fn is_sof(marker: u8) -> bool {
    matches!(
        marker,
        0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use proptest::prelude::Strategy;
    use proptest::proptest;

    const LOGO: &str = "iVBORw0KGgoAAAANSUhEUgAAAGQAAAAyCAAAAACPXiFiAAAAoElEQVR42mNgYGJl5+LhFxIRl5SRU1RR09TWMzA2s7C2dXBy9fDy9Q8KDY+KiU9MSc/MySssLqusrmtobu3o7p0waer0WXPnL1qyfNWa9Ru3bNu5Z9/Bw8dOnD534fLVG7fuPnj09PmrN+8/ffn+889/hlFLRi0ZtWTUklFLRi0ZtWTUklFLRi0ZtWTUklFLRi0ZtWTUklFLRi0ZtWTUklFLRi0ZtYQ0SwBTq7FkZq8o7wAAAABJRU5ErkJggg==";

    #[test]
    fn png_dimensions_come_from_the_ihdr() {
        let bytes = decode(LOGO).unwrap();
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn jpeg_dimensions_come_from_the_sof_marker() {
        // SOI, APP0, APP1 (EXIF orientation is ignored), SOF0 100x50, EOI.
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0,
            0, 0xFF, 0xE1, 0x00, 0x08, b'E', b'x', b'i', b'f', 0, 0, 0xFF, 0xC0, 0x00, 0x11, 8,
            0x00, 0x32, 0x00, 0x64, 3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1, 0xFF, 0xD9,
        ];
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn progressive_sof2_reports_its_frame() {
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xC2, 0x00, 0x0B, 8, 0x00, 0x32, 0x00, 0x64, 1, 1, 0x11, 0, 0xFF,
            0xD9,
        ];
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn cmyk_with_an_adobe_marker_reports_its_frame() {
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xEE, 0x00, 0x0E, b'A', b'd', b'o', b'b', b'e', 0, 0x64, 0, 0, 0, 0,
            0, 0xFF, 0xC0, 0x00, 0x14, 8, 0x00, 0x32, 0x00, 0x64, 4, 1, 0x22, 0, 2, 0x11, 1, 3,
            0x11, 1, 4, 0x11, 1, 0xFF, 0xD9,
        ];
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn table_segments_are_not_frames() {
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xC4, 0x00, 0x06, 0, 0, 0, 0, 0xFF, 0xC8, 0x00, 0x06, 0, 0, 0, 0,
            0xFF, 0xCC, 0x00, 0x06, 0, 0, 0, 0, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x32, 0x00, 0x64,
            1, 1, 0x11, 0, 0xFF, 0xD9,
        ];
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn fill_bytes_and_standalone_markers_are_skipped() {
        let bytes = [
            0xFF, 0xD8, 0xFF, 0xFF, 0xFF, 0xD0, 0xFF, 0x01, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x32,
            0x00, 0x64, 1, 1, 0x11, 0, 0xFF, 0xD9,
        ];
        assert_eq!(probe(&bytes), Some((100, 50)));
    }

    #[test]
    fn zero_dimensions_and_wrong_chunks_are_rejected() {
        let mut png_zero = decode(LOGO).unwrap();
        png_zero[16..20].copy_from_slice(&0u32.to_be_bytes());
        assert_eq!(probe(&png_zero), None);

        let mut png_wide = decode(LOGO).unwrap();
        png_wide[16..20].copy_from_slice(&(i32::MAX as u32 + 1).to_be_bytes());
        assert_eq!(probe(&png_wide), None);

        let mut png_chunk = decode(LOGO).unwrap();
        png_chunk[12..16].copy_from_slice(b"IDAT");
        assert_eq!(probe(&png_chunk), None);

        let jpeg_zero = [
            0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x0B, 8, 0x00, 0x00, 0x00, 0x64, 1, 1, 0x11, 0, 0xFF,
            0xD9,
        ];
        assert_eq!(probe(&jpeg_zero), None);
    }

    #[test]
    fn malformed_and_unknown_data_return_none() {
        assert_eq!(probe(b""), None);
        assert_eq!(probe(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(probe(&[0xFF, 0xD8, 0xFF, 0xC0, 0x00]), None);
        assert_eq!(probe(&[0xFF, 0xD8, 0xFF, 0xD9]), None);
        assert_eq!(probe(&[0xFF, 0xD8, 0x00, 0x00]), None);
        assert_eq!(decode("not base64!"), None);
        assert_eq!(decode("AA=="), Some(vec![0]));
    }

    #[test]
    fn random_bytes_never_panic() {
        let bytes = || proptest::collection::vec(0u8..=255, 0..256);
        let prefixed = |prefix: &[u8]| {
            let prefix = prefix.to_vec();
            bytes().prop_map(move |suffix| [prefix.as_slice(), suffix.as_slice()].concat())
        };
        let png_prefix = [PNG_SIGNATURE.as_slice(), &[0u8, 0, 0, 13], &b"IHDR"[..]].concat();
        let strategy =
            proptest::prop_oneof![bytes(), prefixed(&[0xFF, 0xD8]), prefixed(&png_prefix),];
        proptest!(|(bytes in strategy)| {
            let _ = probe(&bytes);
        });
    }
}
