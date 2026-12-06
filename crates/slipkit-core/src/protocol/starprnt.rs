//! Star Micronics StarPRNT.
//!
//! Command reference: StarPRNT Command Specifications Rev 4.01.
//!
//! The module has an encoder only. Byte streams are not decoded back into
//! operations.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use super::Op;
use super::escpos::align_byte;
use crate::Error;
use crate::codepage;
use crate::model::Font;
use crate::profile::Profile;

const ESC: u8 = 0x1B;
const GS: u8 = 0x1D;
const RS: u8 = 0x1E;
/// Cash drawer pulse for device 1.
#[allow(dead_code)]
const BEL: u8 = 0x07;
/// Cash drawer pulse for device 2.
#[allow(dead_code)]
const SUB: u8 = 0x1A;
const LF: u8 = 0x0A;

/// Serializes operations to StarPRNT bytes for `profile`.
///
/// The encoder needs a 203 dpi profile, because `ESC I` counts eighths of a
/// millimeter and one dot is 1/8 mm at 8 dots per millimeter.
///
/// # Errors
///
/// Returns [`Error::Unsupported`] when the profile resolution is not 203 dpi,
/// when a character size or a line spacing does not fit its command, when text
/// cannot be printed in the selected code page (the table that maps bytes to
/// characters on the printer), or when an operation needs a capability the
/// profile does not report.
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
                let limit = profile.max_magnification().min(6);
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
            Op::Raster(_) => return Err(unsupported(format!("raster images on {}", profile.id))),
            Op::Qr { .. } => return Err(unsupported(format!("native QR codes on {}", profile.id))),
            Op::Barcode { .. } => {
                return Err(unsupported(format!("native barcodes on {}", profile.id)));
            }
            Op::Cut(mode) => return Err(unsupported(format!("{mode:?} cut on {}", profile.id))),
            Op::Drawer { .. } => return Err(unsupported(format!("cash drawer on {}", profile.id))),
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

fn unsupported(what: String) -> Error {
    Error::Unsupported(what)
}

#[cfg(test)]
mod tests {
    use super::encode;
    use crate::Error;
    use crate::model::{Font, TextAlign};
    use crate::profile::{
        Capabilities, CodePageSlot, Media, MediaKind, PrinterFont, Profile, Protocol,
    };
    use crate::protocol::Op;
    use alloc::string::String;
    use alloc::vec;
    use alloc::vec::Vec;

    fn star_profile() -> Profile {
        Profile {
            id: String::from("star-test"),
            name: String::from("Star test"),
            vendor: String::from("Star"),
            notes: String::new(),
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
        assert!(matches!(result, Err(Error::Unsupported(_))));
    }

    #[test]
    fn a_profile_with_another_dpi_is_an_error() {
        let mut profile = star_profile();
        profile.media.dpi = Some(300);
        match encode(&[Op::Init], &profile) {
            Err(Error::Unsupported(reason)) => {
                assert_eq!(reason, "StarPRNT needs 203 dpi, got 300");
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }
}
