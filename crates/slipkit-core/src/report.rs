//! What lowering did to print a document.
//!
//! A [`Report`] lists the bands a job printed as raster images and the silent
//! substitutions lowering made, so a caller can explain an output that differs
//! from the document. A substitution changes what is printed without failing:
//! a cut, a cash drawer pulse or a code that had to print smaller than the
//! document implies.

use alloc::string::String;
use alloc::vec::Vec;

use serde::Serialize;

use crate::model::CutMode;

/// What slipkit did to print a document.
///
/// Reports are deterministic: the same document, profile and options give the
/// same entries in the same order. Field order, entry order and each field's
/// meaning are stable. `reason` strings are human-readable text, not a stable
/// API: do not match on them. The types are non-exhaustive, so fields and
/// variants can be added without a breaking change. Read with `..` and match
/// with a wildcard arm.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Report {
    /// Bands printed as a raster image, in print order.
    pub raster_bands: Vec<RasterBand>,
    /// Silent substitutions: module entries in document order, then
    /// clear-space entries in document order, then truncation entries in
    /// document order, then cut and drawer entries in print order.
    pub substitutions: Vec<Substitution>,
    /// Raw nodes that sent bytes, in print order.
    ///
    /// A preview cannot draw most of these bytes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub raw_commands: Vec<RawCommand>,
}

/// One raw node that sent bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RawCommand {
    /// Document path of the raw node.
    pub node: String,
    /// Decoded bytes sent to the printer.
    pub bytes: usize,
}

/// One band that printed as a raster image.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct RasterBand {
    /// Document paths of the band's nodes, in layout order (top edge, then
    /// document order).
    pub nodes: Vec<String>,
    /// Top edge in printer dots, where the bitmap starts on the paper.
    pub top: u32,
    /// Bitmap height in dots.
    pub height: u16,
    /// Why the band was drawn, as human-readable text.
    pub reason: String,
    /// Bitmap size in bytes before encoding: the row width in bytes, dots
    /// divided by 8, times the height in dots.
    ///
    /// A profile with compressed raster may emit fewer bytes for the same
    /// bitmap. The whole job's encoded size is the length of the returned
    /// bytes.
    pub bitmap_bytes: usize,
}

/// One silent substitution: something printed other than what the document
/// asked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[non_exhaustive]
pub struct Substitution {
    /// Document path of the node the substitution applies to.
    pub node: String,
    /// What changed.
    #[serde(flatten)]
    pub kind: SubstitutionKind,
}

/// The kinds of silent substitution, each described in its variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum SubstitutionKind {
    /// A cut printed in the other mode because the profile lacks the
    /// requested one.
    CutMode {
        /// The mode the document asked for.
        requested: CutMode,
        /// The mode the printer supports.
        printed: CutMode,
    },
    /// A cut printed as a paper feed because the profile has no cutter and no
    /// tear bar.
    CutAsFeed {
        /// Feed lines printed in place of the cut.
        lines: u8,
    },
    /// A cut printed as a tear-off because the profile has a tear bar and no
    /// cutter.
    CutAsTearOff,
    /// A drawer node was dropped because the profile cannot pulse a cash
    /// drawer.
    DrawerDropped,
    /// A barcode printed at a 2-dot module so it fits.
    ///
    /// `requested` is the module lowering uses without the thinning pass. A
    /// barcode carries no module field in the document, so it is 3.
    BarcodeModule {
        /// The module in dots before thinning.
        requested: u8,
        /// The module in dots the barcode printed with.
        printed: u8,
    },
    /// The successful layout pass dropped the clear space a code reserved
    /// beside an ink-bearing sibling.
    ClearSpaceDropped,
    /// A text line printed only as much as fits its box, with no marker.
    TextClipped,
    /// A text line printed as much as fits its box and ended with `...`.
    TextEllipsized,
}

#[cfg(all(test, feature = "std"))]
mod tests {
    use alloc::string::String;
    use alloc::vec;

    use crate::model::CutMode;

    use super::{RasterBand, Report, Substitution, SubstitutionKind};

    #[test]
    fn the_report_json_shape() {
        let report = Report {
            raster_bands: vec![RasterBand {
                nodes: vec![String::from("root.children[3]")],
                top: 96,
                height: 24,
                reason: String::from("an image needs raster output"),
                bitmap_bytes: 432,
            }],
            substitutions: vec![
                Substitution {
                    node: String::from("root.children[5]"),
                    kind: SubstitutionKind::BarcodeModule {
                        requested: 3,
                        printed: 2,
                    },
                },
                Substitution {
                    node: String::from("root.children[7]"),
                    kind: SubstitutionKind::ClearSpaceDropped,
                },
                Substitution {
                    node: String::from("root.children[8]"),
                    kind: SubstitutionKind::TextClipped,
                },
                Substitution {
                    node: String::from("root.children[10]"),
                    kind: SubstitutionKind::TextEllipsized,
                },
                Substitution {
                    node: String::from("root.children[9]"),
                    kind: SubstitutionKind::CutMode {
                        requested: CutMode::Partial,
                        printed: CutMode::Full,
                    },
                },
                Substitution {
                    node: String::from("root.children[11]"),
                    kind: SubstitutionKind::CutAsFeed { lines: 4 },
                },
                Substitution {
                    node: String::from("root.children[12]"),
                    kind: SubstitutionKind::CutAsTearOff,
                },
                Substitution {
                    node: String::from("root.children[13]"),
                    kind: SubstitutionKind::DrawerDropped,
                },
            ],
            raw_commands: vec![],
        };
        insta::assert_snapshot!(serde_json::to_string_pretty(&report).unwrap());
    }
}
