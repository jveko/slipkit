//! Star Micronics StarPRNT.
//!
//! Command reference: StarPRNT Command Specifications Rev 4.20.
//!
//! [`encode`] serializes operations to printer bytes and [`decode`] rebuilds
//! operations from printer bytes. The decoder models setup (`ESC @`, `ESC z`,
//! `ESC 0`, `ESC q`, `ESC p`, `ESC $`, `ESC R`), print style (`ESC E`, `ESC F`,
//! `ESC -`, `ESC 4`, `ESC 5`, `ESC i`, `ESC RS F`, `ESC GS a`, `ESC GS t`),
//! paper control (`ESC d`), the cash drawer (`ESC BEL`, `BEL`, `SUB`), text
//! runs, `LF`, `ESC a`, `ESC I`, raster images (`ESC GS S` raw and
//! `ESC GS X` compressed), QR symbols (`ESC GS y` model, ECC and module
//! settings, `ESC GS y D 1` and multi-block `D 2` payloads, and the `P`
//! print) and barcodes (`ESC b`). Other commands become [`Op::Unknown`]: a
//! command whose length the stream states keeps its whole bytes, and every
//! other command keeps only its command bytes.
//!
//! Some limitations follow from [`Op`]. A cut decoded from `ESC d 0` or
//! `ESC d 1` is the same operation as `ESC d 2` or `ESC d 3`, so a re-encode
//! feeds to the cutter. Barcode HRI positions 3 and 4 decode as
//! [`Hri::None`] and [`Hri::Below`], and `SUB` reports the pulse stored by
//! `ESC BEL` although device 2 uses a fixed pulse. One decode emits at most
//! 1 MiB of QR payload in total. A print past that bound is [`Op::Unknown`]
//! over its four bytes, and the stored payload stays for a later print.
//!
//! The decoder reports what the printer was told, so a decoded operation can
//! hold a value the encoder refuses. The approximations are:
//!
//! - Page-mode commands stay [`Op::Unknown`] and their content draws
//!   linearly, as if page mode were not selected.
//! - A QR symbol set to model 1 draws as model 2.
//! - A decoded operation can carry a value the encoder refuses, such as a QR
//!   module of 9 to 12.
//! - A QR payload reads as lossy UTF-8, so foreign binary data shows
//!   replacement characters.
//! - A Kanji (type 4) block in `ESC GS y D 2` is unknown.
//! - Text before any `ESC GS t` reads through the CP437 fallback.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::escpos::align_byte;
use super::{Bitmap, Decoded, Op, UnknownSpan};
use crate::Error;
use crate::barcode::{Code128Set, code128_set};
use crate::codepage;
use crate::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use crate::profile::Profile;
use crate::qr;

const ESC: u8 = 0x1B;
const GS: u8 = 0x1D;
const RS: u8 = 0x1E;
/// Cash drawer pulse for device 1.
const BEL: u8 = 0x07;
/// Cash drawer pulse for device 2.
const SUB: u8 = 0x1A;
const LF: u8 = 0x0A;
/// One decode emits at most this many QR payload bytes in total.
const QR_PAYLOAD_LIMIT: usize = 1024 * 1024;

/// Serializes operations to StarPRNT bytes for `profile`.
///
/// The encoder needs a 203 dpi profile, because `ESC I` counts eighths of a
/// millimeter and one dot is 1/8 mm at 8 dots per millimeter.
///
/// # Errors
///
/// Returns [`Error::Unsupported`] when the profile resolution is not 203 dpi,
/// when a character size, line spacing, QR module or version, QR payload,
/// barcode height or module, drawer pin or drawer pulse does not fit its
/// command, when barcode data is not ASCII, contains `RS` or a control
/// character, or has an odd ITF digit count, when a barcode asks for text
/// above the bars, when a
/// raster image has no row width or no rows, when text cannot be printed in
/// the selected code page (the table that maps bytes to characters on the
/// printer), or when an operation needs a capability the profile does not
/// report.
pub fn encode(ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    let dpi = profile.dpi();
    if dpi != 203 {
        return Err(unsupported(format!("StarPRNT needs 203 dpi, got {dpi}")));
    }
    let native = u32::from(profile.native_line_advance());
    let mut out = Vec::new();
    let mut code_page = 0;
    let mut vertical: Option<u8> = None;
    let mut advance: Option<u32> = None;
    for op in ops {
        match op {
            Op::Init => {
                out.extend([ESC, b'@', ESC, b'z', 1]);
                code_page = 0;
                vertical = None;
                advance = None;
            }
            Op::KanjiMode(false) => out.extend([ESC, b'q', ESC, b'$', 0]),
            Op::KanjiMode(true) => out.extend([ESC, b'p']),
            Op::InternationalCharacterSet(set) => out.extend([ESC, b'R', *set]),
            Op::MotionUnits {
                vertical: units, ..
            } => {
                vertical = if *units == 0 { None } else { Some(*units) };
            }
            Op::Bold(on) => out.extend([ESC, if *on { b'E' } else { b'F' }]),
            Op::Underline(on) => out.extend([ESC, b'-', u8::from(*on)]),
            Op::Invert(on) => out.extend([ESC, if *on { b'4' } else { b'5' }]),
            Op::Size { width, height } => {
                let limit = profile.max_magnification();
                if !(1..=limit).contains(width) || !(1..=limit).contains(height) {
                    return Err(unsupported(format!("character size {width}×{height}")));
                }
                out.extend([ESC, b'i', height - 1, width - 1]);
            }
            Op::Font(font) => out.extend([ESC, RS, b'F', u8::from(*font == Font::B)]),
            Op::Align(align) => out.extend([ESC, GS, b'a', align_byte(*align)]),
            Op::LineSpacing(units) => {
                if *units == 0 {
                    return Err(unsupported(String::from("line spacing 0")));
                }
                advance = Some(motion_dots(*units, vertical, dpi));
            }
            Op::LineSpacingDefault => advance = None,
            Op::CodePage(slot) => {
                out.extend([ESC, GS, b't', *slot]);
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
            Op::LineFeed => match advance {
                Some(dots) if dots != native => push_vertical(&mut out, dots),
                _ => out.push(LF),
            },
            Op::FeedLines(lines) => {
                if *lines == 0 {
                    continue;
                }
                match advance {
                    Some(dots) if dots != native => {
                        push_vertical(&mut out, u32::from(*lines) * dots);
                    }
                    _ => {
                        let mut left = *lines;
                        while left > 0 {
                            let chunk = left.min(127);
                            out.extend([ESC, b'a', chunk]);
                            left -= chunk;
                        }
                    }
                }
            }
            Op::FeedDots(units) => {
                if *units != 0 {
                    push_vertical(&mut out, motion_dots(*units, vertical, dpi));
                }
            }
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
                let supported = match mode {
                    CutMode::Full => profile.caps.cut_full,
                    CutMode::Partial => profile.caps.cut_partial,
                };
                if !supported {
                    return Err(unsupported(format!("{mode:?} cut on {}", profile.id)));
                }
                out.extend([
                    ESC,
                    b'd',
                    match mode {
                        CutMode::Full => 2,
                        CutMode::Partial => 3,
                    },
                ]);
            }
            Op::TearOff => {
                if !profile.caps.tear_bar {
                    return Err(unsupported(format!("tear bar feed on {}", profile.id)));
                }
                out.extend([ESC, b'd', 116]);
            }
            Op::Drawer { pin, on_ms, off_ms } => {
                if !profile.caps.pulse_standard {
                    return Err(unsupported(format!("cash drawer on {}", profile.id)));
                }
                let device = match pin {
                    2 => BEL,
                    5 => SUB,
                    _ => return Err(unsupported(format!("drawer pin {pin}"))),
                };
                out.extend([
                    ESC,
                    BEL,
                    pulse_units(*on_ms)?,
                    pulse_units(*off_ms)?,
                    device,
                ]);
            }
            Op::Unknown(bytes) => out.extend(bytes),
        }
    }
    Ok(out)
}

/// Converts a count of motion units to dots.
///
/// One unit is one dot when the encoder has no vertical motion unit. Otherwise
/// one unit is `1/vertical` inch, and the result rounds half up.
fn motion_dots(units: u8, vertical: Option<u8>, dpi: u16) -> u32 {
    match vertical {
        Some(vertical) => {
            let scaled = u32::from(units) * u32::from(dpi);
            (scaled + u32::from(vertical) / 2) / u32::from(vertical)
        }
        None => u32::from(units),
    }
}

/// Writes `dots` as `ESC I` commands of 1 to 255 dots each.
fn push_vertical(out: &mut Vec<u8>, dots: u32) {
    let mut left = dots;
    while left > 0 {
        let chunk = left.min(255) as u8;
        out.extend([ESC, b'I', chunk]);
        left -= u32::from(chunk);
    }
}

/// Packs `data` with the PackBits run-length scheme.
///
/// A run of 2 to 128 equal bytes becomes a repeat header `257 - run` and the
/// byte. A byte that starts no such run joins a literal group, which carries
/// the header `len - 1` and up to 128 bytes. The scan treats `data` as one
/// stream, so a run can cross a row boundary.
fn compress(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut literals = [0u8; 128];
    let mut literal_len = 0;
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        let mut run = 1;
        while at + run < data.len() && data[at + run] == byte && run < 128 {
            run += 1;
        }
        if run >= 2 {
            if literal_len > 0 {
                out.push((literal_len - 1) as u8);
                out.extend_from_slice(&literals[..literal_len]);
                literal_len = 0;
            }
            out.extend([(257 - run) as u8, byte]);
            at += run;
        } else {
            literals[literal_len] = byte;
            literal_len += 1;
            if literal_len == 128 {
                out.push(127);
                out.extend_from_slice(&literals);
                literal_len = 0;
            }
            at += 1;
        }
    }
    if literal_len > 0 {
        out.push((literal_len - 1) as u8);
        out.extend_from_slice(&literals[..literal_len]);
    }
    out
}

/// Unpacks a PackBits stream into exactly `expected` bytes.
///
/// Returns `None` when a header or its data runs past `stream`, when a run
/// would take the output past `expected`, or when the output does not come to
/// exactly `expected` bytes.
fn decompress(stream: &[u8], expected: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(expected);
    let mut at = 0;
    while at < stream.len() {
        let header = stream[at] as i8;
        at += 1;
        match header {
            0..=127 => {
                let count = usize::from(header.unsigned_abs()) + 1;
                let end = at.checked_add(count)?;
                if end > stream.len() || count > expected - out.len() {
                    return None;
                }
                out.extend_from_slice(&stream[at..end]);
                at = end;
            }
            -127..=-1 => {
                let byte = *stream.get(at)?;
                at += 1;
                let count = usize::from(header.unsigned_abs()) + 1;
                if count > expected - out.len() {
                    return None;
                }
                out.resize(out.len() + count, byte);
            }
            _ => {}
        }
    }
    (out.len() == expected).then_some(out)
}

/// Writes `ESC GS S` and the packed bitmap rows, or `ESC GS X` with the
/// packed stream when the profile accepts compressed raster images.
///
/// A compressed image has at most 800 rows and is used only when its header
/// plus stream is shorter than the header plus the rows. The row byte count is
/// 1 to 128 and the row count is 1 to 65535. Lowering splits a band into images
/// of at most 48 rows (see [`crate::raster`]), so the SM-L series limit of 3200
/// rows is unreachable from a lowered document.
fn raster(out: &mut Vec<u8>, bitmap: &Bitmap, profile: &Profile) -> Result<(), Error> {
    if !profile.caps.bit_image_raster {
        return Err(unsupported(format!("raster images on {}", profile.id)));
    }
    let width_bytes = bitmap.width() / 8;
    if width_bytes == 0 || width_bytes > 128 {
        return Err(unsupported(format!(
            "raster width of {width_bytes} bytes (1 to 128)"
        )));
    }
    if bitmap.height() == 0 {
        return Err(unsupported(String::from("raster height 0")));
    }
    let [width_low, width_high] = width_bytes.to_le_bytes();
    let [height_low, height_high] = bitmap.height().to_le_bytes();
    if profile.caps.raster_compressed && bitmap.height() <= 800 {
        let compressed = compress(bitmap.data());
        if 13 + compressed.len() < 9 + bitmap.data().len() {
            let [p1, p2, p3, p4] = (compressed.len() as u32).to_le_bytes();
            out.extend([
                ESC,
                GS,
                b'X',
                1,
                width_low,
                width_high,
                height_low,
                height_high,
                p1,
                p2,
                p3,
                p4,
                0,
            ]);
            out.extend(compressed);
            return Ok(());
        }
    }
    out.extend([
        ESC,
        GS,
        b'S',
        1,
        width_low,
        width_high,
        height_low,
        height_high,
        0,
    ]);
    out.extend(bitmap.data());
    Ok(())
}

/// Writes the `ESC GS y` QR commands for a byte-mode symbol.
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
    if !(1..=8).contains(&module) {
        return Err(unsupported(format!("QR module size {module}")));
    }
    let payload = data.as_bytes();
    let length = payload.len();
    if length == 0 {
        return Err(unsupported(String::from("QR payload is empty")));
    }
    if length > usize::from(qr::max_payload_bytes(ecc)) {
        return Err(unsupported(format!("QR payload of {length} bytes")));
    }
    let version = qr::version(ecc, length);
    if version > profile.max_qr_version() {
        return Err(unsupported(format!(
            "QR symbol version {version} on {}",
            profile.id
        )));
    }
    let [stored_low, stored_high] = (length as u16).to_le_bytes();

    out.extend([ESC, GS, b'y', b'S', b'0', 2]);
    out.extend([ESC, GS, b'y', b'S', b'1', ecc_byte(ecc)]);
    out.extend([ESC, GS, b'y', b'S', b'2', module]);
    out.extend([ESC, GS, b'y', b'D', b'2', 1, 3, stored_low, stored_high]);
    out.extend(payload);
    out.extend([ESC, GS, b'y', b'P']);
    Ok(())
}

/// `ESC GS y S 1` error correction levels: L, M, Q and H.
fn ecc_byte(ecc: Ecc) -> u8 {
    match ecc {
        Ecc::L => 0,
        Ecc::M => 1,
        Ecc::Q => 2,
        Ecc::H => 3,
    }
}

/// Writes `ESC b` and the barcode data.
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
    if !(2..=4).contains(&module) {
        return Err(unsupported(format!("barcode module {module}")));
    }
    if height == 0 {
        return Err(unsupported(String::from("barcode height 0")));
    }
    if !profile.supports_hri(hri) {
        return Err(unsupported(String::from("barcode text above the bars")));
    }
    if !data.is_ascii() {
        return Err(unsupported(format!("non-ASCII barcode data {data:?}")));
    }
    if data.as_bytes().contains(&RS) {
        return Err(unsupported(String::from("barcode data contains RS")));
    }
    if kind == BarcodeKind::Code128 && data.bytes().any(|byte| byte < 0x20 || byte == 0x7F) {
        return Err(unsupported(String::from(
            "barcode data contains a control character",
        )));
    }
    if kind == BarcodeKind::Itf && !data.len().is_multiple_of(2) {
        return Err(unsupported(format!(
            "ITF needs an even number of digits, got {}",
            data.len()
        )));
    }
    let code = match kind {
        BarcodeKind::Upca => 1,
        BarcodeKind::Ean13 => 3,
        BarcodeKind::Ean8 => 2,
        BarcodeKind::Code39 => 4,
        BarcodeKind::Itf => 5,
        BarcodeKind::Code128 => 6,
    };
    let n3 = if kind == BarcodeKind::Itf {
        module + 5
    } else {
        module - 1
    };
    let hri_code = if hri == Hri::None { 1 } else { 2 };

    out.extend([ESC, b'b', code, hri_code, n3, height]);
    // Width counts symbol characters, not wire bytes, so `%` counts once even
    // though it goes on the wire as `%0`. The 255-byte budget is the ESC/POS
    // limit. Star has no byte limit, but documents keep the same budget so
    // they stay portable.
    if kind == BarcodeKind::Code128 {
        match code128_set(data) {
            Code128Set::C => {
                out.extend(*b"%8");
                out.extend(data.bytes());
            }
            Code128Set::B => {
                out.extend(*b"%7");
                for byte in data.bytes() {
                    out.push(byte);
                    if byte == b'%' {
                        out.push(b'0');
                    }
                }
            }
        }
    } else {
        out.extend(data.bytes());
    }
    out.push(RS);
    Ok(())
}

/// `ESC BEL` pulse timing is in 10 ms units, 1 to 127.
fn pulse_units(ms: u16) -> Result<u8, Error> {
    if !(10..=1270).contains(&ms) || !ms.is_multiple_of(10) {
        return Err(unsupported(format!(
            "drawer pulse of {ms} ms (must be a multiple of 10, from 10 to 1270)"
        )));
    }
    Ok((ms / 10) as u8)
}

fn unsupported(what: String) -> Error {
    Error::Unsupported {
        path: None,
        reason: what,
    }
}

/// Reconstructs operations from StarPRNT bytes.
///
/// Commands it does not understand become [`Op::Unknown`] holding the whole
/// command when its length is known, otherwise only its command bytes.
///
/// The decoder keeps no Kanji mode, international character set or line
/// spacing state: those operations come from their commands in the byte
/// stream. It tracks the code page so text decodes through the selected table,
/// the cash drawer pulse so `BEL` and `SUB` report the timing set by
/// `ESC BEL`, and the QR settings and payload so `ESC GS y P` reports the
/// symbol the preceding commands describe. [`Op::Init`] returns the code page
/// to slot 0, resets the QR model, ECC and module settings and drops a stored
/// QR payload, and leaves the drawer pulse unchanged.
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
    drawer_on_ms: u16,
    drawer_off_ms: u16,
    qr_ecc: Ecc,
    qr_module: u8,
    qr_text: Option<String>,
    qr_emitted: usize,
}

impl<'a> Decoder<'a> {
    fn new(bytes: &'a [u8], profile: &'a Profile) -> Self {
        Self {
            bytes,
            at: 0,
            profile,
            ops: Vec::new(),
            spans: Vec::new(),
            code_page: 0,
            drawer_on_ms: 200,
            drawer_off_ms: 200,
            qr_ecc: Ecc::L,
            qr_module: 3,
            qr_text: None,
            qr_emitted: 0,
        }
    }

    fn run(mut self) -> Decoded {
        while self.at < self.bytes.len() {
            let byte = self.bytes[self.at];
            match byte {
                ESC => self.esc(),
                BEL => self.push(
                    Op::Drawer {
                        pin: 2,
                        on_ms: self.drawer_on_ms,
                        off_ms: self.drawer_off_ms,
                    },
                    1,
                ),
                SUB => self.push(
                    Op::Drawer {
                        pin: 5,
                        on_ms: self.drawer_on_ms,
                        off_ms: self.drawer_off_ms,
                    },
                    1,
                ),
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
        let end = self.at.saturating_add(count).min(self.bytes.len());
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

    /// Consumes the rest of the stream as an unknown command.
    fn rest(&mut self) {
        self.unknown(self.bytes.len() - self.at);
    }

    /// Consumes a command of `total` bytes as unknown when the stream holds
    /// them, otherwise the rest of the stream.
    fn skip_as_unknown(&mut self, total: u64) {
        match usize::try_from(total) {
            Ok(count) if count <= self.bytes.len() - self.at => self.unknown(count),
            _ => self.rest(),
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
            return self.rest();
        };
        let one = |decoder: &Self| decoder.bytes.get(decoder.at + 2).copied();
        match command {
            b'd' => return self.cut(),
            BEL => return self.drawer_pulse(),
            b'&' => return self.and_register(),
            b'b' => return self.esc_barcode(),
            b'K' | b'L' => return self.rows(1),
            b'k' => return self.rows(24),
            b'X' => return self.rows(3),
            b'D' => return self.until_nul(),
            b'C' => return self.esc_c(),
            GS => return self.gs(),
            RS => return self.esc_rs(),
            _ => {}
        }
        let length = match command {
            b'@' | b'0' | b'q' | b'p' | b'E' | b'F' | b'4' | b'5' => 2,
            b'z' | b'$' | b'R' | b'-' | b'a' | b'I' => 3,
            b'/' | b'%' | b' ' | b'l' | b'Q' | b'W' | b'h' | b'_' | b'J' => 3,
            b'i' | b's' | b't' | b'?' => 4,
            b'#' if one(self) == Some(b'*') => 5,
            b'M' if matches!(one(self), Some(b'C' | b'D' | b'E' | b'F' | b'G' | b'J')) => 3,
            b'r' => 76,
            0x16 if matches!(one(self), Some(0x13 | 0x14)) => 4,
            _ => return self.unknown(2),
        };
        let op = match command {
            b'@' => Some(Op::Init),
            b'z' => one(self).and_then(|n| match n {
                0x00 | 0x30 => Some(Op::LineSpacing(24)),
                0x01 | 0x31 => Some(Op::LineSpacing(32)),
                _ => None,
            }),
            b'0' => Some(Op::LineSpacing(24)),
            b'q' => Some(Op::KanjiMode(false)),
            b'p' => Some(Op::KanjiMode(true)),
            b'$' => one(self).and_then(|n| match n {
                0x00 | 0x30 => Some(Op::KanjiMode(false)),
                0x01 | 0x31 => Some(Op::KanjiMode(true)),
                _ => None,
            }),
            b'R' => one(self).map(Op::InternationalCharacterSet),
            b'E' => Some(Op::Bold(true)),
            b'F' => Some(Op::Bold(false)),
            b'-' => one(self).and_then(|n| match n {
                0x00 | 0x30 => Some(Op::Underline(false)),
                0x01 | 0x31 => Some(Op::Underline(true)),
                _ => None,
            }),
            b'4' => Some(Op::Invert(true)),
            b'5' => Some(Op::Invert(false)),
            b'i' => self.bytes.get(self.at + 2..self.at + 4).and_then(|params| {
                let height = size_parameter(params[0])?;
                let width = size_parameter(params[1])?;
                Some(Op::Size { width, height })
            }),
            b'a' => one(self)
                .filter(|n| (1..=127).contains(n))
                .map(Op::FeedLines),
            b'I' => one(self).filter(|n| *n != 0).map(Op::FeedDots),
            _ => None,
        };
        match op {
            Some(op) => {
                if op == Op::Init {
                    self.reset();
                }
                self.push(op, length);
            }
            // A listed command with a missing or out-of-range parameter keeps
            // its whole stated length.
            None => self.skip_as_unknown(length as u64),
        }
    }

    /// `ESC d`: the cut mode, or the tear-off form.
    fn cut(&mut self) {
        let op = match self.byte(2) {
            Some(0x00 | 0x02 | 0x30 | 0x32) => Some(Op::Cut(CutMode::Full)),
            Some(0x01 | 0x03 | 0x31 | 0x33) => Some(Op::Cut(CutMode::Partial)),
            Some(0x74) => Some(Op::TearOff),
            _ => None,
        };
        match op {
            Some(op) => self.push(op, 3),
            None => self.skip_as_unknown(3),
        }
    }

    /// `ESC BEL n1 n2` stores the drawer pulse in 10 ms units. It writes no
    /// operation; a `BEL` or `SUB` pulse reports the stored values.
    fn drawer_pulse(&mut self) {
        match (self.byte(2), self.byte(3)) {
            (Some(n1), Some(n2)) if (1..=127).contains(&n1) && (1..=127).contains(&n2) => {
                self.drawer_on_ms = u16::from(n1) * 10;
                self.drawer_off_ms = u16::from(n2) * 10;
                self.at += 4;
            }
            _ => self.skip_as_unknown(4),
        }
    }

    /// `ESC & c1 c2`: a 53-byte register form when `c2` is 1 or 49, otherwise
    /// the 5-byte delete form.
    fn and_register(&mut self) {
        match self.byte(3) {
            Some(1 | 49) => self.skip_as_unknown(53),
            _ => self.skip_as_unknown(5),
        }
    }

    /// `ESC K`/`L`/`k`/`X`: four header bytes plus `per_column` bytes for each
    /// column of `n1 + 256 n2`.
    fn rows(&mut self, per_column: u64) {
        match self.little_u16(2) {
            Some(count) => self.skip_as_unknown(4 + per_column * count),
            None => self.rest(),
        }
    }

    /// `ESC D` runs through the first NUL, or the rest of the stream.
    fn until_nul(&mut self) {
        let start = self.at + 2;
        match self.bytes[start..].iter().position(|&byte| byte == 0x00) {
            Some(offset) => self.skip_as_unknown((start + offset + 1 - self.at) as u64),
            None => self.rest(),
        }
    }

    /// `ESC C n` sets the page length to n lines; a NUL parameter starts the
    /// four-byte `ESC C NUL n` form, n × 24 mm.
    fn esc_c(&mut self) {
        match self.byte(2) {
            Some(0x00) => self.skip_as_unknown(4),
            _ => self.skip_as_unknown(3),
        }
    }

    /// `ESC RS` commands. Each listed subcommand has one parameter; a
    /// subcommand outside the table keeps the family and the subcommand.
    fn esc_rs(&mut self) {
        match self.byte(2) {
            Some(b'F') => match self.byte(3) {
                Some(0x00) => self.push(Op::Font(Font::A), 4),
                Some(0x01) => self.push(Op::Font(Font::B), 4),
                _ => self.skip_as_unknown(4),
            },
            Some(b'T' | b'a' | b'E' | b'A' | b'd' | b'r' | b'R' | b'c' | b'C' | b'B') => {
                self.skip_as_unknown(4)
            }
            _ => self.skip_as_unknown(3),
        }
    }

    /// The function byte after `ESC GS`. An unlisted function keeps the three
    /// command bytes as unknown; an unlisted subcommand of a listed family
    /// keeps four.
    fn gs(&mut self) {
        let Some(&command) = self.bytes.get(self.at + 2) else {
            return self.rest();
        };
        let one = self.bytes.get(self.at + 3).copied();
        match command {
            b'a' => match one.and_then(align_op) {
                Some(op) => self.push(op, 4),
                None => self.skip_as_unknown(4),
            },
            b't' => match one {
                Some(slot) => {
                    self.code_page = slot;
                    self.push(Op::CodePage(slot), 4);
                }
                None => self.skip_as_unknown(4),
            },
            b'(' => match self.little_u16(4) {
                Some(count) => self.skip_as_unknown(6 + count),
                None => self.rest(),
            },
            b')' => self.close_paren(),
            b'8' => match one {
                Some(b'L') => match self.little_u32(4) {
                    Some(count) => self.skip_as_unknown(8 + count),
                    None => self.rest(),
                },
                _ => self.skip_as_unknown(4),
            },
            b'P' => self.page_mode(),
            b'S' => self.raw_raster(),
            b'X' => self.compressed_raster(),
            b'B' => self.logo(),
            b'J' => match self.little_u16(3) {
                Some(count) => self.skip_as_unknown(5 + count),
                None => self.rest(),
            },
            b's' if one == Some(b'R') => match self.little_u24(6) {
                Some(count) => self.skip_as_unknown(9 + count),
                None => self.rest(),
            },
            b'x' => self.pdf417(),
            b'y' => self.qr(),
            b'A' | b'R' | b'c' => self.skip_as_unknown(5),
            b'#' => self.skip_as_unknown(11),
            b'm' | 0x03 => self.skip_as_unknown(6),
            b'h' => self.skip_as_unknown(7),
            0x19 => match one {
                Some(0x14) => self.skip_as_unknown(5),
                Some(0x11..=0x13) => self.skip_as_unknown(7),
                _ => self.skip_as_unknown(3),
            },
            b'b' => self.skip_as_unknown(4),
            _ => self.skip_as_unknown(3),
        }
    }

    /// `ESC GS )`: the `SP` spooler form has a four-byte count followed by an
    /// `fn` byte, every other form carries `pL` and `pH`.
    fn close_paren(&mut self) {
        if self.byte(3) == Some(0x20) {
            match self.little_u32(4) {
                Some(count) => self.skip_as_unknown(8 + count),
                None => self.rest(),
            }
        } else {
            match self.little_u16(4) {
                Some(count) => self.skip_as_unknown(6 + count),
                None => self.rest(),
            }
        }
    }

    /// `ESC GS P` page mode. An unlisted subcommand keeps four bytes; only the
    /// ASCII digits name the counted forms.
    fn page_mode(&mut self) {
        let length = match self.byte(3) {
            Some(0x32) => 5,
            Some(0x33) => 12,
            Some(0x34 | 0x35) => 6,
            _ => 4,
        };
        self.skip_as_unknown(length);
    }

    /// `ESC GS S` raw raster image: a nine-byte header, then `width` bytes for
    /// each of `height` rows. An invalid module keeps `ESC GS S m` and an
    /// invalid width or height keeps the header through `yH`; the bytes after
    /// them decode on their own (2.3.12:2916).
    fn raw_raster(&mut self) {
        let Some(module) = self.byte(3) else {
            return self.rest();
        };
        if module != 1 {
            return self.skip_as_unknown(4);
        }
        let (Some(width), Some(height), Some(color)) =
            (self.little_u16(4), self.little_u16(6), self.byte(8))
        else {
            return self.rest();
        };
        if !(1..=128).contains(&width) || !(1..=65535).contains(&height) {
            return self.skip_as_unknown(8);
        }
        let total = 9 + width * height;
        if total > self.left() {
            return self.rest();
        }
        if color != 0 {
            return self.skip_as_unknown(total);
        }
        let start = self.at + 9;
        let rows = total as usize - 9;
        let Some(bitmap) = Bitmap::from_data(
            (width * 8) as u16,
            height as u16,
            self.bytes[start..start + rows].to_vec(),
        ) else {
            return self.skip_as_unknown(total);
        };
        self.push(Op::Raster(bitmap), total as usize);
    }

    /// `ESC GS X` compressed raster image: a thirteen-byte header, then a
    /// PackBits stream of `p1` to `p4` bytes.
    fn compressed_raster(&mut self) {
        let (Some(module), Some(width), Some(height), Some(count), Some(color)) = (
            self.byte(3),
            self.little_u16(4),
            self.little_u16(6),
            self.little_u32(8),
            self.byte(12),
        ) else {
            return self.rest();
        };
        let total = 13 + count;
        if total > self.left() {
            return self.rest();
        }
        if module != 1 || color != 0 || !(1..=128).contains(&width) || !(1..=800).contains(&height)
        {
            return self.skip_as_unknown(total);
        }
        let start = self.at + 13;
        let stream = &self.bytes[start..start + (count as usize)];
        let Some(bitmap) = usize::try_from(width * height)
            .ok()
            .and_then(|expected| decompress(stream, expected))
            .and_then(|data| Bitmap::from_data((width * 8) as u16, height as u16, data))
        else {
            return self.skip_as_unknown(total);
        };
        self.push(Op::Raster(bitmap), total as usize);
    }

    /// `ESC GS B`: the `0` and `@` forms carry a 16-bit byte count; every other
    /// subcommand keeps four bytes.
    fn logo(&mut self) {
        match self.byte(3) {
            Some(0x30 | 0x40) => match self.little_u16(4) {
                Some(count) => self.skip_as_unknown(6 + count),
                None => self.rest(),
            },
            _ => self.skip_as_unknown(4),
        }
    }

    /// `ESC GS x` PDF417. An unlisted subcommand keeps four bytes.
    fn pdf417(&mut self) {
        match self.byte(3) {
            Some(b'S') => match self.byte(4) {
                Some(b'0') => self.skip_as_unknown(8),
                Some(b'1' | b'2' | b'3') => self.skip_as_unknown(6),
                _ => self.skip_as_unknown(4),
            },
            Some(b'D') => match self.little_u16(4) {
                Some(count) => self.skip_as_unknown(6 + count),
                None => self.rest(),
            },
            _ => self.skip_as_unknown(4),
        }
    }

    /// `ESC GS y` QR settings, data and print. An unlisted subcommand keeps
    /// four bytes.
    fn qr(&mut self) {
        match self.byte(3) {
            Some(b'S') => {
                let (Some(setting), Some(value)) = (self.byte(4), self.byte(5)) else {
                    return self.rest();
                };
                let valid = match setting {
                    b'0' => matches!(value, 1 | 2),
                    b'1' => value <= 3,
                    b'2' => (1..=12).contains(&value),
                    _ => false,
                };
                if !valid {
                    return self.skip_as_unknown(6);
                }
                match setting {
                    b'1' => {
                        self.qr_ecc = match value {
                            0 => Ecc::L,
                            1 => Ecc::M,
                            2 => Ecc::Q,
                            _ => Ecc::H,
                        }
                    }
                    b'2' => self.qr_module = value,
                    _ => {}
                }
                self.at += 6;
            }
            Some(b'D') => self.qr_data(),
            Some(b'P') => self.qr_print(),
            _ => self.skip_as_unknown(4),
        }
    }

    /// `ESC GS y D`: one block (`1`) or a counted list (`2`).
    fn qr_data(&mut self) {
        match self.byte(4) {
            Some(b'1') => self.qr_data_one(),
            Some(b'2') => self.qr_data_blocks(),
            _ => self.skip_as_unknown(4),
        }
    }

    /// `ESC GS y D 1 0 nL nH data`: one payload block of 1 to 7089 bytes. A
    /// refused block clears the stored payload.
    fn qr_data_one(&mut self) {
        let (Some(kind), Some(count)) = (self.byte(5), self.little_u16(6)) else {
            return self.rest();
        };
        let total = 8 + count;
        if total > self.left() {
            return self.rest();
        }
        if kind != 0 || !(1..=7089).contains(&count) {
            self.qr_text = None;
            return self.skip_as_unknown(total);
        }
        let start = self.at + 8;
        self.qr_text =
            Some(String::from_utf8_lossy(&self.bytes[start..start + count as usize]).into_owned());
        self.at += total as usize;
    }

    /// `ESC GS y D 2 a`: `a` blocks of `m nL nH data`. Blocks of types 1 to 3
    /// concatenate; a block outside the manual's definition region keeps the
    /// bytes read through its header as unknown, so the bytes after it decode
    /// on their own (2.3.15:4137). A type 4 (Kanji) block, a payload above
    /// 7,089 bytes or a command cut before its block header keeps the whole
    /// command unknown. Every refusal clears the stored payload.
    fn qr_data_blocks(&mut self) {
        let Some(blocks) = self.byte(5) else {
            return self.rest();
        };
        if blocks == 0 {
            self.qr_text = None;
            return self.skip_as_unknown(6);
        }
        let mut total = 6u64;
        let mut cursor = 6usize;
        let mut data_total = 0u64;
        let mut kanji = false;
        let mut ranges: Vec<(usize, usize)> = Vec::new();
        for _ in 0..blocks {
            let Some(base) = self.at.checked_add(cursor) else {
                return self.rest();
            };
            let (Some(&kind), Some(&low), Some(&high)) = (
                self.bytes.get(base),
                self.bytes.get(base + 1),
                self.bytes.get(base + 2),
            ) else {
                return self.rest();
            };
            let count = u64::from(low) + 256 * u64::from(high);
            if !(1..=4).contains(&kind) || !(1..=7089).contains(&count) {
                self.qr_text = None;
                return self.skip_as_unknown((cursor + 3) as u64);
            }
            total += 3 + count;
            if total > self.left() {
                self.qr_text = None;
                return self.skip_as_unknown((cursor + 3) as u64);
            }
            data_total += count;
            if kind == 4 {
                kanji = true;
            } else {
                ranges.push((cursor + 3, count as usize));
            }
            cursor += 3 + count as usize;
        }
        if kanji || data_total > 7089 {
            self.qr_text = None;
            return self.skip_as_unknown(total);
        }
        let mut data = Vec::new();
        for (offset, count) in ranges {
            let start = self.at + offset;
            data.extend_from_slice(&self.bytes[start..start + count]);
        }
        self.qr_text = Some(String::from_utf8_lossy(&data).into_owned());
        self.at += total as usize;
    }

    /// `ESC GS y P` prints the stored payload, while the decode stays within
    /// the payload bound. An over-limit print keeps the payload stored and
    /// the four command bytes become unknown.
    fn qr_print(&mut self) {
        let Some(text) = self.qr_text.as_ref() else {
            return self.skip_as_unknown(4);
        };
        if self.qr_emitted.saturating_add(text.len()) > QR_PAYLOAD_LIMIT {
            return self.skip_as_unknown(4);
        }
        self.qr_emitted += text.len();
        let data = text.clone();
        let module = self.qr_module;
        let ecc = self.qr_ecc;
        self.push(Op::Qr { data, module, ecc }, 4);
    }

    /// `ESC b n1 n2 n3 n4 data RS`: a barcode through the first `RS`. Every
    /// field outside its defined area keeps the whole command unknown.
    fn esc_barcode(&mut self) {
        let (Some(n1), Some(n2), Some(n3), Some(n4)) =
            (self.byte(2), self.byte(3), self.byte(4), self.byte(5))
        else {
            return self.rest();
        };
        let kind = match n1 {
            1..=6 => barcode_kind(n1),
            49..=54 => barcode_kind(n1 - 48),
            _ => None,
        };
        let hri = match n2 {
            1 | 49 => Some(Hri::None),
            2 | 50 => Some(Hri::Below),
            3 | 51 => Some(Hri::None),
            4 | 52 => Some(Hri::Below),
            _ => None,
        };
        let module = match kind {
            Some(BarcodeKind::Itf) => match n3 {
                7..=9 => Some(n3 - 5),
                55..=57 => Some(n3 - 53),
                _ => None,
            },
            Some(_) => match n3 {
                1..=3 => Some(n3 + 1),
                49..=51 => Some(n3 - 47),
                _ => None,
            },
            None => None,
        };
        let start = self.at + 6;
        let Some(offset) = self.bytes[start..].iter().position(|&byte| byte == RS) else {
            return self.rest();
        };
        let end = start + offset;
        let total = (end + 1 - self.at) as u64;
        let (Some(kind), Some(hri), Some(module)) = (kind, hri, module) else {
            return self.skip_as_unknown(total);
        };
        if n4 == 0 {
            return self.skip_as_unknown(total);
        }
        let data = barcode_text(kind, &self.bytes[start..end]);
        self.push(
            Op::Barcode {
                kind,
                data,
                height: n4,
                hri,
                module,
            },
            total as usize,
        );
    }

    /// The byte at `offset` from the command start, when the stream holds it.
    fn byte(&self, offset: usize) -> Option<u8> {
        self.bytes.get(self.at + offset).copied()
    }

    /// The bytes from the command start to the end of the stream.
    fn left(&self) -> u64 {
        (self.bytes.len() - self.at) as u64
    }

    /// The little-endian 16-bit value at `offset`, when both bytes are present.
    fn little_u16(&self, offset: usize) -> Option<u64> {
        Some(u64::from(self.byte(offset)?) + 256 * u64::from(self.byte(offset + 1)?))
    }

    /// The little-endian 24-bit value at `offset`, when all three bytes are
    /// present.
    fn little_u24(&self, offset: usize) -> Option<u64> {
        Some(
            u64::from(self.byte(offset)?)
                + 256 * u64::from(self.byte(offset + 1)?)
                + 65536 * u64::from(self.byte(offset + 2)?),
        )
    }

    /// The little-endian 32-bit value at `offset`, when all four bytes are
    /// present.
    fn little_u32(&self, offset: usize) -> Option<u64> {
        Some(
            u64::from(self.byte(offset)?)
                + 256 * u64::from(self.byte(offset + 1)?)
                + 65536 * u64::from(self.byte(offset + 2)?)
                + 16777216 * u64::from(self.byte(offset + 3)?),
        )
    }

    fn reset(&mut self) {
        self.code_page = 0;
        self.qr_ecc = Ecc::L;
        self.qr_module = 3;
        self.qr_text = None;
    }

    fn push(&mut self, op: Op, length: usize) {
        self.at += length;
        self.ops.push(op);
    }
}

/// A character size parameter: 0 to 7 as a binary value or an ASCII digit.
/// Returns the magnification, 1 to 8.
fn size_parameter(byte: u8) -> Option<u8> {
    let value = match byte {
        0x30..=0x37 => byte - 0x30,
        0..=7 => byte,
        _ => return None,
    };
    Some(value + 1)
}

/// The parameter of `ESC GS a`: 0 to 2 as a binary value or an ASCII digit.
fn align_op(byte: u8) -> Option<Op> {
    match byte {
        0x00 | 0x30 => Some(Op::Align(TextAlign::Left)),
        0x01 | 0x31 => Some(Op::Align(TextAlign::Center)),
        0x02 | 0x32 => Some(Op::Align(TextAlign::Right)),
        _ => None,
    }
}

/// The symbology for `n1` 1 to 6.
fn barcode_kind(n: u8) -> Option<BarcodeKind> {
    match n {
        1 => Some(BarcodeKind::Upca),
        2 => Some(BarcodeKind::Ean8),
        3 => Some(BarcodeKind::Ean13),
        4 => Some(BarcodeKind::Code39),
        5 => Some(BarcodeKind::Itf),
        6 => Some(BarcodeKind::Code128),
        _ => None,
    }
}

/// The payload text of a barcode. Code 128 inverts the set prefix the encoder
/// writes: `%7` (set B) and no prefix unescape `%0`, `%8` (set C) keeps its
/// digits. Every other symbology maps each byte to one character.
fn barcode_text(kind: BarcodeKind, data: &[u8]) -> String {
    if kind != BarcodeKind::Code128 {
        return data.iter().map(|&byte| char::from(byte)).collect();
    }
    let (rest, set_c) = if let Some(rest) = data.strip_prefix(b"%7") {
        (rest, false)
    } else if let Some(rest) = data.strip_prefix(b"%8") {
        (rest, true)
    } else {
        (data, false)
    };
    if set_c {
        return rest.iter().map(|&byte| char::from(byte)).collect();
    }
    let mut text = String::new();
    let mut at = 0;
    while at < rest.len() {
        if rest[at] == b'%' && rest.get(at + 1) == Some(&b'0') {
            text.push('%');
            at += 2;
        } else {
            text.push(char::from(rest[at]));
            at += 1;
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::{compress, decompress, encode};
    use crate::Error;
    use crate::barcode::barcode_width;
    use crate::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
    use crate::profile::{
        Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
    };
    use crate::protocol::{Bitmap, Op};
    use alloc::format;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn star_profile() -> Profile {
        Profile {
            id: String::from("star-test"),
            name: String::from("Star test"),
            vendor: String::from("Star"),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::StarPrnt,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: Some(72.0),
                width_dots: Some(576),
            },
            fonts: vec![
                PrinterFont {
                    index: 0,
                    name: String::from("Font A"),
                    columns: 48,
                    cell_width: Some(12),
                    cell_height: Some(24),
                },
                PrinterFont {
                    index: 1,
                    name: String::from("Font B"),
                    columns: 64,
                    cell_width: Some(9),
                    cell_height: Some(24),
                },
            ],
            code_pages: vec![
                CodePageSlot {
                    slot: 0,
                    name: String::from("Normal"),
                },
                CodePageSlot {
                    slot: 1,
                    name: String::from("CP437"),
                },
            ],
            caps: Capabilities {
                qr: true,
                barcode_b: true,
                bit_image_raster: true,
                cut_full: true,
                cut_partial: true,
                pulse_standard: true,
                max_magnification: 6,
                max_qr_version: 40,
                ..Capabilities::default()
            },
        }
    }

    fn bytes(ops: &[Op]) -> Vec<u8> {
        encode(ops, &star_profile()).unwrap()
    }

    fn star_barcode(kind: BarcodeKind, data: &str, height: u8, hri: Hri) -> Vec<u8> {
        star_barcode_module(kind, data, height, hri, 3)
    }

    fn star_barcode_module(
        kind: BarcodeKind,
        data: &str,
        height: u8,
        hri: Hri,
        module: u8,
    ) -> Vec<u8> {
        bytes(&[Op::Barcode {
            kind,
            data: String::from(data),
            height,
            hri,
            module,
        }])
    }

    fn reason(ops: &[Op]) -> String {
        reason_on(ops, &star_profile())
    }

    fn reason_on(ops: &[Op], profile: &Profile) -> String {
        match encode(ops, profile) {
            Err(Error::Unsupported { reason, .. }) => reason,
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }

    #[test]
    fn setup_commands() {
        assert_eq!(bytes(&[Op::Init]), [0x1B, 0x40, 0x1B, 0x7A, 0x01]);
        assert_eq!(
            bytes(&[Op::KanjiMode(false)]),
            [0x1B, 0x71, 0x1B, 0x24, 0x00]
        );
        assert_eq!(bytes(&[Op::KanjiMode(true)]), [0x1B, 0x70]);
        assert_eq!(
            bytes(&[Op::InternationalCharacterSet(0)]),
            [0x1B, 0x52, 0x00]
        );
    }

    #[test]
    fn motion_units_command_is_absent_and_unknown_bytes_pass_through() {
        assert!(
            bytes(&[Op::MotionUnits {
                horizontal: 203,
                vertical: 203
            }])
            .is_empty()
        );
        assert_eq!(bytes(&[Op::Unknown(vec![1, 2, 3])]), [1, 2, 3]);
    }

    #[test]
    fn setup_stream() {
        let ops = [
            Op::Init,
            Op::KanjiMode(false),
            Op::InternationalCharacterSet(0),
            Op::MotionUnits {
                horizontal: 203,
                vertical: 203,
            },
        ];
        assert_eq!(
            bytes(&ops),
            [
                0x1B, 0x40, 0x1B, 0x7A, 0x01, 0x1B, 0x71, 0x1B, 0x24, 0x00, 0x1B, 0x52, 0x00,
            ]
        );
    }

    #[test]
    fn style_commands() {
        assert_eq!(bytes(&[Op::Bold(true)]), [0x1B, 0x45]);
        assert_eq!(bytes(&[Op::Bold(false)]), [0x1B, 0x46]);
        assert_eq!(bytes(&[Op::Underline(true)]), [0x1B, 0x2D, 0x01]);
        assert_eq!(bytes(&[Op::Underline(false)]), [0x1B, 0x2D, 0x00]);
        assert_eq!(bytes(&[Op::Invert(true)]), [0x1B, 0x34]);
        assert_eq!(bytes(&[Op::Invert(false)]), [0x1B, 0x35]);
        assert_eq!(
            bytes(&[Op::Size {
                width: 2,
                height: 3
            }]),
            [0x1B, 0x69, 0x02, 0x01]
        );
        assert_eq!(bytes(&[Op::Font(Font::A)]), [0x1B, 0x1E, 0x46, 0x00]);
        assert_eq!(bytes(&[Op::Font(Font::B)]), [0x1B, 0x1E, 0x46, 0x01]);
        assert_eq!(
            bytes(&[Op::Align(TextAlign::Left)]),
            [0x1B, 0x1D, 0x61, 0x00]
        );
        assert_eq!(
            bytes(&[Op::Align(TextAlign::Center)]),
            [0x1B, 0x1D, 0x61, 0x01]
        );
        assert_eq!(
            bytes(&[Op::Align(TextAlign::Right)]),
            [0x1B, 0x1D, 0x61, 0x02]
        );
    }

    #[test]
    fn text_follows_the_selected_code_page() {
        let ops = [Op::CodePage(1), Op::Text(String::from("café"))];
        assert_eq!(
            bytes(&ops),
            [0x1B, 0x1D, 0x74, 0x01, 0x63, 0x61, 0x66, 0x82]
        );
    }

    #[test]
    fn line_feed_uses_the_native_advance() {
        assert_eq!(bytes(&[Op::LineSpacing(32), Op::LineFeed]), [0x0A]);
        assert_eq!(
            bytes(&[Op::LineSpacing(48), Op::LineFeed]),
            [0x1B, 0x49, 0x30]
        );
        assert_eq!(bytes(&[Op::LineSpacingDefault, Op::LineFeed]), [0x0A]);
    }

    #[test]
    fn feed_lines_use_the_native_feed() {
        assert!(bytes(&[Op::FeedLines(0)]).is_empty());
        assert_eq!(bytes(&[Op::FeedLines(3)]), [0x1B, 0x61, 0x03]);
        assert_eq!(
            bytes(&[Op::FeedLines(200)]),
            [0x1B, 0x61, 0x7F, 0x1B, 0x61, 0x49]
        );
    }

    #[test]
    fn feed_dots_follow_the_motion_units() {
        assert!(bytes(&[Op::FeedDots(0)]).is_empty());
        assert_eq!(bytes(&[Op::FeedDots(200)]), [0x1B, 0x49, 0xC8]);
        let scaled = [
            Op::MotionUnits {
                horizontal: 203,
                vertical: 90,
            },
            Op::FeedDots(200),
        ];
        assert_eq!(bytes(&scaled), [0x1B, 0x49, 0xFF, 0x1B, 0x49, 0xC4]);
        let cleared = [
            Op::MotionUnits {
                horizontal: 203,
                vertical: 0,
            },
            Op::FeedDots(10),
        ];
        assert_eq!(bytes(&cleared), [0x1B, 0x49, 0x0A]);
    }

    #[test]
    fn feed_lines_with_a_custom_advance() {
        assert_eq!(
            bytes(&[Op::LineSpacing(48), Op::FeedLines(2)]),
            [0x1B, 0x49, 0x60]
        );
    }

    #[test]
    fn text_before_a_code_page_with_a_table_is_an_error() {
        let result = encode(&[Op::Init, Op::Text(String::from("a"))], &star_profile());
        assert!(matches!(result, Err(Error::Unsupported { .. })));
    }

    #[test]
    fn a_profile_with_another_dpi_is_an_error() {
        let mut profile = star_profile();
        profile.media.dpi = Some(300);
        match encode(&[Op::Init], &profile) {
            Err(Error::Unsupported { reason, .. }) => {
                assert_eq!(reason, "StarPRNT needs 203 dpi, got 300");
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }

    #[test]
    fn raster_pin() {
        let bitmap = Bitmap::from_data(16, 1, vec![0xFF, 0x01]).unwrap();
        assert_eq!(
            bytes(&[Op::Raster(bitmap)]),
            [
                0x1B, 0x1D, 0x53, 0x01, 0x02, 0x00, 0x01, 0x00, 0x00, 0xFF, 0x01,
            ]
        );
    }

    #[test]
    fn raster_limits_are_errors() {
        let zero_row = Bitmap::from_data(0, 1, Vec::new()).unwrap();
        assert_eq!(
            reason(&[Op::Raster(zero_row)]),
            "raster width of 0 bytes (1 to 128)"
        );
        let wide_row = Bitmap::from_data(1032, 1, vec![0; 129]).unwrap();
        assert_eq!(
            reason(&[Op::Raster(wide_row)]),
            "raster width of 129 bytes (1 to 128)"
        );
        let zero_rows = Bitmap::from_data(16, 0, Vec::new()).unwrap();
        assert_eq!(reason(&[Op::Raster(zero_rows)]), "raster height 0");
    }

    const MANUAL_RAW: [u8; 32] = [
        0x00, 0x00, 0x00, 0x00, 0x08, 0x00, 0x00, 0x80, 0x00, 0x08, 0x00, 0x00, 0x80, 0x00, 0x08,
        0x00, 0x00, 0x80, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        0xFF, 0xFF,
    ];

    #[test]
    fn the_manual_vector_decompresses() {
        let compressed = [
            0xFD, 0x00, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80,
            0x00, 0x08, 0xFF, 0x00, 0x00, 0x80, 0xF3, 0xFF,
        ];
        assert_eq!(
            decompress(&compressed, 32).expect("the stream decompresses"),
            MANUAL_RAW
        );
    }

    #[test]
    fn the_compressor_round_trips() {
        assert_eq!(
            decompress(&compress(&MANUAL_RAW), 32).expect("the stream decompresses"),
            MANUAL_RAW
        );
    }

    #[test]
    fn a_compressed_run_round_trips() {
        let raw = [
            0x11, 0x22, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x33, 0x44,
        ];
        assert_eq!(
            decompress(&compress(&raw), raw.len()).expect("the stream decompresses"),
            raw
        );
    }

    #[test]
    fn compressed_raster_uses_the_compressed_form() {
        let mut profile = star_profile();
        profile.caps.raster_compressed = true;
        let bitmap = Bitmap::from_data(16, 8, vec![0; 16]).unwrap();
        assert_eq!(
            encode(&[Op::Raster(bitmap)], &profile).unwrap(),
            [
                0x1B, 0x1D, 0x58, 0x01, 0x02, 0x00, 0x08, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0xF1,
                0x00,
            ]
        );
    }

    #[test]
    fn compressed_raster_falls_back_when_larger() {
        let mut profile = star_profile();
        profile.caps.raster_compressed = true;
        let data = [
            0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF, 0x00, 0xFF,
            0x00, 0xFF,
        ];
        let bitmap = Bitmap::from_data(16, 8, data.to_vec()).unwrap();
        let bytes = encode(&[Op::Raster(bitmap)], &profile).unwrap();
        assert_eq!(&bytes[..4], &[0x1B, 0x1D, 0x53, 0x01]);
    }

    #[test]
    fn compressed_raster_falls_back_over_800_rows() {
        let mut profile = star_profile();
        profile.caps.raster_compressed = true;
        let bitmap = Bitmap::from_data(8, 801, vec![0; 801]).unwrap();
        let bytes = encode(&[Op::Raster(bitmap)], &profile).unwrap();
        assert_eq!(&bytes[..4], &[0x1B, 0x1D, 0x53, 0x01]);
    }

    #[test]
    fn compressed_size_boundary_uses_raw_at_equal_size() {
        let mut profile = star_profile();
        profile.caps.raster_compressed = true;
        let six = Bitmap::from_data(8, 6, vec![0; 6]).unwrap();
        assert_eq!(
            &encode(&[Op::Raster(six)], &profile).unwrap()[..4],
            &[0x1B, 0x1D, 0x53, 0x01]
        );
        let seven = Bitmap::from_data(8, 7, vec![0; 7]).unwrap();
        assert_eq!(
            encode(&[Op::Raster(seven)], &profile).unwrap(),
            [
                0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x07, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0xFA,
                0x00,
            ]
        );
    }

    #[test]
    fn compressed_height_boundary_is_800() {
        let mut profile = star_profile();
        profile.caps.raster_compressed = true;
        let bitmap = Bitmap::from_data(8, 800, vec![0; 800]).unwrap();
        let bytes = encode(&[Op::Raster(bitmap)], &profile).unwrap();
        assert_eq!(
            &bytes[..13],
            &[
                0x1B, 0x1D, 0x58, 0x01, 0x01, 0x00, 0x20, 0x03, 0x0E, 0x00, 0x00, 0x00, 0x00
            ]
        );
    }

    #[test]
    fn a_profile_without_compression_keeps_the_raw_form() {
        let bitmap = Bitmap::from_data(16, 8, vec![0; 16]).unwrap();
        assert_eq!(
            &bytes(&[Op::Raster(bitmap)])[..4],
            &[0x1B, 0x1D, 0x53, 0x01]
        );
    }

    #[test]
    fn a_long_run_is_split_at_128() {
        assert_eq!(compress(&[0; 300]), [0x81, 0x00, 0x81, 0x00, 0xD5, 0x00]);
        assert_eq!(
            decompress(&compress(&[0; 300]), 300).expect("the stream decompresses"),
            [0; 300]
        );
    }

    #[test]
    fn a_long_literal_is_split_at_128() {
        let raw: Vec<u8> = (0..130).map(|i| i as u8).collect();
        let compressed = compress(&raw);
        assert_eq!(compressed[0], 0x7F);
        assert_eq!(&compressed[1..129], &raw[..128]);
        assert_eq!(compressed[129], 0x01);
        assert_eq!(&compressed[130..], &raw[128..]);
        assert_eq!(
            decompress(&compressed, raw.len()).expect("the stream decompresses"),
            raw
        );
    }

    #[test]
    fn compress_matches_the_manual_output() {
        let manual = [
            0xFD, 0x00, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80, 0x00, 0x08, 0xFF, 0x00, 0x02, 0x80,
            0x00, 0x08, 0xFF, 0x00, 0x00, 0x80, 0xF3, 0xFF,
        ];
        assert_eq!(compress(&MANUAL_RAW), manual);
    }

    #[test]
    fn qr_pin() {
        assert_eq!(
            bytes(&[Op::Qr {
                data: String::from("AB"),
                module: 6,
                ecc: Ecc::M,
            }]),
            [
                0x1B, 0x1D, 0x79, 0x53, 0x30, 0x02, 0x1B, 0x1D, 0x79, 0x53, 0x31, 0x01, 0x1B, 0x1D,
                0x79, 0x53, 0x32, 0x06, 0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x02, 0x00, 0x41,
                0x42, 0x1B, 0x1D, 0x79, 0x50,
            ]
        );
    }

    #[test]
    fn qr_ecc_bytes_pin_every_level() {
        for (ecc, byte) in [(Ecc::L, 0), (Ecc::M, 1), (Ecc::Q, 2), (Ecc::H, 3)] {
            let encoded = bytes(&[Op::Qr {
                data: String::from("AB"),
                module: 6,
                ecc,
            }]);
            assert_eq!(encoded[11], byte, "{ecc:?}");
        }
    }

    #[test]
    fn qr_limits_are_errors() {
        assert_eq!(
            reason(&[Op::Qr {
                data: String::from("AB"),
                module: 0,
                ecc: Ecc::M,
            }]),
            "QR module size 0"
        );
        assert_eq!(
            reason(&[Op::Qr {
                data: String::from("AB"),
                module: 9,
                ecc: Ecc::M,
            }]),
            "QR module size 9"
        );
        let mut profile = star_profile();
        profile.caps.max_qr_version = 9;
        assert_eq!(
            reason_on(
                &[Op::Qr {
                    data: "A".repeat(240),
                    module: 6,
                    ecc: Ecc::L,
                }],
                &profile
            ),
            "QR symbol version 10 on star-test"
        );
        assert_eq!(
            reason(&[Op::Qr {
                data: String::new(),
                module: 6,
                ecc: Ecc::L,
            }]),
            "QR payload is empty"
        );
        assert!(
            encode(
                &[Op::Qr {
                    data: "A".repeat(2953),
                    module: 6,
                    ecc: Ecc::L,
                }],
                &star_profile()
            )
            .is_ok(),
            "2953 bytes is exactly the ECC L capacity"
        );
        assert_eq!(
            reason(&[Op::Qr {
                data: "A".repeat(2954),
                module: 6,
                ecc: Ecc::L,
            }]),
            "QR payload of 2954 bytes"
        );
    }

    #[test]
    fn code_128_pin() {
        assert_eq!(
            star_barcode(BarcodeKind::Code128, "A%1", 80, Hri::Below),
            [
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, 0x25, 0x37, 0x41, 0x25, 0x30, 0x31, 0x1E,
            ]
        );
    }

    #[test]
    fn code128_set_c_bytes() {
        assert_eq!(
            star_barcode(BarcodeKind::Code128, "123456", 80, Hri::Below),
            [
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, 0x25, 0x38, b'1', b'2', b'3', b'4', b'5', b'6',
                0x1E
            ]
        );
    }

    #[test]
    fn barcode_symbology_codes() {
        assert_eq!(
            star_barcode(BarcodeKind::Upca, "03600029145", 80, Hri::None),
            [
                0x1B, 0x62, 0x01, 0x01, 0x02, 0x50, 0x30, 0x33, 0x36, 0x30, 0x30, 0x30, 0x32, 0x39,
                0x31, 0x34, 0x35, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode(BarcodeKind::Ean8, "9638507", 80, Hri::Below),
            [
                0x1B, 0x62, 0x02, 0x02, 0x02, 0x50, 0x39, 0x36, 0x33, 0x38, 0x35, 0x30, 0x37, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode(BarcodeKind::Ean13, "590123412345", 80, Hri::Below),
            [
                0x1B, 0x62, 0x03, 0x02, 0x02, 0x50, 0x35, 0x39, 0x30, 0x31, 0x32, 0x33, 0x34, 0x31,
                0x32, 0x33, 0x34, 0x35, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode(BarcodeKind::Code39, "ABC", 80, Hri::Below),
            [0x1B, 0x62, 0x04, 0x02, 0x02, 0x50, 0x41, 0x42, 0x43, 0x1E,]
        );
        assert_eq!(
            star_barcode(BarcodeKind::Itf, "1234", 80, Hri::Below),
            [
                0x1B, 0x62, 0x05, 0x02, 0x08, 0x50, 0x31, 0x32, 0x33, 0x34, 0x1E,
            ]
        );
    }

    #[test]
    fn barcode_module_selects_n3() {
        assert_eq!(
            star_barcode_module(BarcodeKind::Ean13, "590123412345", 80, Hri::Below, 2),
            [
                0x1B, 0x62, 0x03, 0x02, 0x01, 0x50, 0x35, 0x39, 0x30, 0x31, 0x32, 0x33, 0x34, 0x31,
                0x32, 0x33, 0x34, 0x35, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode_module(BarcodeKind::Ean13, "590123412345", 80, Hri::Below, 4),
            [
                0x1B, 0x62, 0x03, 0x02, 0x03, 0x50, 0x35, 0x39, 0x30, 0x31, 0x32, 0x33, 0x34, 0x31,
                0x32, 0x33, 0x34, 0x35, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode_module(BarcodeKind::Itf, "1234", 80, Hri::Below, 2),
            [
                0x1B, 0x62, 0x05, 0x02, 0x07, 0x50, 0x31, 0x32, 0x33, 0x34, 0x1E,
            ]
        );
        assert_eq!(
            star_barcode_module(BarcodeKind::Itf, "1234", 80, Hri::Below, 4),
            [
                0x1B, 0x62, 0x05, 0x02, 0x09, 0x50, 0x31, 0x32, 0x33, 0x34, 0x1E,
            ]
        );
        for module in [1u8, 5] {
            assert_eq!(
                reason(&[Op::Barcode {
                    kind: BarcodeKind::Ean13,
                    data: String::from("590123412345"),
                    height: 80,
                    hri: Hri::Below,
                    module,
                }]),
                format!("barcode module {module}")
            );
        }
    }

    #[test]
    fn itf_width_matches_the_star_mode() {
        let profile = star_profile();
        for digits in [2usize, 4, 10] {
            let data = "1".repeat(digits);
            let pairs = u16::try_from(digits / 2).unwrap();
            let width = (6 * 3 + 4 * 9) * pairs + 6 * 3 + 9;
            assert_eq!(width, barcode_width(BarcodeKind::Itf, &data, 3, &profile));
        }
    }

    #[test]
    fn barcode_limits_are_errors() {
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: String::from("590123412345"),
                height: 0,
                hri: Hri::Below,
                module: 3,
            }]),
            "barcode height 0"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: String::from("590123412345"),
                height: 80,
                hri: Hri::Above,
                module: 3,
            }]),
            "barcode text above the bars"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: String::from("590123412345"),
                height: 80,
                hri: Hri::Both,
                module: 3,
            }]),
            "barcode text above the bars"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: String::from("59012341234é"),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            "non-ASCII barcode data \"59012341234é\""
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Ean13,
                data: String::from("59012341234\u{1E}"),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            "barcode data contains RS"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Code128,
                data: String::from("A\n"),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            "barcode data contains a control character"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Code128,
                data: String::from("A\u{7f}"),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            "barcode data contains a control character"
        );
        assert_eq!(
            reason(&[Op::Barcode {
                kind: BarcodeKind::Itf,
                data: String::from("123"),
                height: 80,
                hri: Hri::Below,
                module: 3,
            }]),
            "ITF needs an even number of digits, got 3"
        );
    }

    #[test]
    fn cut_pins() {
        assert_eq!(bytes(&[Op::Cut(CutMode::Full)]), [0x1B, 0x64, 0x02]);
        assert_eq!(bytes(&[Op::Cut(CutMode::Partial)]), [0x1B, 0x64, 0x03]);
    }

    #[test]
    fn tear_off_feeds_to_the_tear_bar() {
        let mut profile = star_profile();
        profile.caps.tear_bar = true;
        assert_eq!(
            encode(&[Op::TearOff], &profile).unwrap(),
            [0x1B, 0x64, 0x74]
        );
    }

    #[test]
    fn tear_off_needs_the_capability() {
        assert_eq!(reason(&[Op::TearOff]), "tear bar feed on star-test");
    }

    #[test]
    fn drawer_pins() {
        assert_eq!(
            bytes(&[Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500,
            }]),
            [0x1B, 0x07, 0x0A, 0x32, 0x07]
        );
        assert_eq!(
            bytes(&[Op::Drawer {
                pin: 5,
                on_ms: 100,
                off_ms: 500,
            }]),
            [0x1B, 0x07, 0x0A, 0x32, 0x1A]
        );
    }

    #[test]
    fn drawer_limits_are_errors() {
        assert_eq!(
            reason(&[Op::Drawer {
                pin: 3,
                on_ms: 100,
                off_ms: 500,
            }]),
            "drawer pin 3"
        );
        for (on_ms, off_ms, ms) in [(0, 500, 0), (105, 500, 105), (100, 1280, 1280)] {
            assert_eq!(
                reason(&[Op::Drawer {
                    pin: 2,
                    on_ms,
                    off_ms
                }]),
                format!("drawer pulse of {ms} ms (must be a multiple of 10, from 10 to 1270)")
            );
        }
    }

    #[test]
    fn missing_capabilities_are_errors() {
        let mut profile = star_profile();
        profile.caps.qr = false;
        assert_eq!(
            reason_on(
                &[Op::Qr {
                    data: String::from("AB"),
                    module: 6,
                    ecc: Ecc::M,
                }],
                &profile
            ),
            "native QR codes on star-test"
        );

        let mut profile = star_profile();
        profile.caps.barcode_b = false;
        assert_eq!(
            reason_on(
                &[Op::Barcode {
                    kind: BarcodeKind::Ean13,
                    data: String::from("590123412345"),
                    height: 80,
                    hri: Hri::Below,
                    module: 3,
                }],
                &profile
            ),
            "native barcodes on star-test"
        );

        let mut profile = star_profile();
        profile.caps.bit_image_raster = false;
        let bitmap = Bitmap::from_data(16, 1, vec![0xFF, 0x01]).unwrap();
        assert_eq!(
            reason_on(&[Op::Raster(bitmap)], &profile),
            "raster images on star-test"
        );

        let mut profile = star_profile();
        profile.caps.cut_full = false;
        assert_eq!(
            reason_on(&[Op::Cut(CutMode::Full)], &profile),
            "Full cut on star-test"
        );

        let mut profile = star_profile();
        profile.caps.cut_partial = false;
        assert_eq!(
            reason_on(&[Op::Cut(CutMode::Partial)], &profile),
            "Partial cut on star-test"
        );

        let mut profile = star_profile();
        profile.caps.pulse_standard = false;
        assert_eq!(
            reason_on(
                &[Op::Drawer {
                    pin: 2,
                    on_ms: 100,
                    off_ms: 500,
                }],
                &profile
            ),
            "cash drawer on star-test"
        );
    }

    #[test]
    fn size_limits_are_errors() {
        assert_eq!(
            reason(&[Op::Size {
                width: 0,
                height: 1
            }]),
            "character size 0×1"
        );
        assert_eq!(
            reason(&[Op::Size {
                width: 7,
                height: 1
            }]),
            "character size 7×1"
        );
        let mut profile = star_profile();
        profile.caps.max_magnification = 3;
        assert_eq!(
            reason_on(
                &[Op::Size {
                    width: 4,
                    height: 1
                }],
                &profile
            ),
            "character size 4×1"
        );

        // StarPRNT rejects more than 6x even when the profile allows 8.
        let mut profile = star_profile();
        profile.caps.max_magnification = 8;
        assert_eq!(
            reason_on(
                &[Op::Size {
                    width: 7,
                    height: 1
                }],
                &profile
            ),
            "character size 7×1"
        );
        assert_eq!(
            encode(
                &[Op::Size {
                    width: 6,
                    height: 1
                }],
                &profile
            )
            .unwrap(),
            [0x1B, 0x69, 0x00, 0x05]
        );
    }
}
