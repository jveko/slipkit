//! Hardware paper-advance constants shared by the paper tests.
//!
//! Each constant states the manual and section it comes from. The printer
//! advances the paper by these amounts when it executes the matching command.

/// Paper advance of one Star line at the default line spacing, in dots.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.5 (`ESC z`), selects a
/// 4 mm line for `n = 1`. Rev 4.20, section 2.3.5, states the same figure. At
/// 203 dpi one millimeter is eight dots, so 4 mm is 32 dots.
pub const STAR_LINE_DOTS: u32 = 32;

/// Paper advance of one Star line at the 3 mm setting, in dots.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.5 (`ESC z`), selects a
/// 3 mm line for `n = 0`. Rev 4.20, section 2.3.5, states the same figure. At
/// 203 dpi one millimeter is eight dots, so 3 mm is 24 dots.
pub const STAR_THREE_MM_DOTS: u32 = 24;

/// Divisor that turns a resolution in dots per inch into an ESC/POS line.
///
/// Star ESC/POS Command Specifications Rev 2.52, page 30, defines the default
/// line spacing as 1/6 inch (`ESC 2`). The printer rounds the resulting dot
/// count.
pub const ESC_POS_LINE_DIVISOR: u32 = 6;

/// Paper advance of one raster row, in dots.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.12 (`ESC GS S`), gives
/// the vertical count in dots, so one row advances one dot.
pub const RASTER_ROW_DOTS: u32 = 1;

/// Dots per QR module when the module size counts one dot per cell.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.15 (`ESC GS y S 2`),
/// sets the cell size in dots, so the paper width of a symbol is its cell size
/// multiplied by its module count.
pub const QR_DOT_PER_MODULE: u32 = 1;

/// Height of the human-readable line under a barcode, in dots.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.14 (`ESC b`), prints
/// one text line under the bars when `n2 = 2`. The line uses the profile's
/// Font A cell height of 24 dots at 203 dpi.
pub const BARCODE_HRI_LINE_DOTS: u32 = 24;

/// Paper advance of the firmware cut feed, when it is known.
///
/// StarPRNT Command Specifications Rev 2.25, section 2.3.9 (`ESC d`), moves the
/// paper to the cutter position before cutting but does not state the
/// distance. Rev 4.20, section 2.3.9, adds `n = 116`, which feeds to the tear
/// bar. The value stays unknown, and paper documents exclude cuts and tear-off
/// feeds.
pub const CUT_FEED_DOTS: Option<u32> = None;

/// Rounds one ESC/POS line at `dpi` to dots.
///
/// The default line spacing is 1/6 inch (Star ESC/POS Command Specifications
/// Rev 2.52, page 30, `ESC 2`), and the printer rounds the result to the
/// nearest dot.
pub fn esc_pos_line_dots(dpi: u16) -> u32 {
    (u32::from(dpi) + 3) / ESC_POS_LINE_DIVISOR
}
