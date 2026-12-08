//! Printer profiles: what a printer model can do and how wide its paper is.
//!
//! Profiles drive every printer-specific decision, such as whether a QR code
//! is printed natively or drawn as an image.

#[cfg(feature = "builtin-profiles")]
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use crate::Error;
use crate::model::{Font, Hri};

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
    /// Other model names that resolve to this profile in `find`. Matching
    /// ignores case, punctuation and spaces.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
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
    /// The cut command feeds the paper to the cutter before cutting (ESC/POS
    /// `GS V` function B). Set only from a model-specific command reference.
    #[serde(default)]
    pub cut_feeds_to_cutter: bool,
    /// Cash drawer pulse via the standard command.
    pub pulse_standard: bool,
    /// Cash drawer pulse via the BEL character.
    ///
    /// Lowering does not send BEL: a drawer on a profile without
    /// [`pulse_standard`](Self::pulse_standard) is dropped and reported as
    /// [`SubstitutionKind::DrawerDropped`](crate::report::SubstitutionKind::DrawerDropped).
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
            cut_feeds_to_cutter: false,
            pulse_standard: false,
            pulse_bel: false,
            star_commands: false,
            max_magnification: default_max_magnification(),
            max_qr_version: default_max_qr_version(),
        }
    }
}

impl Profile {
    /// Reads a profile from a string holding one JSON profile object.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] when the text is not a profile object, has an
    /// unknown field, or a value has the wrong shape. Returns [`Error::Invalid`]
    /// with a JSON path when a value would make printing fail.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::Profile;
    ///
    /// let profile = Profile::from_json(
    ///     r#"{"id":"x","name":"X","vendor":"X","protocol":"escpos",
    ///         "media":{"kind":"roll","dpi":203,"width_dots":576},
    ///         "fonts":[],"code_pages":[],
    ///         "caps":{"barcode_a":false,"barcode_b":false,"bit_image_column":false,
    ///         "bit_image_raster":true,"graphics":false,"high_density":false,"qr":false,
    ///         "pdf417":false,"cut_full":false,"cut_partial":false,"pulse_standard":false,
    ///         "pulse_bel":false,"star_commands":false}}"#,
    /// )?;
    /// assert_eq!(profile.id, "x");
    /// # Ok::<(), slipkit_core::Error>(())
    /// ```
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let profile: Self = serde_json::from_str(json)?;
        profile.validate()?;
        Ok(profile)
    }

    /// Checks the values that would make printing fail.
    ///
    /// # Errors
    ///
    /// Reports `media.width_dots` of 0, `media.dpi` above 255, and a StarPRNT
    /// profile whose effective dpi is not 203. It does not reject a profile
    /// that prints.
    pub fn validate(&self) -> Result<(), Error> {
        if self.media.width_dots == Some(0) {
            return Err(invalid("media.width_dots", WIDTH_ZERO_REASON));
        }
        if self.dpi() > 255 {
            return Err(invalid(
                "media.dpi",
                "the dpi must fit the one-byte motion-unit command",
            ));
        }
        if matches!(self.protocol, Protocol::StarPrnt) && self.dpi() != 203 {
            return Err(invalid("media.dpi", "StarPRNT prints at 203 dpi"));
        }
        Ok(())
    }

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

    /// Returns the printer's default line advance in dots.
    ///
    /// StarPRNT selects a 4 mm line feed, which is 40/254 inch. Other
    /// protocols use one sixth of an inch. The result is rounded to the
    /// nearest dot.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::profile::{Protocol, generic};
    ///
    /// let printer = generic(576, Protocol::StarPrnt)?;
    /// assert_eq!(printer.native_line_advance(), 32);
    /// # Ok::<(), slipkit_core::Error>(())
    /// ```
    pub fn native_line_advance(&self) -> u16 {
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

/// Returns an error describing the value at `path`.
fn invalid(path: &str, reason: &str) -> Error {
    Error::Invalid {
        path: String::from(path),
        reason: String::from(reason),
    }
}

/// Reason reported when a profile's printable width is zero.
const WIDTH_ZERO_REASON: &str = "a printable width of 0 dots cannot hold text";

/// Builds a conservative profile for a printer with no bundled data.
///
/// The width is the printable width in dots. The profile assumes 203 dpi, two
/// fonts with 12 and 9 dot cells, and raster graphics. Cuts print as a feed,
/// drawer nodes are dropped, and codes print as images. Set the capabilities
/// when the printer is known.
///
/// # Errors
///
/// Returns [`Error::Invalid`] with path `media.width_dots` when `width_dots`
/// is 0.
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::{generic, Protocol};
///
/// let profile = generic(576, Protocol::EscPos)?;
/// assert_eq!(profile.id, "generic-576dot-escpos");
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn generic(width_dots: u16, protocol: Protocol) -> Result<Profile, Error> {
    if width_dots == 0 {
        return Err(invalid("media.width_dots", WIDTH_ZERO_REASON));
    }
    let (suffix, label, slot) = match protocol {
        Protocol::EscPos => ("escpos", "ESC/POS", 0),
        Protocol::StarPrnt => ("starprnt", "StarPRNT", 1),
    };
    Ok(Profile {
        id: format!("generic-{width_dots}dot-{suffix}"),
        name: format!("Generic {width_dots}-dot {label}"),
        vendor: String::from("Generic"),
        notes: String::from("Conservative capabilities for a printer without bundled data."),
        aliases: Vec::new(),
        protocol,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: None,
            width_dots: Some(width_dots),
        },
        fonts: vec![
            PrinterFont {
                index: 0,
                name: String::from("Font A"),
                columns: (width_dots / 12).max(1),
                cell_width: None,
                cell_height: None,
            },
            PrinterFont {
                index: 1,
                name: String::from("Font B"),
                columns: (width_dots / 9).max(1),
                cell_width: None,
                cell_height: None,
            },
        ],
        code_pages: vec![CodePageSlot {
            slot,
            name: String::from("CP437"),
        }],
        caps: Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
    })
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

#[cfg(feature = "builtin-profiles")]
static BUILTINS: once_cell::race::OnceBox<Vec<Profile>> = once_cell::race::OnceBox::new();

/// Returns every bundled profile.
///
/// The embedded data is parsed on the first call and kept. Later calls borrow
/// the same slice without parsing again.
///
/// # Errors
///
/// Returns [`Error::Json`] when the embedded data does not parse, which is a
/// build defect.
#[cfg(feature = "builtin-profiles")]
pub fn builtin() -> Result<&'static [Profile], Error> {
    let profiles = BUILTINS.get_or_try_init(|| -> Result<Box<Vec<Profile>>, Error> {
        let mut all = Vec::new();
        for set in BUILTIN_SETS {
            let set: ProfileSet = serde_json::from_str(set)?;
            all.extend(set.profiles);
        }
        Ok(Box::new(all))
    })?;
    Ok(profiles.as_slice())
}

/// Looks up a bundled profile by id.
#[cfg(feature = "builtin-profiles")]
pub fn by_id(id: &str) -> Result<Profile, Error> {
    builtin()?
        .iter()
        .find(|profile| profile.id == id)
        .cloned()
        .ok_or_else(|| Error::UnknownProfile(String::from(id)))
}

/// Looks up a bundled profile by a model name.
///
/// The query is compared with the profile's id, name, aliases, and the vendor
/// prefixed to each, after ignoring case, punctuation and spaces. Matching is
/// exact on that normalized form.
///
/// # Errors
///
/// Returns [`Error::UnknownProfile`] when no profile matches or the query has
/// no ASCII letter or digit. Returns [`Error::AmbiguousProfile`] when more
/// than one profile matches.
///
/// # Examples
///
/// ```
/// let profile = slipkit_core::profile::find("Epson TM-T88V").unwrap();
/// assert_eq!(profile.id, "TM-T88V");
/// ```
#[cfg(feature = "builtin-profiles")]
pub fn find(model: &str) -> Result<Profile, Error> {
    find_in(model, builtin()?)
}

/// Looks up a profile in `profiles` by a model name.
#[cfg(feature = "builtin-profiles")]
fn find_in(model: &str, profiles: &[Profile]) -> Result<Profile, Error> {
    if !model.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err(Error::UnknownProfile(String::from(model)));
    }
    let mut matches = Vec::new();
    for profile in profiles {
        if profile_matches(model, profile) {
            matches.push(profile);
        }
    }
    match matches.len() {
        0 => Err(Error::UnknownProfile(String::from(model))),
        1 => Ok(matches[0].clone()),
        _ => Err(Error::AmbiguousProfile {
            model: String::from(model),
            candidates: matches.iter().map(|profile| profile.id.clone()).collect(),
        }),
    }
}

/// Returns whether any key of `profile` equals the normalized query.
///
/// The keys are the id, the name, each alias, and the vendor followed by each
/// of those.
#[cfg(feature = "builtin-profiles")]
fn profile_matches(model: &str, profile: &Profile) -> bool {
    let keys = core::iter::once(&profile.id)
        .chain(core::iter::once(&profile.name))
        .chain(profile.aliases.iter());
    for key in keys {
        if normalized_eq(model, &[key]) || normalized_eq(model, &[&profile.vendor, key]) {
            return true;
        }
    }
    false
}

/// Returns whether the normalized query equals the normalized concatenation
/// of `parts`.
///
/// Comparison walks characters in step, so it allocates nothing.
#[cfg(feature = "builtin-profiles")]
fn normalized_eq(query: &str, parts: &[&str]) -> bool {
    let mut query = query.chars().filter_map(normalized_char);
    for part in parts {
        for c in part.chars().filter_map(normalized_char) {
            if query.next() != Some(c) {
                return false;
            }
        }
    }
    query.next().is_none()
}

/// Returns the ASCII letter or digit `c`, lowercased, or `None`.
#[cfg(feature = "builtin-profiles")]
fn normalized_char(c: char) -> Option<char> {
    c.is_ascii_alphanumeric().then(|| c.to_ascii_lowercase())
}

#[cfg(all(test, feature = "builtin-profiles"))]
mod tests {
    use super::{Profile, find_in};
    use crate::Error;
    use crate::profile::{Capabilities, Media, MediaKind, Protocol};
    use alloc::string::String;
    use alloc::string::ToString;
    use alloc::vec::Vec;

    fn profile(id: &str, name: &str, aliases: &[&str]) -> Profile {
        Profile {
            id: String::from(id),
            name: String::from(name),
            vendor: String::from("Vendor"),
            notes: String::new(),
            aliases: aliases.iter().map(|alias| String::from(*alias)).collect(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(576),
            },
            fonts: Vec::new(),
            code_pages: Vec::new(),
            caps: Capabilities::default(),
        }
    }

    #[test]
    fn find_in_reports_a_synthetic_collision() {
        let profiles = [
            profile("alpha", "Alpha", &["Shared"]),
            profile("beta", "Beta", &["Shared"]),
        ];
        match find_in("shared", &profiles) {
            Err(Error::AmbiguousProfile { model, candidates }) => {
                assert_eq!(model, "shared");
                assert_eq!(candidates, [String::from("alpha"), String::from("beta")]);
            }
            other => panic!("expected ambiguity, got {other:?}"),
        }
        let error = find_in("shared", &profiles).unwrap_err();
        assert_eq!(
            error.to_string(),
            "printer model `shared` matches several profiles: alpha, beta"
        );
        assert_eq!(error.path(), None);
        assert_eq!(find_in("alpha", &profiles).unwrap().id, "alpha");
    }

    #[test]
    fn find_in_rejects_a_query_without_letters_or_digits() {
        let profiles = [profile("---", "", &[])];
        assert!(matches!(
            find_in("!!!", &profiles),
            Err(Error::UnknownProfile(_))
        ));
    }
}
