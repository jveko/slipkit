//! Epson ESC/POS, also spoken by most third-party thermal printers.
//!
//! Command reference: Epson "ESC/POS Command Reference for TM Printers".

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Bitmap, Op};
use crate::Error;
use crate::codepage;
use crate::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use crate::profile::Profile;

pub(crate) const ESC: u8 = 0x1B;
pub(crate) const GS: u8 = 0x1D;
pub(crate) const LF: u8 = 0x0A;

/// QR function codes inside `GS ( k` with cn = 49.
pub(crate) mod qr {
    pub const CN: u8 = 49;
    pub const MODEL: u8 = 65;
    pub const MODULE: u8 = 67;
    pub const ECC: u8 = 69;
    pub const STORE: u8 = 80;
    pub const PRINT: u8 = 81;
    pub const MODEL_2: u8 = 50;
    pub const STORE_SYMBOL: u8 = 48;
}

pub(crate) fn ecc_byte(ecc: Ecc) -> u8 {
    match ecc {
        Ecc::L => 48,
        Ecc::M => 49,
        Ecc::Q => 50,
        Ecc::H => 51,
    }
}

/// `GS k m` function B symbology codes.
pub(crate) fn barcode_code(kind: BarcodeKind) -> u8 {
    match kind {
        BarcodeKind::Upca => 65,
        BarcodeKind::Ean13 => 67,
        BarcodeKind::Ean8 => 68,
        BarcodeKind::Code39 => 69,
        BarcodeKind::Itf => 70,
        BarcodeKind::Code128 => 73,
    }
}

pub(crate) fn hri_byte(hri: Hri) -> u8 {
    match hri {
        Hri::None => 0,
        Hri::Above => 1,
        Hri::Below => 2,
        Hri::Both => 3,
    }
}

/// Code 128 data starts with a code set selector; a literal `{` is doubled.
pub(crate) const CODE128_SET_B: &[u8] = b"{B";

/// Serializes operations to ESC/POS bytes for `profile`.
///
/// Fails when an operation needs a feature the profile lacks (lowering never
/// asks for those) or text has no mapping in the selected code page.
pub fn encode(ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut code_page = 0;
    for op in ops {
        match op {
            Op::Init => {
                out.extend([ESC, b'@']);
                code_page = 0;
            }
            Op::Bold(on) => out.extend([ESC, b'E', u8::from(*on)]),
            Op::Underline(on) => out.extend([ESC, b'-', u8::from(*on)]),
            Op::Invert(on) => out.extend([GS, b'B', u8::from(*on)]),
            Op::Size { width, height } => {
                let range = 1..=8;
                if !range.contains(width) || !range.contains(height) {
                    return Err(unsupported(format!("character size {width}×{height}")));
                }
                out.extend([GS, b'!', ((width - 1) << 4) | (height - 1)]);
            }
            Op::Font(font) => out.extend([ESC, b'M', u8::from(*font == Font::B)]),
            Op::Align(align) => out.extend([ESC, b'a', align_byte(*align)]),
            Op::LineSpacing(dots) => out.extend([ESC, b'3', *dots]),
            Op::LineSpacingDefault => out.extend([ESC, b'2']),
            Op::CodePage(slot) => {
                out.extend([ESC, b't', *slot]);
                code_page = *slot;
            }
            Op::Text(text) => {
                let bytes = codepage::encode(profile, code_page, text).ok_or_else(|| {
                    unsupported(format!(
                        "text {text:?} in code page slot {code_page} of {}",
                        profile.id
                    ))
                })?;
                out.extend(bytes);
            }
            Op::LineFeed => out.push(LF),
            Op::FeedLines(lines) => out.extend([ESC, b'd', *lines]),
            Op::FeedDots(dots) => out.extend([ESC, b'J', *dots]),
            Op::Raster(bitmap) => raster(&mut out, bitmap, profile)?,
            Op::Qr { data, module, ecc } => qr_code(&mut out, data, *module, *ecc, profile)?,
            Op::Barcode {
                kind,
                data,
                height,
                hri,
            } => barcode(&mut out, *kind, data, *height, *hri, profile)?,
            Op::Cut(mode) => {
                let (supported, code) = match mode {
                    CutMode::Full => (profile.caps.cut_full, 0),
                    CutMode::Partial => (profile.caps.cut_partial, 1),
                };
                if !supported {
                    return Err(unsupported(format!("{mode:?} cut on {}", profile.id)));
                }
                out.extend([GS, b'V', code]);
            }
            Op::Drawer { pin, on_ms, off_ms } => {
                if !profile.caps.pulse_standard {
                    return Err(unsupported(format!("cash drawer on {}", profile.id)));
                }
                let connector = match pin {
                    2 => 0,
                    5 => 1,
                    _ => return Err(unsupported(format!("drawer pin {pin}"))),
                };
                out.extend([
                    ESC,
                    b'p',
                    connector,
                    pulse_units(*on_ms)?,
                    pulse_units(*off_ms)?,
                ]);
            }
            Op::Unknown(bytes) => out.extend(bytes),
        }
    }
    Ok(out)
}

pub(crate) fn align_byte(align: TextAlign) -> u8 {
    match align {
        TextAlign::Left => 0,
        TextAlign::Center => 1,
        TextAlign::Right => 2,
    }
}

/// `ESC p` timing is in 2 ms units.
fn pulse_units(ms: u16) -> Result<u8, Error> {
    u8::try_from(ms / 2)
        .ok()
        .filter(|_| ms.is_multiple_of(2))
        .ok_or_else(|| {
            unsupported(format!(
                "drawer pulse of {ms} ms (must be even, at most 510)"
            ))
        })
}

fn raster(out: &mut Vec<u8>, bitmap: &Bitmap, profile: &Profile) -> Result<(), Error> {
    if !profile.caps.bit_image_raster {
        return Err(unsupported(format!("raster images on {}", profile.id)));
    }
    let [width_low, width_high] = (bitmap.width() / 8).to_le_bytes();
    let [height_low, height_high] = bitmap.height().to_le_bytes();
    out.extend([
        GS,
        b'v',
        b'0',
        0,
        width_low,
        width_high,
        height_low,
        height_high,
    ]);
    out.extend(bitmap.data());
    Ok(())
}

fn qr_code(
    out: &mut Vec<u8>,
    data: &str,
    module: u8,
    ecc: Ecc,
    profile: &Profile,
) -> Result<(), Error> {
    if !profile.caps.qr {
        return Err(unsupported(format!("native QR codes on {}", profile.id)));
    }
    let payload = data.as_bytes();
    let stored = u16::try_from(payload.len() + 3)
        .map_err(|_| unsupported(format!("QR payload of {} bytes", payload.len())))?;
    let [stored_low, stored_high] = stored.to_le_bytes();

    out.extend([GS, b'(', b'k', 4, 0, qr::CN, qr::MODEL, qr::MODEL_2, 0]);
    out.extend([GS, b'(', b'k', 3, 0, qr::CN, qr::MODULE, module]);
    out.extend([GS, b'(', b'k', 3, 0, qr::CN, qr::ECC, ecc_byte(ecc)]);
    out.extend([
        GS,
        b'(',
        b'k',
        stored_low,
        stored_high,
        qr::CN,
        qr::STORE,
        qr::STORE_SYMBOL,
    ]);
    out.extend(payload);
    out.extend([GS, b'(', b'k', 3, 0, qr::CN, qr::PRINT, qr::STORE_SYMBOL]);
    Ok(())
}

fn barcode(
    out: &mut Vec<u8>,
    kind: BarcodeKind,
    data: &str,
    height: u8,
    hri: Hri,
    profile: &Profile,
) -> Result<(), Error> {
    if !profile.caps.barcode_b {
        return Err(unsupported(format!("native barcodes on {}", profile.id)));
    }
    if !data.is_ascii() {
        return Err(unsupported(format!("non-ASCII barcode data {data:?}")));
    }
    let mut payload = Vec::with_capacity(data.len() + 2);
    if kind == BarcodeKind::Code128 {
        payload.extend(CODE128_SET_B);
        for byte in data.bytes() {
            payload.push(byte);
            if byte == b'{' {
                payload.push(b'{');
            }
        }
    } else {
        payload.extend(data.bytes());
    }
    let length = u8::try_from(payload.len())
        .map_err(|_| unsupported(format!("barcode data of {} bytes", data.len())))?;

    out.extend([GS, b'h', height]);
    out.extend([GS, b'H', hri_byte(hri)]);
    out.extend([GS, b'k', barcode_code(kind), length]);
    out.extend(payload);
    Ok(())
}

fn unsupported(what: String) -> Error {
    Error::Unsupported(what)
}

/// Reconstructs operations from ESC/POS bytes.
///
/// Commands it does not understand become [`Op::Unknown`] holding the whole
/// command when its length is known, otherwise just the prefix bytes, so the
/// emulator can show them without losing its place.
pub fn decode(bytes: &[u8], profile: &Profile) -> Vec<Op> {
    Decoder::new(bytes, profile).run()
}

struct Decoder<'a> {
    bytes: &'a [u8],
    at: usize,
    profile: &'a Profile,
    ops: Vec<Op>,
    code_page: u8,
    qr_module: u8,
    qr_ecc: Ecc,
    qr_data: Option<String>,
    barcode_height: u8,
    barcode_hri: Hri,
}

/// ESC commands slipkit does not model, with their parameter byte counts.
const ESC_SKIP: &[(u8, usize)] = &[
    (b'!', 1),  // print mode
    (b'$', 2),  // absolute position
    (b'\\', 2), // relative position
    (b'G', 1),  // double strike
    (b'R', 1),  // international character set
    (b'V', 1),  // 90° rotation
    (b'{', 1),  // upside down
    (b' ', 1),  // right-side character spacing
];

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8], profile: &'a Profile) -> Self {
        Self {
            bytes,
            at: 0,
            profile,
            ops: Vec::new(),
            code_page: 0,
            qr_module: 3,
            qr_ecc: Ecc::L,
            qr_data: None,
            barcode_height: 162,
            barcode_hri: Hri::None,
        }
    }

    fn run(mut self) -> Vec<Op> {
        while self.at < self.bytes.len() {
            let byte = self.bytes[self.at];
            match byte {
                ESC => self.esc(),
                GS => self.gs(),
                LF => {
                    self.at += 1;
                    self.ops.push(Op::LineFeed);
                }
                0x20.. if byte != 0x7F => self.text(),
                _ => self.unknown(1),
            }
        }
        self.ops
    }

    /// Consumes `count` bytes (or what is left) as an unknown command.
    fn unknown(&mut self, count: usize) {
        let end = (self.at + count).min(self.bytes.len());
        let bytes = self.bytes[self.at..end].to_vec();
        self.at = end;
        match self.ops.last_mut() {
            Some(Op::Unknown(previous)) => previous.extend(bytes),
            _ => self.ops.push(Op::Unknown(bytes)),
        }
    }

    fn text(&mut self) {
        let start = self.at;
        while self.at < self.bytes.len()
            && self.bytes[self.at] >= 0x20
            && self.bytes[self.at] != 0x7F
        {
            self.at += 1;
        }
        let text = codepage::decode(self.profile, self.code_page, &self.bytes[start..self.at]);
        match self.ops.last_mut() {
            Some(Op::Text(previous)) => previous.push_str(&text),
            _ => self.ops.push(Op::Text(text)),
        }
    }

    fn esc(&mut self) {
        let Some(&command) = self.bytes.get(self.at + 1) else {
            return self.unknown(1);
        };
        let one = |decoder: &Self| decoder.bytes.get(decoder.at + 2).copied();
        let op = match command {
            b'@' => Some((Op::Init, 2)),
            b'2' => Some((Op::LineSpacingDefault, 2)),
            b'3' => one(self).map(|n| (Op::LineSpacing(n), 3)),
            b'E' => one(self).map(|n| (Op::Bold(n & 1 == 1), 3)),
            b'-' => one(self).map(|n| (Op::Underline(n & 0x03 != 0), 3)),
            b'M' => one(self).and_then(|n| match n {
                0 | 48 => Some((Op::Font(Font::A), 3)),
                1 | 49 => Some((Op::Font(Font::B), 3)),
                _ => None,
            }),
            b'a' => one(self).and_then(|n| match n {
                0 | 48 => Some((Op::Align(TextAlign::Left), 3)),
                1 | 49 => Some((Op::Align(TextAlign::Center), 3)),
                2 | 50 => Some((Op::Align(TextAlign::Right), 3)),
                _ => None,
            }),
            b't' => one(self).map(|n| (Op::CodePage(n), 3)),
            b'd' => one(self).map(|n| (Op::FeedLines(n), 3)),
            b'J' => one(self).map(|n| (Op::FeedDots(n), 3)),
            b'p' => self.bytes.get(self.at + 2..self.at + 5).map(|p| {
                let op = Op::Drawer {
                    pin: if p[0] & 1 == 0 { 2 } else { 5 },
                    on_ms: u16::from(p[1]) * 2,
                    off_ms: u16::from(p[2]) * 2,
                };
                (op, 5)
            }),
            _ => None,
        };
        match op {
            Some((op, length)) => {
                if op == Op::Init {
                    self.reset();
                }
                if let Op::CodePage(slot) = op {
                    self.code_page = slot;
                }
                self.at += length;
                self.ops.push(op);
            }
            None => {
                let params = ESC_SKIP
                    .iter()
                    .find(|(code, _)| *code == command)
                    .map_or(0, |(_, params)| *params);
                self.unknown(2 + params);
            }
        }
    }

    fn reset(&mut self) {
        self.code_page = 0;
        self.qr_data = None;
        self.barcode_height = 162;
        self.barcode_hri = Hri::None;
    }

    fn gs(&mut self) {
        let Some(&command) = self.bytes.get(self.at + 1) else {
            return self.unknown(1);
        };
        let one = self.bytes.get(self.at + 2).copied();
        match (command, one) {
            (b'B', Some(n)) => self.push(Op::Invert(n & 1 == 1), 3),
            (b'!', Some(n)) => self.push(
                Op::Size {
                    width: (n >> 4) + 1,
                    height: (n & 0x0F) + 1,
                },
                3,
            ),
            (b'V', Some(0 | 48)) => self.push(Op::Cut(CutMode::Full), 3),
            (b'V', Some(1 | 49)) => self.push(Op::Cut(CutMode::Partial), 3),
            (b'V', Some(65)) if self.bytes.len() > self.at + 3 => {
                self.push(Op::Cut(CutMode::Full), 4)
            }
            (b'V', Some(66)) if self.bytes.len() > self.at + 3 => {
                self.push(Op::Cut(CutMode::Partial), 4)
            }
            (b'h', Some(n)) => {
                self.barcode_height = n;
                self.at += 3;
            }
            (b'H', Some(n)) => {
                self.barcode_hri = match n & 0x0F {
                    1 => Hri::Above,
                    2 => Hri::Below,
                    3 => Hri::Both,
                    _ => Hri::None,
                };
                self.at += 3;
            }
            (b'v', Some(b'0')) => self.raster(),
            (b'(', Some(_)) => self.function(),
            (b'k', Some(m)) => self.barcode(m),
            _ => self.unknown(2),
        }
    }

    fn push(&mut self, op: Op, length: usize) {
        self.at += length;
        self.ops.push(op);
    }

    fn raster(&mut self) {
        let Some(header) = self.bytes.get(self.at + 4..self.at + 8) else {
            return self.unknown(self.bytes.len() - self.at);
        };
        let width_bytes = u16::from_le_bytes([header[0], header[1]]);
        let height = u16::from_le_bytes([header[2], header[3]]);
        let size = usize::from(width_bytes) * usize::from(height);
        let start = self.at + 8;
        let bitmap = width_bytes.checked_mul(8).and_then(|width| {
            let data = self.bytes.get(start..start + size)?.to_vec();
            Bitmap::from_data(width, height, data)
        });
        match bitmap {
            Some(bitmap) => self.push(Op::Raster(bitmap), 8 + size),
            None => self.unknown(self.bytes.len() - self.at),
        }
    }

    /// `GS ( x pL pH ...`: length-prefixed functions. Only QR (`GS ( k`, cn 49)
    /// is modeled; the rest are kept whole as unknown.
    fn function(&mut self) {
        let Some(&[kind, low, high]) = self.bytes.get(self.at + 2..self.at + 5) else {
            return self.unknown(self.bytes.len() - self.at);
        };
        let length = usize::from(u16::from_le_bytes([low, high]));
        let total = 5 + length;
        let Some(params) = self.bytes.get(self.at + 5..self.at + total) else {
            return self.unknown(self.bytes.len() - self.at);
        };
        if kind != b'k' || params.len() < 2 || params[0] != qr::CN {
            return self.unknown(total);
        }
        let argument = params.get(2).copied();
        match (params[1], argument) {
            (qr::MODEL, _) => self.at += total,
            (qr::MODULE, Some(module)) => {
                self.qr_module = module;
                self.at += total;
            }
            (qr::ECC, Some(level)) => {
                self.qr_ecc = match level {
                    49 => Ecc::M,
                    50 => Ecc::Q,
                    51 => Ecc::H,
                    _ => Ecc::L,
                };
                self.at += total;
            }
            (qr::STORE, Some(qr::STORE_SYMBOL)) => {
                self.qr_data = Some(String::from_utf8_lossy(&params[3..]).into_owned());
                self.at += total;
            }
            (qr::PRINT, _) => match self.qr_data.take() {
                Some(data) => {
                    let op = Op::Qr {
                        data,
                        module: self.qr_module,
                        ecc: self.qr_ecc,
                    };
                    self.push(op, total);
                }
                None => self.unknown(total),
            },
            _ => self.unknown(total),
        }
    }

    fn barcode(&mut self, symbology: u8) {
        let kind = match symbology {
            65 => BarcodeKind::Upca,
            67 => BarcodeKind::Ean13,
            68 => BarcodeKind::Ean8,
            69 => BarcodeKind::Code39,
            70 => BarcodeKind::Itf,
            73 => BarcodeKind::Code128,
            0..=6 => {
                // Function A: data ends with NUL.
                let end = self.bytes[self.at..]
                    .iter()
                    .skip(3)
                    .position(|&byte| byte == 0)
                    .map_or(self.bytes.len() - self.at, |nul| nul + 4);
                return self.unknown(end);
            }
            _ => return self.unknown(3),
        };
        let Some(&length) = self.bytes.get(self.at + 3) else {
            return self.unknown(self.bytes.len() - self.at);
        };
        let start = self.at + 4;
        let Some(payload) = self.bytes.get(start..start + usize::from(length)) else {
            return self.unknown(self.bytes.len() - self.at);
        };
        let mut data = String::new();
        let mut bytes = payload;
        if kind == BarcodeKind::Code128 {
            bytes = bytes.strip_prefix(CODE128_SET_B).unwrap_or(bytes);
            let mut iter = bytes.iter().copied().peekable();
            while let Some(byte) = iter.next() {
                if byte == b'{' && iter.peek() == Some(&b'{') {
                    iter.next();
                }
                data.push(char::from(byte));
            }
        } else {
            data.extend(bytes.iter().copied().map(char::from));
        }
        let op = Op::Barcode {
            kind,
            data,
            height: self.barcode_height,
            hri: self.barcode_hri,
        };
        self.push(op, 4 + usize::from(length));
    }
}

#[cfg(all(test, feature = "builtin-profiles"))]
mod tests {
    use super::*;
    use crate::profile;
    use alloc::vec;

    fn tm_t88v() -> Profile {
        profile::by_id("TM-T88V").unwrap()
    }

    fn bytes(ops: &[Op]) -> Vec<u8> {
        encode(ops, &tm_t88v()).unwrap()
    }

    #[test]
    fn text_style_commands() {
        assert_eq!(bytes(&[Op::Init]), [0x1B, 0x40]);
        assert_eq!(bytes(&[Op::Bold(true)]), [0x1B, 0x45, 1]);
        assert_eq!(bytes(&[Op::Underline(false)]), [0x1B, 0x2D, 0]);
        assert_eq!(bytes(&[Op::Invert(true)]), [0x1D, 0x42, 1]);
        assert_eq!(
            bytes(&[Op::Size {
                width: 2,
                height: 3
            }]),
            [0x1D, 0x21, 0x12]
        );
        assert_eq!(bytes(&[Op::Font(Font::B)]), [0x1B, 0x4D, 1]);
        assert_eq!(bytes(&[Op::Align(TextAlign::Right)]), [0x1B, 0x61, 2]);
    }

    /// One sample per operation. The match stops compiling when `Op` gains a
    /// variant, and indexing fails until it has a sample here; give it a
    /// strategy in the round-trip property in `tests/escpos.rs` too.
    #[test]
    fn every_operation_round_trips() {
        let samples = vec![
            Op::Init,
            Op::Bold(true),
            Op::Underline(true),
            Op::Invert(true),
            Op::Size {
                width: 2,
                height: 2,
            },
            Op::Font(Font::B),
            Op::Align(TextAlign::Center),
            Op::LineSpacing(48),
            Op::LineSpacingDefault,
            Op::CodePage(16),
            Op::Text("café".into()),
            Op::LineFeed,
            Op::FeedLines(2),
            Op::FeedDots(30),
            Op::Raster(Bitmap::from_data(8, 1, vec![0xA5]).unwrap()),
            Op::Qr {
                data: "x".into(),
                module: 4,
                ecc: Ecc::H,
            },
            Op::Barcode {
                kind: BarcodeKind::Ean8,
                data: "1234567".into(),
                height: 60,
                hri: Hri::Below,
            },
            Op::Cut(CutMode::Full),
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500,
            },
        ];
        let mut seen = [false; 19];
        for op in &samples {
            let index = match op {
                Op::Init => 0,
                Op::Bold(_) => 1,
                Op::Underline(_) => 2,
                Op::Invert(_) => 3,
                Op::Size { .. } => 4,
                Op::Font(_) => 5,
                Op::Align(_) => 6,
                Op::LineSpacing(_) => 7,
                Op::LineSpacingDefault => 8,
                Op::CodePage(_) => 9,
                Op::Text(_) => 10,
                Op::LineFeed => 11,
                Op::FeedLines(_) => 12,
                Op::FeedDots(_) => 13,
                Op::Raster(_) => 14,
                Op::Qr { .. } => 15,
                Op::Barcode { .. } => 16,
                Op::Cut(_) => 17,
                Op::Drawer { .. } => 18,
                // Raw bytes may parse as known commands, so there is no inverse.
                Op::Unknown(_) => unreachable!("unknown bytes do not round-trip"),
            };
            seen[index] = true;
        }
        assert!(
            seen.iter().all(|seen| *seen),
            "every operation has a sample"
        );
        let printer = tm_t88v();
        assert_eq!(
            decode(&encode(&samples, &printer).unwrap(), &printer),
            samples
        );
    }

    #[test]
    fn line_spacing_commands() {
        assert_eq!(bytes(&[Op::LineSpacing(48)]), [0x1B, 0x33, 48]);
        assert_eq!(bytes(&[Op::LineSpacingDefault]), [0x1B, 0x32]);
    }

    #[test]
    fn text_follows_the_selected_code_page() {
        let ops = [
            Op::Text("é".into()),
            Op::CodePage(16),
            Op::Text("é".into()),
            Op::LineFeed,
        ];
        assert_eq!(bytes(&ops), [0x82, 0x1B, 0x74, 16, 0xE9, 0x0A]);
    }

    #[test]
    fn unmappable_text_is_an_error() {
        let result = encode(&[Op::Text("漢".into())], &tm_t88v());
        assert!(matches!(result, Err(Error::Unsupported(_))));
    }

    #[test]
    fn qr_code_sequence() {
        let ops = [Op::Qr {
            data: "AB".into(),
            module: 6,
            ecc: Ecc::M,
        }];
        let expected = vec![
            0x1D, 0x28, 0x6B, 4, 0, 49, 65, 50, 0, // model 2
            0x1D, 0x28, 0x6B, 3, 0, 49, 67, 6, // module size
            0x1D, 0x28, 0x6B, 3, 0, 49, 69, 49, // ecc M
            0x1D, 0x28, 0x6B, 5, 0, 49, 80, 48, b'A', b'B', // store
            0x1D, 0x28, 0x6B, 3, 0, 49, 81, 48, // print
        ];
        assert_eq!(bytes(&ops), expected);
    }

    #[test]
    fn code128_selects_set_b_and_escapes_braces() {
        let ops = [Op::Barcode {
            kind: BarcodeKind::Code128,
            data: "A{1".into(),
            height: 80,
            hri: Hri::Below,
        }];
        let expected = [
            0x1D, 0x68, 80, 0x1D, 0x48, 2, 0x1D, 0x6B, 73, 6, b'{', b'B', b'A', b'{', b'{', b'1',
        ];
        assert_eq!(bytes(&ops), expected);
    }

    #[test]
    fn raster_header_has_byte_width_and_height() {
        let bitmap = Bitmap::from_data(16, 1, vec![0xFF, 0x01]).unwrap();
        assert_eq!(
            bytes(&[Op::Raster(bitmap)]),
            [0x1D, 0x76, 0x30, 0, 2, 0, 1, 0, 0xFF, 0x01]
        );
    }

    #[test]
    fn paper_and_drawer_control() {
        assert_eq!(
            bytes(&[Op::LineFeed, Op::FeedLines(3), Op::FeedDots(30)]),
            [0x0A, 0x1B, 0x64, 3, 0x1B, 0x4A, 30]
        );
        assert_eq!(bytes(&[Op::Cut(CutMode::Partial)]), [0x1D, 0x56, 1]);
        assert_eq!(
            bytes(&[Op::Drawer {
                pin: 5,
                on_ms: 100,
                off_ms: 500
            }]),
            [0x1B, 0x70, 1, 50, 250]
        );
    }

    #[test]
    fn capabilities_are_enforced() {
        let generic = profile::by_id("generic-80mm").unwrap();
        for op in [
            Op::Qr {
                data: "x".into(),
                module: 4,
                ecc: Ecc::L,
            },
            Op::Barcode {
                kind: BarcodeKind::Ean8,
                data: "1234567".into(),
                height: 50,
                hri: Hri::None,
            },
            Op::Cut(CutMode::Full),
        ] {
            assert!(
                matches!(
                    encode(core::slice::from_ref(&op), &generic),
                    Err(Error::Unsupported(_))
                ),
                "{op:?} should be refused"
            );
        }
    }
}
