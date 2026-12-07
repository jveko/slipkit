//! Printer profiles: what a printer model can do and how wide its paper is.
//!
//! Profiles drive every printer-specific decision, such as whether a QR code
//! is printed natively or drawn as an image.

use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::model::{Font, Hri};

#[cfg(feature = "builtin-profiles")]
use crate::Error;

/// Description of one printer model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    /// Stable identifier, e.g. `TM-T88V` or `generic-80mm`.
    pub id: String,
    /// Human-readable model name.
    pub name: String,
    /// Manufacturer.
    pub vendor: String,
    /// Free-form remarks about the model.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// Command language the printer speaks.
    pub protocol: Protocol,
    /// Paper the printer uses.
    pub media: Media,
    /// Built-in fonts, ordered by the printer's font number.
    pub fonts: Vec<PrinterFont>,
    /// Code pages the printer can switch to, ordered by slot number.
    pub code_pages: Vec<CodePageSlot>,
    /// Optional features the printer supports.
    pub caps: Capabilities,
}

/// Printer command language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Protocol {
    /// Epson ESC/POS and compatible printers.
    EscPos,
    /// Star Micronics StarPRNT.
    StarPrnt,
}

/// Paper characteristics. Unknown values are `None`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Media {
    /// Kind of paper.
    pub kind: MediaKind,
    /// Print resolution in dots per inch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u16>,
    /// Printable width in millimeters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_mm: Option<f32>,
    /// Printable width in dots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_dots: Option<u16>,
}

/// Kind of paper a printer feeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum MediaKind {
    /// Continuous receipt roll.
    Roll,
}

/// The width and height of one character cell, in printer dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cell {
    /// Cell width in dots.
    pub width: u16,
    /// Cell height in dots.
    pub height: u16,
}

/// A built-in printer font.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterFont {
    /// Font number used in printer commands.
    pub index: u8,
    /// Font name, e.g. `Font A`.
    pub name: String,
    /// Characters per line at normal size.
    pub columns: u16,
    /// Cell width in dots, when it differs from the font's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_width: Option<u16>,
    /// Cell height in dots, when it differs from the font's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cell_height: Option<u16>,
}

/// A code page the printer can switch to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CodePageSlot {
    /// Slot number used in the select-code-page command.
    pub slot: u8,
    /// Code page name, e.g. `CP437`.
    pub name: String,
}

/// Optional printer features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    /// Barcodes via the original (function A) command form.
    pub barcode_a: bool,
    /// Barcodes via the extended (function B) command form.
    pub barcode_b: bool,
    /// Column-format bit images.
    pub bit_image_column: bool,
    /// Raster bit images.
    pub bit_image_raster: bool,
    /// Feeds to the tear bar with the StarPRNT tear-bar command.
    #[serde(default)]
    pub tear_bar: bool,
    /// Raster bit images can be sent in the compressed form.
    #[serde(default)]
    pub raster_compressed: bool,
    /// The graphics command set.
    pub graphics: bool,
    /// High-density image modes.
    pub high_density: bool,
    /// Native QR codes.
    pub qr: bool,
    /// Native PDF417 codes.
    pub pdf417: bool,
    /// Full paper cut.
    pub cut_full: bool,
    /// Partial paper cut.
    pub cut_partial: bool,
    /// Cash drawer pulse via the standard command.
    pub pulse_standard: bool,
    /// Cash drawer pulse via the BEL character.
    pub pulse_bel: bool,
    /// Understands Star commands while in ESC/POS mode.
    pub star_commands: bool,
    /// Largest text magnification the printer accepts, 1 to 8.
    #[serde(default = "default_max_magnification")]
    pub max_magnification: u8,
    /// Largest QR symbol version the printer accepts, 1 to 40.
    #[serde(default = "default_max_qr_version")]
    pub max_qr_version: u8,
}

/// Default text magnification limit for profiles that do not set one.
fn default_max_magnification() -> u8 {
    8
}

/// Default QR version limit for profiles that do not set one.
fn default_max_qr_version() -> u8 {
    40
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            barcode_a: false,
            barcode_b: false,
            bit_image_column: false,
            bit_image_raster: false,
            tear_bar: false,
            raster_compressed: false,
            graphics: false,
            high_density: false,
            qr: false,
            pdf417: false,
            cut_full: false,
            cut_partial: false,
            pulse_standard: false,
            pulse_bel: false,
            star_commands: false,
            max_magnification: default_max_magnification(),
            max_qr_version: default_max_qr_version(),
        }
    }
}

impl Profile {
    /// Characters per line for a font index, if the printer has that font.
    pub fn columns(&self, font: u8) -> Option<u16> {
        self.fonts
            .iter()
            .find(|candidate| candidate.index == font)
            .map(|found| found.columns)
    }

    /// Returns the character cell size for a font.
    ///
    /// Font A defaults to 12×24 dots and font B to 9×17. A profile can
    /// override either value. A missing font entry or a zero override falls
    /// back to the default.
    pub fn cell(&self, font: Font) -> Cell {
        let (index, default) = match font {
            Font::A => (
                0,
                Cell {
                    width: 12,
                    height: 24,
                },
            ),
            Font::B => (
                1,
                Cell {
                    width: 9,
                    height: 17,
                },
            ),
        };
        let Some(found) = self.fonts.iter().find(|candidate| candidate.index == index) else {
            return default;
        };
        Cell {
            width: found
                .cell_width
                .filter(|width| *width != 0)
                .unwrap_or(default.width),
            height: found
                .cell_height
                .filter(|height| *height != 0)
                .unwrap_or(default.height),
        }
    }

    /// Returns the print resolution in dots per inch.
    ///
    /// Profiles that do not report a resolution use 203 dpi. A zero value
    /// counts as unset.
    pub fn dpi(&self) -> u16 {
        self.media.dpi.filter(|dpi| *dpi != 0).unwrap_or(203)
    }

    /// Returns the largest text magnification the profile accepts.
    ///
    /// A limit of 0 counts as unset and uses 8, the document maximum. StarPRNT
    /// accepts at most 6, so the result is clamped to 6 for that protocol.
    pub(crate) fn max_magnification(&self) -> u8 {
        let limit = self.caps.max_magnification;
        let limit = if limit == 0 {
            default_max_magnification()
        } else {
            limit
        };
        match self.protocol {
            Protocol::StarPrnt => limit.min(6),
            Protocol::EscPos => limit,
        }
    }

    /// Returns the largest QR module size in dots for the protocol.
    ///
    /// StarPRNT prints modules from 1 to 8 dots. Other protocols accept the
    /// document range of 1 to 16.
    pub(crate) fn max_qr_module(&self) -> u8 {
        match self.protocol {
            Protocol::StarPrnt => 8,
            Protocol::EscPos => 16,
        }
    }

    /// Returns the largest QR symbol version the printer accepts.
    ///
    /// A limit of 0 counts as unset and uses 40, the largest version.
    pub(crate) fn max_qr_version(&self) -> u8 {
        let limit = self.caps.max_qr_version;
        if limit == 0 {
            default_max_qr_version()
        } else {
            limit
        }
    }

    /// Reports whether the protocol can print `hri` natively.
    ///
    /// StarPRNT prints the text below the bars or not at all. Other protocols
    /// print every placement.
    pub(crate) fn supports_hri(&self, hri: Hri) -> bool {
        match self.protocol {
            Protocol::StarPrnt => matches!(hri, Hri::None | Hri::Below),
            Protocol::EscPos => true,
        }
    }

    /// Returns whether the protocol needs a feed before cutting.
    ///
    /// ESC/POS cuts at the current position, so lowering feeds three lines to
    /// clear the last printed row. StarPRNT feeds to its cutting position in
    /// the cut command.
    pub(crate) fn cut_needs_feed_lines(&self) -> bool {
        !matches!(self.protocol, Protocol::StarPrnt)
    }

    /// Returns the printer's default line advance in dots.
    ///
    /// StarPRNT selects a 4 mm line feed, which is 40/254 inch. Other
    /// protocols use one sixth of an inch. The result is rounded to the
    /// nearest dot.
    pub(crate) fn native_line_advance(&self) -> u16 {
        let dots = match self.protocol {
            Protocol::StarPrnt => (u32::from(self.dpi()) * 40 + 127) / 254,
            Protocol::EscPos => (u32::from(self.dpi()) + 3) / 6,
        };
        dots.min(u32::from(u16::MAX)) as u16
    }

    /// Returns the distance between baselines in dots for a font at a size
    /// multiplier.
    ///
    /// The result is the larger of the native line advance and the cell
    /// height times the multiplier, so magnified text does not overlap.
    /// StarPRNT uses a 4 mm advance and other protocols use one sixth of an
    /// inch. The multiplier is clamped to `1..=8` and the result saturates at
    /// `u16::MAX`.
    pub fn line_advance(&self, font: Font, size_height: u8) -> u16 {
        let cell = u32::from(self.cell(font).height) * u32::from(size_height.clamp(1, 8));
        u32::from(self.native_line_advance())
            .max(cell)
            .min(u32::from(u16::MAX)) as u16
    }
}

#[cfg(feature = "builtin-profiles")]
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProfileSet {
    #[allow(dead_code)]
    source: String,
    profiles: Vec<Profile>,
}

#[cfg(feature = "builtin-profiles")]
const BUILTIN_SETS: [&str; 3] = [
    include_str!("../data/profiles/generic.json"),
    include_str!("../data/profiles/escpos.json"),
    include_str!("../data/profiles/star.json"),
];

/// All bundled profiles: slipkit's generic profiles, the escpos-printer-db
/// models and the StarPRNT models.
///
/// Parses the embedded data on every call; keep the result if you need it
/// repeatedly.
#[cfg(feature = "builtin-profiles")]
pub fn builtin() -> Result<Vec<Profile>, Error> {
    let mut all = Vec::new();
    for set in BUILTIN_SETS {
        let set: ProfileSet = serde_json::from_str(set)?;
        all.extend(set.profiles);
    }
    Ok(all)
}

/// Looks up a bundled profile by id.
#[cfg(feature = "builtin-profiles")]
pub fn by_id(id: &str) -> Result<Profile, Error> {
    builtin()?
        .into_iter()
        .find(|profile| profile.id == id)
        .ok_or_else(|| Error::UnknownProfile(String::from(id)))
}
