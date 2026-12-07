//! QR and barcode symbol drawing.

use rxing::common::BitMatrix;
use rxing::{BarcodeFormat, EncodeHintValue, EncodeHints, MultiFormatWriter, Writer};
use slipkit_core::barcode::{Code128Set, code128_set, wide_element};
use slipkit_core::layout::TextStyle;
use slipkit_core::model::{BarcodeKind, Ecc, Font, Hri};
use slipkit_core::profile::{Profile, Protocol};
use slipkit_core::protocol::Bitmap;

use crate::Error;
use crate::geometry::{Point, Size, fill_rect};

use super::{Painter, dot};

/// The QR module sizes a printer accepts.
const QR_MODULES: std::ops::RangeInclusive<u8> = 1..=16;

/// The 43 data characters of Code 39, in the order of [`CODE39_ENCODINGS`].
const CODE39_ALPHABET: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%";

/// Nine-element Code 39 patterns, most significant element first.
///
/// A set bit is a wide element, a clear bit a narrow one. Bars sit at even
/// element indices and spaces at odd ones.
const CODE39_ENCODINGS: [u32; 43] = [
    0x034, 0x121, 0x061, 0x160, 0x031, 0x130, 0x070, 0x025, 0x124, 0x064, 0x109, 0x049, 0x148,
    0x019, 0x118, 0x058, 0x00D, 0x10C, 0x04C, 0x01C, 0x103, 0x043, 0x142, 0x013, 0x112, 0x052,
    0x007, 0x106, 0x046, 0x016, 0x181, 0x0C1, 0x1C0, 0x091, 0x190, 0x0D0, 0x085, 0x184, 0x0C4,
    0x0A8, 0x0A2, 0x08A, 0x02A,
];

/// The Code 39 start and stop pattern.
const CODE39_ASTERISK: u32 = 0x094;

/// The 10 interleaved 2 of 5 digit patterns, one bit per element.
///
/// The most significant of five bits is the first element. A set bit is a wide
/// element, a clear bit a narrow one. One pattern carries the bars of a digit
/// and the other the spaces of the next digit.
const ITF_PATTERNS: [u8; 10] = [0x06, 0x11, 0x09, 0x18, 0x05, 0x14, 0x0C, 0x03, 0x12, 0x0A];

/// A barcode to draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarcodeSpec<'a> {
    /// Symbology to draw.
    pub kind: BarcodeKind,
    /// Payload the bars encode.
    pub data: &'a str,
    /// Bar height in dots, from 1 to 255.
    pub height: u8,
    /// Where the human-readable text goes.
    pub hri: Hri,
    /// Module width in dots, from 2 to 6 on ESC/POS and 2 to 4 on StarPRNT.
    pub module: u8,
}

/// Encodes a QR symbol and returns its module matrix.
///
/// The matrix has no quiet zone. Each matrix dot is one module.
pub(crate) fn qr_matrix(data: &str, ecc: Ecc) -> Result<BitMatrix, Error> {
    let level = match ecc {
        Ecc::L => "L",
        Ecc::M => "M",
        Ecc::Q => "Q",
        Ecc::H => "H",
    };
    // The printer stores UTF-8 bytes, while rxing reads an ISO-8859-1 string.
    // Mapping each byte to the character with the same value keeps the symbol
    // identical to the bytes the printer receives and adds no ECI segment.
    let payload: String = data.bytes().map(char::from).collect();
    let hints = EncodeHints::default()
        .with(EncodeHintValue::Margin(String::from("0")))
        .with(EncodeHintValue::ErrorCorrection(String::from(level)));
    MultiFormatWriter
        .encode_with_hints(&payload, &BarcodeFormat::QR_CODE, 0, 0, &hints)
        .map_err(|error| Error::Symbol(error.to_string()))
}

impl Painter {
    /// Draws a QR symbol.
    ///
    /// Each module is `module` dots square. The symbol has no quiet zone, so
    /// the drawn size is the matrix side times `module`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Symbol`] when `module` is outside 1 to 16, when the
    /// payload is empty, or when the encoder rejects the payload.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::model::Ecc;
    /// use slipkit_core::protocol::Bitmap;
    /// use slipkit_render::{Painter, Point};
    ///
    /// # let Ok(painter) = Painter::new() else { return };
    /// let mut bitmap = Bitmap::new(64, 64).unwrap();
    /// let size = painter
    ///     .draw_qr(&mut bitmap, "https://example.com", 2, Ecc::M, Point { x: 4, y: 4 })
    ///     .unwrap();
    /// assert_eq!(size.width, size.height);
    /// ```
    pub fn draw_qr(
        &self,
        target: &mut Bitmap,
        data: &str,
        module: u8,
        ecc: Ecc,
        at: Point,
    ) -> Result<Size, Error> {
        if !QR_MODULES.contains(&module) {
            return Err(Error::Symbol(String::from(
                "qr module must be from 1 to 16",
            )));
        }
        let matrix = qr_matrix(data, ecc)?;
        let side = matrix.width();
        let scale = u32::from(module);
        let block = Size {
            width: scale,
            height: scale,
        };
        for y in 0..side {
            for x in 0..side {
                if matrix.get(x, y) {
                    let origin = Point {
                        x: dot(i64::from(at.x) + i64::from(x * scale)),
                        y: dot(i64::from(at.y) + i64::from(y * scale)),
                    };
                    fill_rect(target, origin, block);
                }
            }
        }
        Ok(Size {
            width: side * scale,
            height: side * scale,
        })
    }

    /// Draws a barcode symbol and its human-readable text.
    ///
    /// Every module is `module` dots wide. Code 39 and ITF use a narrow
    /// element of `module` dots and the wide element the profile's protocol and
    /// vendor call for. The human-readable text uses font A at normal size and
    /// is centered on the symbol. For EAN-13, EAN-8 and UPC-A given without a
    /// check digit, the text includes the computed digit.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Symbol`] when the height is zero, when the module is
    /// outside 2 to 6 on ESC/POS or 2 to 4 on StarPRNT, when the payload does
    /// not fit the symbology, or when a Code 39 payload contains a character
    /// outside its alphabet.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::model::{BarcodeKind, Hri};
    /// use slipkit_core::profile::by_id;
    /// use slipkit_core::protocol::Bitmap;
    /// use slipkit_render::{BarcodeSpec, Painter, Point};
    ///
    /// # let Ok(painter) = Painter::new() else { return };
    /// let profile = by_id("generic-80mm").unwrap();
    /// let spec = BarcodeSpec {
    ///     kind: BarcodeKind::Code128,
    ///     data: "ABC-123",
    ///     height: 80,
    ///     hri: Hri::Below,
    ///     module: 3,
    /// };
    /// let mut bitmap = Bitmap::new(400, 128).unwrap();
    /// let size = painter
    ///     .draw_barcode(&mut bitmap, &spec, &profile, Point { x: 0, y: 0 })
    ///     .unwrap();
    /// assert_eq!(size.height, 104);
    /// ```
    pub fn draw_barcode(
        &self,
        target: &mut Bitmap,
        spec: &BarcodeSpec<'_>,
        profile: &Profile,
        at: Point,
    ) -> Result<Size, Error> {
        let (matrix, scale) = barcode_matrix(spec, profile)?;
        let bars_width = matrix.width() * scale;
        let bars_height = u32::from(spec.height);
        let cell_height = u32::from(profile.cell(Font::A).height);
        let text = hri_text(spec.kind, spec.data);
        let style = TextStyle {
            font: Font::A,
            size: [1, 1],
            overflow: None,
            ..TextStyle::default()
        };
        let text_size = self.measure_cell_text(&text, &style, profile);
        let above = matches!(spec.hri, Hri::Above | Hri::Both);
        let below = matches!(spec.hri, Hri::Below | Hri::Both);
        let rows = u32::from(above) + u32::from(below);
        let text_x =
            dot(i64::from(at.x) + (i64::from(bars_width) - i64::from(text_size.width)) / 2);
        let mut bars_y = i64::from(at.y);
        if above {
            self.draw_cell_text(target, &text, &style, profile, Point { x: text_x, y: at.y });
            bars_y += i64::from(cell_height);
        }
        for x in 0..matrix.width() {
            if matrix.get(x, 0) {
                let origin = Point {
                    x: dot(i64::from(at.x) + i64::from(x * scale)),
                    y: dot(bars_y),
                };
                let bar = Size {
                    width: scale,
                    height: bars_height,
                };
                fill_rect(target, origin, bar);
            }
        }
        if below {
            let y = dot(bars_y + i64::from(bars_height));
            self.draw_cell_text(target, &text, &style, profile, Point { x: text_x, y });
        }
        Ok(Size {
            width: bars_width,
            height: bars_height + rows * cell_height,
        })
    }
}

/// Encodes a barcode into a matrix and the dot size of one matrix cell.
///
/// Code 39 and ITF produce one cell per printed dot, so their scale is 1. EAN,
/// UPC and Code 128 produce one cell per module, so their scale is the module
/// width.
pub(crate) fn barcode_matrix(
    spec: &BarcodeSpec<'_>,
    profile: &Profile,
) -> Result<(BitMatrix, u32), Error> {
    let modules = match profile.protocol {
        Protocol::StarPrnt => 2..=4,
        _ => 2..=6,
    };
    if !modules.contains(&spec.module) {
        return Err(Error::Symbol(format!(
            "barcode module {} is outside {} to {}",
            spec.module,
            modules.start(),
            modules.end()
        )));
    }
    if spec.height == 0 {
        return Err(Error::Symbol(String::from(
            "barcode height must be from 1 to 255",
        )));
    }
    match spec.kind {
        BarcodeKind::Code39 => Ok((code39_matrix(spec.data, spec.module, profile)?, 1)),
        BarcodeKind::Itf => Ok((itf_matrix(spec.data, spec.module, profile)?, 1)),
        kind => {
            let format = match kind {
                BarcodeKind::Code128 => BarcodeFormat::CODE_128,
                BarcodeKind::Ean13 => BarcodeFormat::EAN_13,
                BarcodeKind::Ean8 => BarcodeFormat::EAN_8,
                BarcodeKind::Upca => BarcodeFormat::UPC_A,
                _ => {
                    return Err(Error::Symbol(format!("unsupported barcode kind: {kind:?}")));
                }
            };
            let mut hints = EncodeHints::default().with(EncodeHintValue::Margin(String::from("0")));
            if kind == BarcodeKind::Code128 {
                let set = match code128_set(spec.data) {
                    Code128Set::C => "C",
                    Code128Set::B => "B",
                };
                hints = hints.with(EncodeHintValue::ForceCodeSet(String::from(set)));
            }
            let matrix = MultiFormatWriter
                .encode_with_hints(spec.data, &format, 0, 1, &hints)
                .map_err(|error| Error::Symbol(error.to_string()))?;
            Ok((matrix, u32::from(spec.module)))
        }
    }
}

/// Strips one surrounding `*` pair from a Code 39 payload.
fn code39_data(data: &str) -> &str {
    data.strip_prefix('*')
        .and_then(|inner| inner.strip_suffix('*'))
        .unwrap_or(data)
}

/// Encodes a Code 39 payload as a one-row dot matrix.
fn code39_matrix(data: &str, module: u8, profile: &Profile) -> Result<BitMatrix, Error> {
    let data = code39_data(data);
    if data.is_empty() {
        return Err(Error::Symbol(String::from(
            "code 39 needs at least one character",
        )));
    }
    let narrow = u32::from(module);
    let wide =
        u32::from(wide_element(module, profile).ok_or_else(|| {
            Error::Symbol(format!("code 39 has no wide element at module {module}"))
        })?);
    let mut modules = Vec::with_capacity(16 * (data.chars().count() + 2));
    let mut symbols = Vec::with_capacity(data.chars().count() + 2);
    symbols.push(CODE39_ASTERISK);
    for ch in data.chars() {
        symbols.push(code39_pattern(ch)?);
    }
    symbols.push(CODE39_ASTERISK);
    for (index, encoding) in symbols.into_iter().enumerate() {
        if index > 0 {
            // One narrow gap between characters.
            let start = modules.len();
            modules.resize(start + narrow as usize, false);
        }
        for element in 0..9 {
            let is_wide = encoding & (1 << (8 - element)) != 0;
            let bar = element % 2 == 0;
            let width = if is_wide { wide } else { narrow };
            let start = modules.len();
            modules.resize(start + width as usize, bar);
        }
    }
    dot_matrix(&modules)
}

/// Encodes an ITF payload as a one-row dot matrix.
fn itf_matrix(data: &str, module: u8, profile: &Profile) -> Result<BitMatrix, Error> {
    let digits = data.as_bytes();
    if digits.len() < 2 || !digits.len().is_multiple_of(2) || !digits.iter().all(u8::is_ascii_digit)
    {
        return Err(Error::Symbol(String::from(
            "interleaved 2 of 5 needs an even number of digits",
        )));
    }
    let narrow = u32::from(module);
    let wide = u32::from(wide_element(module, profile).ok_or_else(|| {
        Error::Symbol(format!(
            "interleaved 2 of 5 has no wide element at module {module}"
        ))
    })?);
    let mut modules = Vec::with_capacity(digits.len() * 32 + 16);
    // START: four narrow elements, bar and space alternating.
    for element in 0..4 {
        let start = modules.len();
        modules.resize(start + narrow as usize, element % 2 == 0);
    }
    for pair in digits.as_chunks::<2>().0 {
        let bars = ITF_PATTERNS[usize::from(pair[0] - b'0')];
        let spaces = ITF_PATTERNS[usize::from(pair[1] - b'0')];
        for element in 0..5 {
            let bit = 1 << (4 - element);
            let bar_width = if bars & bit != 0 { wide } else { narrow };
            let start = modules.len();
            modules.resize(start + bar_width as usize, true);
            let space_width = if spaces & bit != 0 { wide } else { narrow };
            let start = modules.len();
            modules.resize(start + space_width as usize, false);
        }
    }
    // END: one wide bar and two narrow elements.
    let start = modules.len();
    modules.resize(start + wide as usize, true);
    let start = modules.len();
    modules.resize(start + narrow as usize, false);
    let start = modules.len();
    modules.resize(start + narrow as usize, true);
    dot_matrix(&modules)
}

/// Builds a one-row matrix from one flag per printed dot.
fn dot_matrix(modules: &[bool]) -> Result<BitMatrix, Error> {
    let mut matrix = BitMatrix::new(u32::try_from(modules.len()).unwrap_or(u32::MAX), 1)
        .map_err(|error| Error::Symbol(error.to_string()))?;
    for (x, black) in modules.iter().enumerate() {
        if *black {
            matrix.set(x as u32, 0);
        }
    }
    Ok(matrix)
}

/// Returns the Code 39 pattern of one data character.
fn code39_pattern(ch: char) -> Result<u32, Error> {
    CODE39_ALPHABET
        .find(ch)
        .and_then(|index| CODE39_ENCODINGS.get(index).copied())
        .ok_or_else(|| Error::Symbol(format!("code 39 cannot encode {ch:?}")))
}

/// Returns the human-readable text of a barcode.
fn hri_text(kind: BarcodeKind, data: &str) -> String {
    let expected = match kind {
        BarcodeKind::Ean13 => 12,
        BarcodeKind::Ean8 => 7,
        BarcodeKind::Upca => 11,
        _ => 0,
    };
    if expected > 0
        && data.chars().count() == expected
        && let Some(check) = check_digit(data)
    {
        let mut text = String::from(data);
        text.push(char::from(b'0' + check));
        return text;
    }
    match kind {
        BarcodeKind::Code39 => String::from(code39_data(data)),
        _ => String::from(data),
    }
}

/// Computes the GS1 mod-10 check digit of a digit string.
fn check_digit(digits: &str) -> Option<u8> {
    let mut sum = 0u32;
    for (index, ch) in digits.chars().rev().enumerate() {
        let digit = ch.to_digit(10)?;
        sum += digit * if index % 2 == 0 { 3 } else { 1 };
    }
    Some(((10 - sum % 10) % 10) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_without_a_wide_element_is_an_error() {
        let profile = slipkit_core::profile::by_id("TM-T20III").unwrap();
        for result in [
            code39_matrix("AB", 1, &profile),
            itf_matrix("1234", 1, &profile),
        ] {
            assert!(matches!(result, Err(Error::Symbol(_))));
        }
    }

    #[test]
    fn check_digit_matches_gs1_examples() {
        assert_eq!(
            hri_text(BarcodeKind::Ean13, "590123412345"),
            "5901234123457"
        );
        assert_eq!(hri_text(BarcodeKind::Ean8, "9638507"), "96385074");
        assert_eq!(hri_text(BarcodeKind::Upca, "12345678901"), "123456789012");
    }

    #[test]
    fn full_length_payloads_keep_their_digits() {
        assert_eq!(
            hri_text(BarcodeKind::Ean13, "5901234123457"),
            "5901234123457"
        );
        assert_eq!(hri_text(BarcodeKind::Ean8, "96385074"), "96385074");
        assert_eq!(hri_text(BarcodeKind::Upca, "123456789012"), "123456789012");
    }
}
