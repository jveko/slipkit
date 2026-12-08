//! Helpers shared by the raster goldens and the cross-brand checks.
//!
//! Raster payloads are large, so snapshots keep their size, height and a short
//! SHA-256 instead of the dots themselves.

#![allow(dead_code)]

use core::fmt::Write;

use slipkit::Painter;
use slipkit_core::protocol::Bitmap;
use slipkit_core::protocol::Op;

pub mod advance;
pub mod docgen;
pub mod star_normalize;
pub mod star_walker;

/// The number of proptest cases to run.
///
/// Reads `SLIPKIT_PROP_CASES` when it is set and uses `default` otherwise. Use
/// the variable to raise the counts; a value below a test's coverage needs may
/// fail that test.
///
/// # Panics
///
/// Panics when `SLIPKIT_PROP_CASES` is not a positive integer.
pub fn cases(default: u32) -> u32 {
    std::env::var("SLIPKIT_PROP_CASES")
        .ok()
        .map_or(default, |value| parse_cases(&value))
}

/// Parses one `SLIPKIT_PROP_CASES` value.
///
/// # Panics
///
/// Panics when the value is not a positive integer.
fn parse_cases(value: &str) -> u32 {
    let count: u32 = value
        .parse()
        .unwrap_or_else(|_| panic!("SLIPKIT_PROP_CASES must be a positive integer, got {value:?}"));
    assert!(
        count > 0,
        "SLIPKIT_PROP_CASES must be a positive integer, got 0"
    );
    count
}

/// The Arabic subset checked in by `slipkit-render`.
pub fn naskh_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../slipkit-render/testdata/noto-naskh-arabic-subset.ttf"
    ))
    .expect("the Naskh subset is checked in")
}

/// The CJK subset checked in by `slipkit-render`.
pub fn cjk_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../slipkit-render/testdata/mplus1code-cjk-subset.otf"
    ))
    .expect("the CJK subset is checked in")
}

/// A painter with the checked-in Arabic and CJK subsets as fallback faces.
pub fn fallback_painter() -> Painter {
    let mut painter = Painter::with_font_data(naskh_data()).expect("the Naskh subset parses");
    painter
        .add_font_data(cjk_data())
        .expect("the CJK subset parses");
    painter
}

/// Draws a bitmap as text, one line per row, with `#` for black dots.
pub fn art(bitmap: &Bitmap) -> String {
    (0..bitmap.height())
        .map(|y| {
            (0..bitmap.width())
                .map(|x| if bitmap.get(x, y) { '#' } else { '.' })
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The [`art`] grid without leading and trailing all-white rows.
pub fn crop_rows(bitmap: &Bitmap) -> String {
    let grid = art(bitmap);
    let rows = grid.lines().collect::<Vec<_>>();
    let inked = |row: &&str| row.contains('#');
    match (rows.iter().position(inked), rows.iter().rposition(inked)) {
        (Some(first), Some(last)) => rows[first..=last].join("\n"),
        _ => String::new(),
    }
}

/// The raster bitmaps of an op list.
pub fn rasters(ops: &[Op]) -> Vec<&Bitmap> {
    ops.iter()
        .filter_map(|op| match op {
            Op::Raster(bitmap) => Some(bitmap),
            _ => None,
        })
        .collect()
}

/// The SHA-256 round constants.
const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// SHA-256 of `bytes` (FIPS 180-4).
pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut state = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let (blocks, tail) = bytes.as_chunks::<64>();
    for block in blocks {
        compress(&mut state, block);
    }

    let mut last = [0_u8; 128];
    last[..tail.len()].copy_from_slice(tail);
    last[tail.len()] = 0x80;
    let used = if tail.len() < 56 { 64 } else { 128 };
    last[used - 8..used].copy_from_slice(&((bytes.len() as u64) << 3).to_be_bytes());
    for block in last[..used].as_chunks::<64>().0 {
        compress(&mut state, block);
    }

    let mut digest = [0_u8; 32];
    for (word, chunk) in state.iter().zip(digest.as_chunks_mut::<4>().0) {
        *chunk = word.to_be_bytes();
    }
    digest
}

/// One four-round step of SHA-256 over a 64-byte block.
fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0_u32; 64];
    for (word, bytes) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    for i in 16..64 {
        let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
        let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }

    let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
    for i in 0..64 {
        let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
        let ch = (e & f) ^ (!e & g);
        let temp1 = h
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
        let maj = (a & b) ^ (a & c) ^ (b & c);
        let temp2 = s0.wrapping_add(maj);
        h = g;
        g = f;
        f = e;
        e = d.wrapping_add(temp1);
        d = c;
        c = b;
        b = a;
        a = temp1.wrapping_add(temp2);
    }

    for (slot, value) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
        *slot = slot.wrapping_add(value);
    }
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

/// The first 8 bytes of the SHA-256 of `bytes`, as 16 lowercase hex characters.
pub fn short_hash(bytes: &[u8]) -> String {
    hex(&sha256(bytes)[..8])
}

/// One line per op, with each raster reduced to its size and short hash.
pub fn ops_summary(ops: &[Op]) -> String {
    ops.iter()
        .map(|op| match op {
            Op::Raster(bitmap) => format!(
                "Raster {{ width: {}, height: {}, sha256: \"{}\" }}",
                bitmap.width(),
                bitmap.height(),
                short_hash(bitmap.data())
            ),
            other => format!("{other:?}"),
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Formats a hex dump with every raster payload replaced by one summary line.
///
/// The first line holds the SHA-256 of the whole stream. The dump is 16 bytes
/// per line, lowercase and space separated. Each raster payload is found in
/// order as `header(raster)` followed by its packed rows, and becomes
/// `<raster WxH, N bytes, sha256: short>`.
///
/// # Panics
///
/// Panics when a raster payload is not in the stream.
pub fn elided_hexdump_with_header(
    bytes: &[u8],
    rasters: &[&Bitmap],
    header: impl Fn(&Bitmap) -> Vec<u8>,
) -> String {
    let mut ranges = Vec::with_capacity(rasters.len());
    let mut search_from = 0;
    for (index, raster) in rasters.iter().enumerate() {
        let payload = raster.data();
        let header = header(raster);
        let found = bytes[search_from..]
            .windows(header.len() + payload.len())
            .position(|window| window.starts_with(&header) && window[header.len()..] == *payload);
        let Some(found) = found else {
            panic!(
                "raster {index} ({} bytes) is not in the stream",
                payload.len()
            );
        };
        let start = search_from + found + header.len();
        ranges.push((start, start + payload.len(), *raster));
        search_from = start + payload.len();
    }

    elided_hexdump_ranges(bytes, &ranges)
}

/// Formats a hex dump with each `(start, end, raster)` payload range replaced
/// by one summary line.
///
/// The first line holds the SHA-256 of the whole stream. The dump is 16 bytes
/// per line, lowercase and space separated.
fn elided_hexdump_ranges(bytes: &[u8], ranges: &[(usize, usize, &Bitmap)]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    let _ = writeln!(out, "sha256: {}", hex(&sha256(bytes)));

    let mut line = String::new();
    let mut line_bytes = 0;
    let mut position = 0;
    let mut next = 0;
    while position < bytes.len() {
        if let Some(&(start, end, raster)) = ranges.get(next)
            && position == start
        {
            if !line.is_empty() {
                let _ = writeln!(out, "{line}");
                line.clear();
                line_bytes = 0;
            }
            let _ = writeln!(
                out,
                "<raster {}x{}, {} bytes, sha256: {}>",
                raster.width(),
                raster.height(),
                raster.data().len(),
                short_hash(raster.data())
            );
            position = end;
            next += 1;
            continue;
        }
        if !line.is_empty() {
            line.push(' ');
        }
        let _ = write!(line, "{:02x}", bytes[position]);
        line_bytes += 1;
        position += 1;
        if line_bytes == 16 {
            let _ = writeln!(out, "{line}");
            line.clear();
            line_bytes = 0;
        }
    }
    if !line.is_empty() {
        let _ = writeln!(out, "{line}");
    }
    out
}

/// The payload offsets and decompressed bytes of every Star raster image.
///
/// A Star raster starts with `1B 1D 53` (a nine-byte header and the packed
/// rows) or `1B 1D 58` (a 13-byte header and a packed stream). The parser jumps
/// from header to header with the length fields, so it never looks for a
/// header inside a payload.
///
/// # Panics
///
/// Panics with `truncated` when a payload ends early and with `length` when a
/// decompressed payload is not `x * y` bytes.
fn star_ranges(bytes: &[u8]) -> Vec<(usize, usize, Vec<u8>)> {
    const RAW: [u8; 3] = [0x1B, 0x1D, b'S'];
    const COMPRESSED: [u8; 3] = [0x1B, 0x1D, b'X'];
    let mut ranges = Vec::new();
    let mut at = 0;
    while at + 3 <= bytes.len() {
        let header_len = if bytes[at..at + 3] == RAW {
            9
        } else if bytes[at..at + 3] == COMPRESSED {
            13
        } else {
            at += 1;
            continue;
        };
        let Some(header) = bytes.get(at..at + header_len) else {
            panic!("truncated raster header at {at}");
        };
        let width = usize::from(u16::from_le_bytes([header[4], header[5]]));
        let height = usize::from(u16::from_le_bytes([header[6], header[7]]));
        let expected = width * height;
        let start = at + header_len;
        let (payload, consumed) = if header_len == 9 {
            let Some(payload) = bytes.get(start..start + expected) else {
                panic!("truncated raster payload at {start}");
            };
            (payload.to_vec(), expected)
        } else {
            let k = u32::from_le_bytes([header[8], header[9], header[10], header[11]]) as usize;
            let Some(stream) = bytes.get(start..start + k) else {
                panic!("truncated raster payload at {start}");
            };
            let (payload, consumed) = star_decompress(stream, expected);
            assert_eq!(
                consumed, k,
                "decompressor consumed {consumed} bytes, header declares {k}"
            );
            (payload, consumed)
        };
        ranges.push((start, start + consumed, payload));
        at = start + consumed;
    }
    ranges
}

/// Decompresses one Star compressed raster payload of `expected` bytes.
///
/// Returns the bytes and the length of the stream it consumed. A repeat header
/// is `257 - run` and a literal header is `len - 1`.
///
/// # Panics
///
/// Panics with `truncated` when the stream ends inside a run and with `length`
/// when the runs do not decode to exactly `expected` bytes.
fn star_decompress(stream: &[u8], expected: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(expected);
    let mut at = 0;
    while out.len() < expected {
        let Some(&header) = stream.get(at) else {
            panic!("truncated raster payload at {at}");
        };
        at += 1;
        match header as i8 {
            0..=127 => {
                let count = usize::from(header) + 1;
                let Some(literals) = stream.get(at..at + count) else {
                    panic!("truncated raster payload at {at}");
                };
                if out.len() + count > expected {
                    panic!("raster payload length is not {expected} bytes");
                }
                out.extend_from_slice(literals);
                at += count;
            }
            -127..=-1 => {
                let count = (1 - i16::from(header as i8)) as usize;
                let Some(&byte) = stream.get(at) else {
                    panic!("truncated raster payload at {at}");
                };
                if out.len() + count > expected {
                    panic!("raster payload length is not {expected} bytes");
                }
                out.extend(std::iter::repeat_n(byte, count));
                at += 1;
            }
            -128 => {}
        }
    }
    (out, at)
}

/// The decompressed payload of every Star raster image in `bytes`.
///
/// Both `ESC GS S` and `ESC GS X` are read.
pub fn star_rasters(bytes: &[u8]) -> Vec<Vec<u8>> {
    star_ranges(bytes)
        .into_iter()
        .map(|(_, _, payload)| payload)
        .collect()
}

/// Formats a hex dump of a Star stream with every raster payload, raw or
/// compressed, replaced by one summary line.
///
/// # Panics
///
/// Panics when the payloads and `rasters` do not line up.
pub fn star_hexdump(bytes: &[u8], rasters: &[&Bitmap]) -> String {
    let ranges = star_ranges(bytes);
    assert_eq!(
        ranges.len(),
        rasters.len(),
        "expected {} rasters",
        rasters.len()
    );
    let ranges = ranges
        .iter()
        .zip(rasters)
        .map(|((start, end, payload), raster)| {
            assert_eq!(
                payload.as_slice(),
                raster.data(),
                "a raster payload does not match its bitmap"
            );
            (*start, *end, *raster)
        })
        .collect::<Vec<_>>();
    elided_hexdump_ranges(bytes, &ranges)
}

/// Formats a hex dump of an ESC/POS stream with every raster payload replaced
/// by one summary line.
///
/// This is [`elided_hexdump_with_header`] with the `GS v 0` raster header.
///
/// # Panics
///
/// Panics when a raster payload is not in the stream.
pub fn elided_hexdump(bytes: &[u8], rasters: &[&Bitmap]) -> String {
    elided_hexdump_with_header(bytes, rasters, |raster| {
        let [width_low, width_high] = (raster.width() / 8).to_le_bytes();
        let [height_low, height_high] = raster.height().to_le_bytes();
        vec![
            0x1d,
            0x76,
            0x30,
            0x00,
            width_low,
            width_high,
            height_low,
            height_high,
        ]
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_cases, sha256};

    #[test]
    fn cases_reads_a_positive_integer() {
        assert_eq!(parse_cases("7"), 7);
    }

    #[test]
    #[should_panic(expected = "SLIPKIT_PROP_CASES must be a positive integer")]
    fn cases_rejects_text() {
        parse_cases("many");
    }

    #[test]
    #[should_panic(expected = "SLIPKIT_PROP_CASES must be a positive integer")]
    fn cases_rejects_zero() {
        parse_cases("0");
    }

    fn hex(bytes: [u8; 32]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    #[test]
    fn sha256_matches_the_standard_vectors() {
        assert_eq!(
            hex(sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }
}
