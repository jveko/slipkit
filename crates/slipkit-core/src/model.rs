//! Receipt document model: the serializable description of what to print.
//!
//! A [`Document`] is a tree of [`Node`]s laid out with flexbox rules. Without a
//! raw node it is independent of any printer, and a [`Profile`](crate::Profile)
//! decides later how each part is printed. A raw node carries bytes for one
//! protocol, so a document with one prints differently per brand, or fails on a
//! brand it has no bytes for.

mod style;
mod validate;

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

pub use style::{AlignItems, Font, Justify, Length, Overflow, Style, TextAlign};

use crate::Error;

/// Version of the document format this crate reads and writes.
pub const SCHEMA_VERSION: u32 = 1;

/// The largest nesting depth a document may have.
///
/// The root node is level 1. Each child of a container is one level deeper, so
/// a root-to-leaf path holds at most [`MAX_DEPTH`] nodes. A document that nests
/// deeper fails validation with the path of the first node past the limit.
///
/// Laying out and lowering a document at this limit needs about 52 KB of
/// stack on an x86-64 release build. Parsing bounds JSON nesting so a
/// document at the limit stays within about 40 KB.
pub const MAX_DEPTH: u16 = 16;

/// Largest JSON nesting the parser accepts before serde sees the input.
///
/// A document at [`MAX_DEPTH`] is at most twice that many JSON levels, or two
/// more when its deepest node has a style object and a size array. This bound
/// leaves margin and rejects hostile depth before serde recurses.
const MAX_JSON_DEPTH: usize = 40;

/// A receipt: the root of the document format.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Document {
    /// Version of the document format. Must be 1.
    pub schema: u32,
    /// Top-level node, usually a column.
    pub root: Node,
}

/// The raw JSON shape of a [`Document`], parsed before validation runs.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDocument {
    schema: u32,
    root: Node,
}

impl<'de> Deserialize<'de> for Document {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawDocument::deserialize(deserializer)?;
        Self::try_from(raw).map_err(serde::de::Error::custom)
    }
}

impl TryFrom<RawDocument> for Document {
    type Error = Error;

    fn try_from(raw: RawDocument) -> Result<Self, Error> {
        let document = Self {
            schema: raw.schema,
            root: raw.root,
        };
        document.validate()?;
        Ok(document)
    }
}

impl Document {
    /// Creates a document in the current schema version.
    pub fn new(root: Node) -> Self {
        Self {
            schema: SCHEMA_VERSION,
            root,
        }
    }

    /// Parses and validates a document from JSON.
    ///
    /// The input is scanned for JSON nesting deeper than the parser's
    /// `MAX_JSON_DEPTH` bound of 40 levels before serde parses it, so this is
    /// the guarded entry point for untrusted text. Parsing a document at
    /// [`MAX_DEPTH`] fits in about 64 KB of stack on an x86-64 release build.
    /// Unoptimized debug builds and other targets use more stack. Deserializing
    /// a [`Document`] through serde directly skips the scan and needs a stack
    /// sized for serde's own 128-level budget.
    ///
    /// The schema version is checked before the document shape, so a document
    /// from a newer slipkit fails with [`Error::Schema`] rather than a
    /// confusing parse error about fields it does not know.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] when the input is not JSON or does not match the
    /// document shape. Returns [`Error::Schema`] when `schema` is not the
    /// supported version. Returns [`Error::Invalid`] when the JSON nests too
    /// deeply to parse safely, with path `root`, or when a node breaks a rule
    /// the JSON shape cannot express.
    pub fn from_json(json: &str) -> Result<Self, Error> {
        check_nesting(json)?;

        #[derive(Deserialize)]
        struct Header {
            schema: u32,
        }

        let header: Header = serde_json::from_str(json)?;
        if header.schema != SCHEMA_VERSION {
            return Err(Error::Schema {
                found: header.schema,
                supported: SCHEMA_VERSION,
            });
        }

        // Parse the raw shape so validation errors keep their own variant
        // instead of being wrapped in a JSON error.
        let raw: RawDocument = serde_json::from_str(json)?;
        Self::try_from(raw)
    }

    /// Serializes the document to compact JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] if serialization fails, which does not happen for a
    /// `Document`. `serde_json` fails only on map keys that are not strings or on
    /// a value whose serializer reports an error, and the document model has
    /// neither.
    pub fn to_json(&self) -> Result<String, Error> {
        Ok(serde_json::to_string(self)?)
    }

    /// Serializes the document to indented JSON.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] if serialization fails, which does not happen for a
    /// `Document`. `serde_json` fails only on map keys that are not strings or on
    /// a value whose serializer reports an error, and the document model has
    /// neither.
    pub fn to_json_pretty(&self) -> Result<String, Error> {
        Ok(serde_json::to_string_pretty(self)?)
    }

    /// Checks the rules the JSON structure alone cannot express, such as
    /// value ranges and where control nodes may appear.
    ///
    /// Deserializing a [`Document`] through serde runs this too.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Schema`] when `schema` is not the supported version.
    /// Returns [`Error::Invalid`] when a node breaks a rule the JSON shape
    /// cannot express, naming the path to the offending field.
    pub fn validate(&self) -> Result<(), Error> {
        if self.schema != SCHEMA_VERSION {
            return Err(Error::Schema {
                found: self.schema,
                supported: SCHEMA_VERSION,
            });
        }
        validate::document(self)
    }
}

/// Rejects input that nests JSON deeper than [`MAX_JSON_DEPTH`] levels.
///
/// Counts `{` and `[` outside strings, so a bracket inside a text value does
/// not count. A backslash inside a string escapes the next byte, so an escaped
/// quote does not end the string. Runs in constant stack and allocates nothing
/// unless the limit is exceeded.
fn check_nesting(json: &str) -> Result<(), Error> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in json.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
        } else {
            match byte {
                b'"' => in_string = true,
                b'{' | b'[' => {
                    depth += 1;
                    if depth > MAX_JSON_DEPTH {
                        return Err(Error::Invalid {
                            path: String::from("root"),
                            reason: format!("the JSON nests deeper than {MAX_JSON_DEPTH} levels"),
                        });
                    }
                }
                b'}' | b']' => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
    }
    Ok(())
}

/// One element of the receipt.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum Node {
    /// Stacks children vertically.
    Column(Container),
    /// Places children side by side.
    Row(Container),
    /// A run of text. Wraps by default.
    Text(Text),
    /// A full-width line.
    Divider(Divider),
    /// Flexible empty space.
    Spacer(Spacer),
    /// A picture, dithered to black and white.
    Image(Image),
    /// A QR code.
    Qr(Qr),
    /// A one-dimensional barcode.
    Barcode(Barcode),
    /// Advances the paper.
    Feed(Feed),
    /// Cuts the paper. A full cut falls back to a partial cut on a printer that
    /// reports only the partial mode. A StarPRNT printer feeds the paper to its
    /// cutting position first; a printer without a cutter feeds to the tear bar,
    /// or feeds four lines when it has no tear bar.
    Cut(Cut),
    /// Opens the cash drawer.
    Drawer(Drawer),
    /// Sends bytes to the printer unchanged. A control node: it takes no
    /// layout space and cannot be inside a row. The bytes' effect is
    /// protocol-specific and is not validated. The preview may not show them,
    /// and a StarPRNT profile has no preview at all. Keep each payload a
    /// complete command. An incomplete command can absorb the start of the
    /// reset slipkit sends after the node, so the printer and the preview may
    /// show stray characters and the first reset setting may not apply.
    ///
    /// slipkit resets the settings it tracks. Margins, print area, character
    /// spacing, upside-down or rotated text, HRI font, page mode, print
    /// density, speed, two-color mode, the external device drive condition,
    /// Epson user setup mode, disabled real-time commands and downloaded
    /// graphics or macros are the caller's to undo.
    Raw(Raw),
}

/// Children and style of a [`Node::Column`] or [`Node::Row`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Container {
    /// Layout and inherited text style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
    /// Nodes inside this container, in order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<Node>,
}

/// Content of a [`Node::Text`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Text {
    /// The text to print.
    ///
    /// Line breaks use `\n`. Other control characters are not allowed.
    ///
    /// With `wrap` on, wrapping follows the Unicode line-breaking rules. A run
    /// of ordinary spaces between characters prints as one space, and leading
    /// and trailing runs are dropped. A no-break space such as U+00A0 keeps the
    /// text around it on one line. A run with no permitted break that is wider
    /// than its box cannot print, and the document fails; shaped text reports a
    /// line wider than its box. A word followed by a spaced `?`, `!` or `:`
    /// stays with that punctuation, which raises the row minimum, so a row that
    /// only just fits can fail with the print-grid error. Set `wrap` to false
    /// to keep each paragraph byte for byte.
    pub content: String,
    /// Text and layout style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Content of a [`Node::Divider`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Divider {
    /// A single printable character. Control characters, including a line
    /// break, are not allowed. Defaults to `-`.
    #[serde(rename = "char", default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<char>,
    /// Layout style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Content of a [`Node::Spacer`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Spacer {
    /// Layout style. `flex_grow` defaults to 1.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Content of a [`Node::Image`].
///
/// The box comes from `style.width` or `width`, the image's aspect ratio and a
/// 1-dot minimum height. `flex_grow` and `flex_shrink` are ignored, so the
/// image never distorts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Image {
    /// PNG or JPEG bytes as standard padded base64.
    ///
    /// No whitespace and no `data:` prefix. EXIF orientation is ignored, so
    /// the image prints as stored.
    pub data: String,
    /// Target width in dots. Defaults to the image's own width, capped at the full line width.
    ///
    /// A `style.width` on the image takes precedence over `width`. It may be a
    /// percentage of the parent, and the result is capped at the full line width.
    /// The height follows the image's aspect ratio with a 1-dot minimum, and
    /// `flex_grow` and `flex_shrink` are ignored, so the image never distorts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    /// How gray levels become black and white dots. Defaults to Floyd–Steinberg.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dither: Option<Dither>,
    /// Layout style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Dithering method for images.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Dither {
    /// Error diffusion, which spreads each dot's rounding error to its neighbors. Best for photos and gradients.
    FloydSteinberg,
    /// Lighter error diffusion. Keeps contrast in logos.
    Atkinson,
    /// Plain cut-off at 50% gray. Best for line art.
    Threshold,
}

/// Content of a [`Node::Qr`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Qr {
    /// Encoded payload.
    pub data: String,
    /// Size of one QR module in dots, from 1 to 16. Defaults to 6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub module: Option<u8>,
    /// Error correction level. Defaults to `m`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecc: Option<Ecc>,
    /// Layout style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// QR error correction level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Ecc {
    /// Recovers about 7% damage.
    L,
    /// Recovers about 15% damage.
    M,
    /// Recovers about 25% damage.
    Q,
    /// Recovers about 30% damage.
    H,
}

/// Content of a [`Node::Barcode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Barcode {
    /// Symbology.
    pub kind: BarcodeKind,
    /// Encoded payload.
    ///
    /// The rules depend on `kind`. UPC-A takes 11 or 12 digits, EAN-13 takes
    /// 12 or 13 digits, and EAN-8 takes 7 or 8 digits. A supplied check digit
    /// must be correct. When it is missing, the printer adds it.
    ///
    /// Code 39 takes 1 to 255 characters from A-Z, 0-9, space and `$ % + - . /`.
    /// It must not contain `*`.
    ///
    /// ITF takes 2 to 254 digits, an even count.
    ///
    /// Code 128 takes printable ASCII from 32 to 126, at most 253 characters. Each
    /// `{` counts as two.
    pub data: String,
    /// Bar height in dots, from 1 to 255. Defaults to 80.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u16>,
    /// Where the human-readable text goes. Defaults to `below`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hri: Option<Hri>,
    /// Layout style.
    #[serde(default, skip_serializing_if = "Style::is_empty")]
    pub style: Style,
}

/// Barcode symbology.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum BarcodeKind {
    /// Code 128. Data is printable ASCII 32 to 126, at most 253 characters, with each `{` counting as two.
    Code128,
    /// EAN-13. Data is 12 digits, or 13 digits with a valid check digit.
    Ean13,
    /// EAN-8. Data is 7 digits, or 8 digits with a valid check digit.
    Ean8,
    /// UPC-A. Data is 11 digits, or 12 digits with a valid check digit.
    Upca,
    /// Code 39. Data is 1 to 255 characters from A-Z, 0-9, space and `$ % + - . /`, without `*`.
    Code39,
    /// Interleaved 2 of 5. Data is an even number of digits, from 2 to 254.
    Itf,
}

/// Position of a barcode's human-readable text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum Hri {
    /// No text.
    None,
    /// Above the bars.
    Above,
    /// Below the bars.
    Below,
    /// Above and below the bars.
    Both,
}

/// Content of a [`Node::Feed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Feed {
    /// Number of blank lines.
    pub lines: u8,
}

/// Content of a [`Node::Cut`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Cut {
    /// Full or partial cut. Defaults to `partial`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<CutMode>,
}

/// Paper cut style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum CutMode {
    /// Cuts all the way through.
    Full,
    /// Leaves a small tab so the receipt does not fall.
    Partial,
}

/// Content of a [`Node::Drawer`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Drawer {
    /// Connector pin driving the drawer: 2 or 5. Defaults to 2.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<u8>,
}

/// Bytes sent unchanged to one printer protocol.
///
/// A raw node is a control node: it takes no layout space, cannot be inside a
/// row, and sends the bytes for the active protocol as they are. slipkit does
/// not validate what the bytes do. Use it for a printer feature the document
/// model does not cover, such as a buzzer, a stored logo or a vendor setting.
///
/// Raw bytes are protocol-specific, so a document with a raw node is not
/// brand-independent by construction. The preview draws only the bytes its
/// ESC/POS decoder recognizes, and other effects draw nothing. A StarPRNT
/// profile has no preview at all. Keep each payload a complete command. An
/// incomplete command makes the printer read the bytes slipkit sends next as
/// its parameters.
///
/// slipkit resets the settings it tracks after the node (bold, underline,
/// invert, size, font, alignment, line spacing, and the code page before the
/// next text). It does not restore margins, print area width, character
/// spacing, upside-down or rotated text, the HRI font, page mode, print
/// density, print speed, two-color mode or the external device drive
/// condition. It also leaves Epson user setup mode, disabled real-time
/// commands and downloaded graphics or macros in place. Their defaults vary by
/// printer or memory switch, so undo them in the bytes you send.
///
/// At least one of `escpos` and `starprnt` must be present. Encoding for a
/// protocol with no bytes is an error.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct Raw {
    /// ESC/POS bytes as standard padded base64. At most 65,536 bytes after
    /// decoding. Omitted when the document has no ESC/POS command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub escpos: Option<String>,
    /// StarPRNT bytes as standard padded base64. At most 65,536 bytes after
    /// decoding. Omitted when the document has no StarPRNT command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub starprnt: Option<String>,
}
