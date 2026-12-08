//! Epson ESC/POS, also spoken by most third-party thermal printers.
//!
//! Command reference: Epson "ESC/POS Command Reference for TM Printers".

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::{Bitmap, Decoded, Op, UnknownSpan};
use crate::Error;
use crate::barcode::{Code128Set, code128_set};
use crate::codepage;
use crate::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use crate::profile::Profile;

pub(crate) const ESC: u8 = 0x1B;
pub(crate) const FS: u8 = 0x1C;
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

/// Code 128 data starts with a code set selector. A literal `{` is doubled.
pub(crate) const CODE128_SET_B: &[u8] = b"{B";

/// Code 128 set C data starts with this selector and then one byte per pair.
pub(crate) const CODE128_SET_C: &[u8] = b"{C";

/// Serializes operations to ESC/POS bytes for `profile`.
///
/// # Errors
///
/// Returns [`Error::Unsupported`] when an operation needs a capability the
/// profile does not report (raster image, QR code, barcode, cut, drawer
/// pulse or tear-bar feed), when an operation's value does not fit the command that encodes it
/// (character size, drawer pin, drawer pulse, or a QR or barcode payload too
/// long for the command's length field), when barcode data is not ASCII, when
/// a barcode module is outside 2 to 6, or when text cannot be printed in the
/// selected code page (the table that maps
/// bytes to characters on the printer): the slot has no known table, a
/// character has no mapping, the bytes decode back to different text, or the
/// text contains a control character such as a line break. Operations from
/// [`to_ops`](crate::to_ops) for the same profile never need a missing
/// capability.
pub fn encode(ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    let mut code_page = 0;
    for op in ops {
        match op {
            Op::Init => {
                out.extend([ESC, b'@']);
                code_page = 0;
            }
            Op::KanjiMode(on) => out.extend([FS, if *on { b'&' } else { b'.' }]),
            Op::InternationalCharacterSet(set) => out.extend([ESC, b'R', *set]),
            Op::MotionUnits {
                horizontal,
                vertical,
            } => out.extend([GS, b'P', *horizontal, *vertical]),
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
                module,
            } => barcode(&mut out, *kind, data, *height, *hri, *module, profile)?,
            Op::Cut(mode) => {
                let (supported, code, feed_code) = match mode {
                    CutMode::Full => (profile.caps.cut_full, 0, 65),
                    CutMode::Partial => (profile.caps.cut_partial, 1, 66),
                };
                if !supported {
                    return Err(unsupported(format!("{mode:?} cut on {}", profile.id)));
                }
                if profile.caps.cut_feeds_to_cutter {
                    out.extend([GS, b'V', feed_code, 0]);
                } else {
                    out.extend([GS, b'V', code]);
                }
            }
            Op::TearOff => {
                return Err(unsupported(format!("tear bar feed on {}", profile.id)));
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
    module: u8,
    profile: &Profile,
) -> Result<(), Error> {
    if !profile.caps.barcode_b {
        return Err(unsupported(format!("native barcodes on {}", profile.id)));
    }
    if !(2..=6).contains(&module) {
        return Err(unsupported(format!("barcode module {module}")));
    }
    if !data.is_ascii() {
        return Err(unsupported(format!("non-ASCII barcode data {data:?}")));
    }
    let mut payload = Vec::with_capacity(data.len() + 2);
    if kind == BarcodeKind::Code128 {
        match code128_set(data) {
            Code128Set::C => {
                payload.extend(CODE128_SET_C);
                for pair in data.as_bytes().as_chunks::<2>().0 {
                    payload.push((pair[0] - b'0') * 10 + (pair[1] - b'0'));
                }
            }
            Code128Set::B => {
                payload.extend(CODE128_SET_B);
                for byte in data.bytes() {
                    payload.push(byte);
                    if byte == b'{' {
                        payload.push(b'{');
                    }
                }
            }
        }
    } else {
        payload.extend(data.bytes());
    }
    let length = u8::try_from(payload.len())
        .map_err(|_| unsupported(format!("barcode data of {} bytes", data.len())))?;

    out.extend([GS, b'w', module]);
    out.extend([GS, b'h', height]);
    out.extend([GS, b'H', hri_byte(hri)]);
    out.extend([GS, b'k', barcode_code(kind), length]);
    out.extend(payload);
    Ok(())
}

fn unsupported(what: String) -> Error {
    Error::Unsupported {
        path: None,
        reason: what,
    }
}

/// Reconstructs operations from ESC/POS bytes.
///
/// Commands it does not understand become [`Op::Unknown`] holding the whole
/// command when its length is known, otherwise just the prefix bytes, so a
/// caller can show them without losing its place.
///
/// The decoder keeps no Kanji mode or international character set state:
/// [`Op::KanjiMode`] and [`Op::InternationalCharacterSet`] come from their
/// commands in the byte stream, so [`Op::Init`] resets nothing extra. The
/// barcode module follows `GS w`, starts at 3, and returns to 3 at every
/// [`Op::Init`].
pub fn decode(bytes: &[u8], profile: &Profile) -> Vec<Op> {
    decode_with_unknown(bytes, profile).ops
}

pub(crate) fn decode_with_unknown(bytes: &[u8], profile: &Profile) -> Decoded {
    Decoder::new(bytes, profile).run()
}

struct Decoder<'a> {
    bytes: &'a [u8],
    at: usize,
    profile: &'a Profile,
    ops: Vec<Op>,
    spans: Vec<UnknownSpan>,
    code_page: u8,
    qr_module: u8,
    qr_ecc: Ecc,
    qr_data: Option<String>,
    barcode_height: u8,
    barcode_hri: Hri,
    barcode_module: u8,
}

/// ESC commands slipkit does not model, with their parameter byte counts.
const ESC_PARAMETER_COUNTS: &[(u8, usize)] = &[
    (b'!', 1),  // print mode
    (b'$', 2),  // absolute position
    (b'\\', 2), // relative position
    (b'G', 1),  // double strike
    (b'V', 1),  // 90° rotation
    (b'{', 1),  // upside down
    (b' ', 1),  // right-side character spacing
];

/// FS commands slipkit does not model, with their parameter byte counts.
const FS_PARAMETER_COUNTS: &[(u8, usize)] = &[
    (b'!', 1), // Kanji print mode
    (b'-', 1), // Kanji underline
    (b'C', 1), // character code system
    (b'S', 2), // Kanji character spacing
    (b'W', 1), // Kanji size
];

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8], profile: &'a Profile) -> Self {
        Self {
            bytes,
            at: 0,
            profile,
            ops: Vec::new(),
            spans: Vec::new(),
            code_page: 0,
            qr_module: 3,
            qr_ecc: Ecc::L,
            qr_data: None,
            barcode_height: 162,
            barcode_hri: Hri::None,
            barcode_module: 3,
        }
    }

    fn run(mut self) -> Decoded {
        while self.at < self.bytes.len() {
            let byte = self.bytes[self.at];
            match byte {
                ESC => self.esc(),
                FS => self.fs(),
                GS => self.gs(),
                LF => {
                    self.at += 1;
                    self.ops.push(Op::LineFeed);
                }
                0x20.. if byte != 0x7F => self.text(),
                _ => self.unknown(1),
            }
        }
        Decoded {
            ops: self.ops,
            unknown: self.spans,
        }
    }

    /// Consumes `count` bytes (or what is left) as an unknown command.
    ///
    /// Adjacent runs merge into one [`Op::Unknown`]. A run after a command
    /// that produced no operation starts a new span, so the spans stay exact.
    fn unknown(&mut self, count: usize) {
        let start = self.at;
        let end = (self.at + count).min(self.bytes.len());
        let bytes = self.bytes[start..end].to_vec();
        self.at = end;
        match self.ops.last_mut() {
            Some(Op::Unknown(previous)) => {
                previous.extend(bytes.iter().copied());
                match self.spans.last_mut() {
                    Some(span) if span.at + span.bytes.len() == start => span.bytes.extend(bytes),
                    _ => self.spans.push(UnknownSpan { at: start, bytes }),
                }
            }
            _ => {
                self.ops.push(Op::Unknown(bytes.clone()));
                self.spans.push(UnknownSpan { at: start, bytes });
            }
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
            b'R' => one(self).map(|n| (Op::InternationalCharacterSet(n), 3)),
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
                let params = ESC_PARAMETER_COUNTS
                    .iter()
                    .find(|(code, _)| *code == command)
                    .map_or(0, |(_, params)| *params);
                self.unknown(2 + params);
            }
        }
    }

    /// `FS` commands: Kanji mode is modeled, length-prefixed functions are kept
    /// whole as unknown, and the table keeps the parameter bytes out of the text.
    fn fs(&mut self) {
        let Some(&command) = self.bytes.get(self.at + 1) else {
            return self.unknown(1);
        };
        let mode = match command {
            b'&' => Some(Op::KanjiMode(true)),
            b'.' => Some(Op::KanjiMode(false)),
            _ => None,
        };
        if let Some(op) = mode {
            return self.push(op, 2);
        }
        if command == b'(' {
            let Some(&[_, low, high]) = self.bytes.get(self.at + 2..self.at + 5) else {
                return self.unknown(self.bytes.len() - self.at);
            };
            let total = 5 + usize::from(u16::from_le_bytes([low, high]));
            return if self.at + total <= self.bytes.len() {
                self.unknown(total)
            } else {
                self.unknown(self.bytes.len() - self.at)
            };
        }
        let params = FS_PARAMETER_COUNTS
            .iter()
            .find(|(code, _)| *code == command)
            .map_or(0, |(_, params)| *params);
        self.unknown(2 + params);
    }

    fn reset(&mut self) {
        self.code_page = 0;
        self.qr_data = None;
        self.barcode_height = 162;
        self.barcode_hri = Hri::None;
        self.barcode_module = 3;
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
            (b'w', Some(n)) => {
                self.barcode_module = n;
                self.at += 3;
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
            (b'P', Some(x)) => match self.bytes.get(self.at + 3) {
                Some(&y) => self.push(
                    Op::MotionUnits {
                        horizontal: x,
                        vertical: y,
                    },
                    4,
                ),
                None => self.unknown(self.bytes.len() - self.at),
            },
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
    /// is modeled. The rest are kept whole as unknown.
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
        if kind == BarcodeKind::Code128 {
            if let Some(rest) = payload.strip_prefix(CODE128_SET_C) {
                let mut raw = false;
                for &byte in rest {
                    if raw || byte > 99 {
                        raw = true;
                        data.push(char::from(byte));
                    } else {
                        data.push(char::from(b'0' + byte / 10));
                        data.push(char::from(b'0' + byte % 10));
                    }
                }
            } else {
                let bytes = payload.strip_prefix(CODE128_SET_B).unwrap_or(payload);
                let mut iter = bytes.iter().copied().peekable();
                while let Some(byte) = iter.next() {
                    if byte == b'{' && iter.peek() == Some(&b'{') {
                        iter.next();
                    }
                    data.push(char::from(byte));
                }
            }
        } else {
            data.extend(payload.iter().copied().map(char::from));
        }
        let op = Op::Barcode {
            kind,
            data,
            height: self.barcode_height,
            hri: self.barcode_hri,
            module: self.barcode_module,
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

    #[test]
    fn line_spacing_commands() {
        assert_eq!(bytes(&[Op::LineSpacing(48)]), [0x1B, 0x33, 48]);
        assert_eq!(bytes(&[Op::LineSpacingDefault]), [0x1B, 0x32]);
    }

    #[test]
    fn motion_unit_command() {
        assert_eq!(
            bytes(&[Op::MotionUnits {
                horizontal: 180,
                vertical: 180
            }]),
            [0x1D, 0x50, 180, 180]
        );
    }

    #[test]
    fn decodes_motion_units() {
        assert_eq!(
            decode(&[0x1D, 0x50, 180, 180], &tm_t88v()),
            [Op::MotionUnits {
                horizontal: 180,
                vertical: 180
            }]
        );
        assert_eq!(
            decode(&[0x1D, 0x50, 180], &tm_t88v()),
            [Op::Unknown(vec![0x1D, 0x50, 180])]
        );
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
        assert!(matches!(result, Err(Error::Unsupported { .. })));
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
            module: 3,
        }];
        let expected = [
            0x1D, 0x77, 3, 0x1D, 0x68, 80, 0x1D, 0x48, 2, 0x1D, 0x6B, 73, 6, b'{', b'B', b'A',
            b'{', b'{', b'1',
        ];
        assert_eq!(bytes(&ops), expected);
    }

    #[test]
    fn code128_uses_set_c_pairs() {
        let expected = [
            0x1D, 0x77, 3, 0x1D, 0x68, 80, 0x1D, 0x48, 2, 0x1D, 0x6B, 73, 5, b'{', b'C', 12, 34, 56,
        ];
        assert_eq!(
            bytes(&[Op::Barcode {
                kind: BarcodeKind::Code128,
                data: "123456".into(),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            expected
        );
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
        assert_eq!(
            bytes(&[Op::Cut(CutMode::Partial)]),
            [0x1D, 0x56, 0x42, 0x00]
        );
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
    fn a_cut_feeds_to_the_cutter_when_the_profile_says_so() {
        let mut profile = tm_t88v();
        profile.caps.cut_feeds_to_cutter = false;
        assert_eq!(
            encode(&[Op::Cut(CutMode::Partial)], &profile).unwrap(),
            [0x1D, 0x56, 1]
        );
        profile.caps.cut_feeds_to_cutter = true;
        assert_eq!(
            encode(&[Op::Cut(CutMode::Full)], &profile).unwrap(),
            [0x1D, 0x56, 0x41, 0x00]
        );
        assert_eq!(
            encode(&[Op::Cut(CutMode::Partial)], &profile).unwrap(),
            [0x1D, 0x56, 0x42, 0x00]
        );
    }

    #[test]
    fn tear_off_is_unsupported() {
        match encode(&[Op::TearOff], &tm_t88v()) {
            Err(Error::Unsupported { reason, .. }) => {
                assert_eq!(reason, "tear bar feed on TM-T88V")
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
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
                module: 3,
            },
            Op::Cut(CutMode::Full),
        ] {
            assert!(
                matches!(
                    encode(core::slice::from_ref(&op), &generic),
                    Err(Error::Unsupported { .. })
                ),
                "{op:?} should be refused"
            );
        }
    }
}
