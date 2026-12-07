#![allow(dead_code)]

use slipkit_core::layout::TextStyle;
use slipkit_core::protocol::Bitmap;

/// Renders a bitmap as text, one line per row, with `#` for black dots.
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

/// A text style with the given magnification and default settings.
pub fn style(size: [u8; 2]) -> TextStyle {
    TextStyle {
        size,
        overflow: None,
        ..TextStyle::default()
    }
}

/// Expands a bitmap with white padding and scans it for the given formats.
///
/// The bitmap's black dots become 0, white dots become 255, and 40 white dots
/// surround every side so a decoder finds the symbol's edges.
pub fn scan_bitmap(
    bitmap: &Bitmap,
    formats: &[rxing::BarcodeFormat],
) -> Result<String, rxing::Exceptions> {
    let (luma, width, height) = padded_luma(
        u32::from(bitmap.width()),
        u32::from(bitmap.height()),
        |x, y| bitmap.get(x as u16, y as u16),
    );
    decode_luma(&luma, width, height, formats)
}

/// Decodes a PNG with white padding and returns the scanned text.
pub fn scan_png(png: &[u8], formats: &[rxing::BarcodeFormat]) -> Result<String, String> {
    let image = image::load_from_memory(png).map_err(|error| error.to_string())?;
    let luma = image.to_luma8();
    let (padded, width, height) = padded_luma(luma.width(), luma.height(), |x, y| {
        luma.get_pixel(x, y).0[0] < 128
    });
    decode_luma(&padded, width, height, formats).map_err(|error| error.to_string())
}

/// Width of the white border around a scanned symbol, in dots.
const PADDING: u32 = 40;

/// Copies a grayscale picture into a white padded buffer.
fn padded_luma(width: u32, height: u32, black: impl Fn(u32, u32) -> bool) -> (Vec<u8>, u32, u32) {
    let padded_width = width + PADDING * 2;
    let padded_height = height + PADDING * 2;
    let mut luma = vec![255u8; (padded_width * padded_height) as usize];
    for y in 0..height {
        for x in 0..width {
            if black(x, y) {
                luma[((y + PADDING) * padded_width + x + PADDING) as usize] = 0;
            }
        }
    }
    (luma, padded_width, padded_height)
}

/// Runs the multi-format reader over a padded luma buffer.
fn decode_luma(
    luma: &[u8],
    width: u32,
    height: u32,
    formats: &[rxing::BarcodeFormat],
) -> Result<String, rxing::Exceptions> {
    use rxing::{BinaryBitmap, DecodeHints, MultiFormatReader, Reader};

    let source = rxing::Luma8Source::new_with_slice(luma, width, height)?;
    let mut bitmap = BinaryBitmap::new(rxing::common::HybridBinarizer::new(source));
    let hints = DecodeHints {
        PossibleFormats: Some(formats.iter().copied().collect()),
        TryHarder: Some(true),
        ..DecodeHints::default()
    };
    let mut reader = MultiFormatReader::default();
    let result = reader.decode_with_hints(&mut bitmap, &hints)?;
    Ok(result.getText().to_string())
}
