//! Protocol-neutral print operations and the printer command languages that
//! serialize them.
//!
//! [`escpos`] and [`starprnt`] have an encoder and a decoder. Encoding turns
//! operations into printer bytes. Decoding the encoded bytes gives the
//! operations back, with adjacent text joined into one [`Op::Text`] and empty
//! text dropped. For ESC/POS the round trip holds over the same command
//! definitions; for StarPRNT it holds after the encoder folds line spacing
//! and motion units into the feed commands and drops the operations that only
//! set state. [`Op::Unknown`] is the exception in both: its raw bytes may
//! decode as known commands. Decoders rebuild operations from printer bytes,
//! so a caller can inspect or preview the output.

pub mod escpos;
pub mod starprnt;

use alloc::string::String;
use alloc::vec::Vec;

use crate::Error;
use crate::model::{BarcodeKind, CutMode, Ecc, Font, Hri, TextAlign};
use crate::profile::{Profile, Protocol};

/// Encodes operations as printer bytes for `profile`.
///
/// Selects the encoder for the profile's protocol. [`escpos`] and [`starprnt`]
/// describe their own command coverage.
///
/// # Errors
///
/// Returns the errors of the selected encoder. Both encoders return
/// [`Error::Unsupported`] when an operation needs a capability the profile does
/// not report or a value does not fit its command. The StarPRNT encoder also
/// needs a 203 dpi profile.
pub fn encode(ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    match profile.protocol {
        Protocol::EscPos => escpos::encode(ops, profile),
        Protocol::StarPrnt => starprnt::encode(ops, profile),
    }
}

/// Reconstructs operations from printer bytes for `profile`.
///
/// Selects the decoder for the profile's protocol. The protocol modules
/// describe their own command coverage.
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::{Protocol, generic};
/// use slipkit_core::protocol::{Op, encode, decode};
///
/// let printer = generic(576, Protocol::StarPrnt)?;
/// let bytes = encode(&[Op::Init], &printer)?;
/// assert_eq!(decode(&bytes, &printer).first(), Some(&Op::Init));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn decode(bytes: &[u8], profile: &Profile) -> Vec<Op> {
    match profile.protocol {
        Protocol::EscPos => escpos::decode(bytes, profile),
        Protocol::StarPrnt => starprnt::decode(bytes, profile),
    }
}

/// One contiguous run of bytes a decoder did not understand.
///
/// Runs are exact byte ranges of the decoded stream. A decoder that merges two
/// runs into one [`Op::Unknown`] across a command that produces no operation
/// still reports one span per run, so a caller can show each run at its true
/// offset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownSpan {
    /// Byte offset of the run in the decoded stream.
    pub at: usize,
    /// The bytes, verbatim.
    pub bytes: Vec<u8>,
}

/// Printer bytes as operations, with the runs the decoder did not understand.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decoded {
    /// The operations [`decode`] returns.
    pub ops: Vec<Op>,
    /// One entry per contiguous run of unknown bytes, in stream order.
    ///
    /// A merged [`Op::Unknown`] can map to several spans.
    pub unknown: Vec<UnknownSpan>,
}

/// Reconstructs operations and the unknown byte runs from printer bytes.
///
/// Selects the decoder for the profile's protocol. The operations are the same
/// as [`decode`] returns. The spans split every run at a byte the decoded
/// stream does not account for, such as a command that only sets state.
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::{Protocol, generic};
/// use slipkit_core::protocol::decode_with_unknown;
///
/// let printer = generic(576, Protocol::EscPos)?;
/// let decoded = decode_with_unknown(&[0x1B, 0x69, 0x1D, 0x68, 0x32, 0x1B, 0x69], &printer);
/// assert_eq!(decoded.unknown.len(), 2);
/// assert_eq!(decoded.unknown[0].at, 0);
/// assert_eq!(decoded.unknown[1].at, 5);
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn decode_with_unknown(bytes: &[u8], profile: &Profile) -> Decoded {
    match profile.protocol {
        Protocol::EscPos => escpos::decode_with_unknown(bytes, profile),
        Protocol::StarPrnt => starprnt::decode_with_unknown(bytes, profile),
    }
}

/// One print operation.
///
/// Lowering produces these from a laid-out document. Encoders turn them into
/// printer bytes, and decoders reconstruct them.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Op {
    /// Resets the printer to its power-on state.
    Init,
    /// Selects or cancels multi-byte (Kanji) character mode.
    ///
    /// `true` enables multi-byte mode and `false` cancels it. Lowering sends
    /// `false` after [`Op::Init`] so single-byte text is not read as half a
    /// double-byte character. Printers without multi-byte support ignore the
    /// command.
    KanjiMode(bool),
    /// Selects an international character set for bytes 0x23 to 0x7E.
    ///
    /// The set replaces the national glyphs those bytes print. Lowering sends
    /// `0` (USA) after [`Op::Init`] so the profile's single-byte code pages
    /// map as their tables say.
    InternationalCharacterSet(u8),
    /// Sets the size of one motion unit.
    ///
    /// A motion unit is the smallest movement the printer can command. It
    /// advances the paper and also positions the print head. This operation
    /// sets one unit to `1/horizontal` and `1/vertical` inch. Lowering emits
    /// the profile dpi after [`Op::Init`], so one unit equals one dot. A value
    /// of `0` restores the printer's default unit for that axis.
    MotionUnits {
        /// Horizontal resolution in dots per inch.
        horizontal: u8,
        /// Vertical resolution in dots per inch.
        vertical: u8,
    },
    /// Turns bold on or off.
    Bold(bool),
    /// Turns underline on or off.
    Underline(bool),
    /// Turns white-on-black on or off.
    Invert(bool),
    /// Sets character magnification.
    ///
    /// Values start at 1. A printer profile reports the largest magnification
    /// its printer accepts.
    Size {
        /// Horizontal magnification.
        width: u8,
        /// Vertical magnification.
        height: u8,
    },
    /// Selects a printer font.
    Font(Font),
    /// Sets justification for the following lines.
    Align(TextAlign),
    /// Sets the line advance to `n` motion units.
    ///
    /// `n` is 0 to 255. Character size does not change the line advance, so
    /// magnified text needs this. After [`Op::MotionUnits`] with the profile
    /// dpi, one unit is one dot.
    LineSpacing(u8),
    /// Restores the printer's default line advance.
    LineSpacingDefault,
    /// Switches to the code page in a printer slot.
    CodePage(u8),
    /// Printable text in the current code page. Never contains line breaks.
    Text(String),
    /// Prints the buffered line and advances one line.
    LineFeed,
    /// Prints the buffered line and advances `n` lines.
    FeedLines(u8),
    /// Advances the paper by `n` motion units.
    ///
    /// `n` is 0 to 255. After [`Op::MotionUnits`] with the profile dpi, one
    /// unit is one dot.
    FeedDots(u8),
    /// Prints a black-and-white image.
    Raster(Bitmap),
    /// Prints a QR code natively.
    Qr {
        /// Encoded payload.
        data: String,
        /// Module size in dots.
        module: u8,
        /// Error correction level.
        ecc: Ecc,
    },
    /// Prints a barcode natively.
    Barcode {
        /// Symbology.
        kind: BarcodeKind,
        /// Encoded payload.
        data: String,
        /// Bar height in dots.
        height: u8,
        /// Human-readable text position.
        hri: Hri,
        /// Module width in dots.
        ///
        /// The protocol accepts 2 to 6 on ESC/POS and 2 to 4 on StarPRNT.
        module: u8,
    },
    /// Cuts the paper.
    ///
    /// StarPRNT feeds the paper to the printer's cutting position first.
    /// An ESC/POS profile whose cut command feeds to the cutter cuts after
    /// that feed; the other ESC/POS profiles cut at the current position.
    ///
    /// The encoder returns [`Error::Unsupported`] when the profile does not
    /// report the requested mode. Lowering falls back to the other reported
    /// mode; for a profile with no cutter it feeds to the tear bar on StarPRNT,
    /// or feeds four lines when it has no tear bar.
    Cut(CutMode),
    /// Feeds the paper to the tear bar position.
    ///
    /// The encoder returns [`Error::Unsupported`] when the profile does not
    /// report a tear bar. ESC/POS always returns that error.
    TearOff,
    /// Pulses a cash drawer pin.
    Drawer {
        /// Connector pin: 2 or 5.
        pin: u8,
        /// Pulse on-time in milliseconds.
        on_ms: u16,
        /// Pulse off-time in milliseconds.
        off_ms: u16,
    },
    /// Bytes a decoder did not understand, kept verbatim.
    Unknown(Vec<u8>),
}

/// A 1-bit image: rows of packed bits, most significant bit first, 1 = black.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bitmap {
    width: u16,
    height: u16,
    data: Vec<u8>,
}

impl Bitmap {
    /// Creates an all-white bitmap. Returns `None` when `width` is not a
    /// multiple of 8.
    pub fn new(width: u16, height: u16) -> Option<Self> {
        Self::from_data(
            width,
            height,
            alloc::vec![0; usize::from(width / 8) * usize::from(height)],
        )
    }

    /// Wraps packed row data. Returns `None` when `width` is not a multiple of
    /// 8 or `data` does not hold exactly `width / 8 * height` bytes.
    pub fn from_data(width: u16, height: u16, data: Vec<u8>) -> Option<Self> {
        let expected = usize::from(width / 8) * usize::from(height);
        (width.is_multiple_of(8) && data.len() == expected).then_some(Self {
            width,
            height,
            data,
        })
    }

    /// Width in dots.
    pub fn width(&self) -> u16 {
        self.width
    }

    /// Height in dots.
    pub fn height(&self) -> u16 {
        self.height
    }

    /// Packed rows, `width / 8` bytes each.
    pub fn data(&self) -> &[u8] {
        &self.data
    }

    /// Whether the dot at (`x`, `y`) is black. Out-of-range dots are white.
    pub fn get(&self, x: u16, y: u16) -> bool {
        if x >= self.width || y >= self.height {
            return false;
        }
        let index = usize::from(y) * usize::from(self.width / 8) + usize::from(x / 8);
        self.data[index] & (0x80 >> (x % 8)) != 0
    }

    /// Sets the dot at (`x`, `y`). Out-of-range dots are ignored.
    pub fn set(&mut self, x: u16, y: u16, black: bool) {
        if x >= self.width || y >= self.height {
            return;
        }
        let index = usize::from(y) * usize::from(self.width / 8) + usize::from(x / 8);
        let mask = 0x80 >> (x % 8);
        if black {
            self.data[index] |= mask;
        } else {
            self.data[index] &= !mask;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bitmap;

    #[test]
    fn bitmap_width_must_be_byte_aligned() {
        assert!(Bitmap::new(12, 4).is_none());
        assert!(Bitmap::from_data(8, 2, alloc::vec![0; 3]).is_none());
    }

    #[test]
    fn bitmap_dots_are_msb_first() {
        let mut bitmap = Bitmap::new(16, 2).unwrap();
        bitmap.set(0, 0, true);
        bitmap.set(9, 1, true);
        assert_eq!(bitmap.data(), &[0x80, 0x00, 0x00, 0x40]);
        assert!(bitmap.get(9, 1));
        assert!(!bitmap.get(8, 1));
        assert!(!bitmap.get(99, 0));
    }
}
