use core::fmt;

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Layout and text style of a node, modeled on CSS flexbox.
///
/// A container lays its children out along a main axis: vertically in a
/// column, horizontally in a row. `justify` distributes children along that
/// axis. `align_items` aligns them across it (the cross axis).
///
/// Text properties (`size`, `bold`, `underline`, `invert`, `font`, `align`,
/// `wrap`, `overflow`) are inherited: set them on a container and every text
/// inside it uses them unless it overrides them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Style {
    /// Distribution of children along the main axis (containers only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub justify: Option<Justify>,
    /// Alignment of children on the cross axis (containers only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_items: Option<AlignItems>,
    /// Space between children (containers only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gap: Option<Length>,
    /// Space inside the container on every side (containers only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<Length>,

    /// Width of this node.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Length>,
    /// Share of free space this node takes, like CSS `flex-grow`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_grow: Option<u16>,
    /// Share of overflow this node gives up, like CSS `flex-shrink`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flex_shrink: Option<u16>,
    /// Alignment of this node on its container's cross axis. Not inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align_self: Option<AlignItems>,

    /// Character magnification `[width, height]`, each from 1 to 8. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[u8; 2]>,
    /// Bold text. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    /// Underlined text. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    /// White text on black. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invert: Option<bool>,
    /// Printer font. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font: Option<Font>,
    /// Horizontal alignment of text within its box. Inherited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub align: Option<TextAlign>,
    /// Whether long text wraps onto more lines. Inherited; defaults to true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wrap: Option<bool>,
    /// What happens to a line wider than its box. Inherited. When unset, `wrap`
    /// decides. `wrap` wraps, `clip` cuts the line at the box edge, `ellipsis`
    /// cuts it and ends it with three periods.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overflow: Option<Overflow>,
}

impl Style {
    /// True when no property is set.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What happens to a text line wider than its box.
///
/// Inherited through containers, like `wrap`. When this field is unset, `wrap`
/// alone decides. When it is set, it overrides `wrap`.
///
/// # Examples
///
/// ```
/// # use slipkit_core::model::Overflow;
/// let overflow: Overflow = serde_json::from_str(r#""ellipsis""#)?;
/// assert_eq!(overflow, Overflow::Ellipsis);
/// # Ok::<(), serde_json::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
// The schema description stays the prose without the doc-only example.
#[cfg_attr(
    feature = "schema",
    schemars(
        description = "What happens to a text line wider than its box.\n\nInherited through containers, like `wrap`. When this field is unset, `wrap`\nalone decides. When it is set, it overrides `wrap`."
    )
)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Overflow {
    /// Long text wraps onto more lines.
    Wrap,
    /// Each paragraph stays on one line and is cut at the box edge.
    Clip,
    /// Each paragraph stays on one line and ends with `...` when it does not fit.
    Ellipsis,
}

/// Distribution of children along a container's main axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Justify {
    /// Packed at the start.
    Start,
    /// Packed at the end.
    End,
    /// Packed in the middle.
    Center,
    /// First and last at the edges, equal space between.
    SpaceBetween,
    /// Equal space around each child.
    SpaceAround,
    /// Equal space between and at the edges.
    SpaceEvenly,
}

/// Alignment on a container's cross axis. `align_items` applies it to every
/// child, `align_self` to one node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum AlignItems {
    /// Aligned to the start edge.
    Start,
    /// Aligned to the end edge.
    End,
    /// Centered.
    Center,
    /// Stretched to fill.
    Stretch,
}

/// Horizontal alignment of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
pub enum TextAlign {
    /// Left-aligned.
    Left,
    /// Centered.
    Center,
    /// Right-aligned.
    Right,
}

/// Printer font. Font A is the default; font B is narrower.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum Font {
    /// The printer's standard font.
    A,
    /// The printer's condensed font.
    B,
}

/// A distance on paper.
///
/// In JSON: a number of dots (`384`), a percentage of the parent (`"50%"`),
/// or a number of characters in the current font (`"12ch"`).
///
/// Spellings are canonical. A percentage is a whole number from 0 to 100
/// without a sign or leading zeros. A character count is a whole number that
/// fits a `u16`, also without a sign or leading zeros. A dot count is a JSON
/// integer from 0 to 65,535.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Length {
    /// Printer dots.
    Dots(u16),
    /// Percentage of the parent, from 0 to 100.
    Percent(u8),
    /// Character cells of the current font.
    Chars(u16),
}

impl From<u16> for Length {
    fn from(dots: u16) -> Self {
        Self::Dots(dots)
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match *self {
            Self::Dots(dots) => serializer.serialize_u16(dots),
            Self::Percent(percent) => serializer.collect_str(&format_args!("{percent}%")),
            Self::Chars(chars) => serializer.collect_str(&format_args!("{chars}ch")),
        }
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LengthVisitor)
    }
}

struct LengthVisitor;

impl Visitor<'_> for LengthVisitor {
    type Value = Length;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(r#"a number of dots (384), a percentage ("50%") or characters ("12ch")"#)
    }

    fn visit_u64<E: de::Error>(self, value: u64) -> Result<Length, E> {
        u16::try_from(value)
            .map(Length::Dots)
            .map_err(|_| E::invalid_value(de::Unexpected::Unsigned(value), &self))
    }

    fn visit_i64<E: de::Error>(self, value: i64) -> Result<Length, E> {
        u64::try_from(value)
            .map_err(|_| E::invalid_value(de::Unexpected::Signed(value), &self))
            .and_then(|value| self.visit_u64(value))
    }

    fn visit_str<E: de::Error>(self, value: &str) -> Result<Length, E> {
        let invalid = || E::invalid_value(de::Unexpected::Str(value), &self);
        if let Some(number) = value.strip_suffix('%') {
            match parse_canonical_u16(number).and_then(|percent| u8::try_from(percent).ok()) {
                Some(percent) if percent <= 100 => Ok(Length::Percent(percent)),
                _ => Err(invalid()),
            }
        } else if let Some(number) = value.strip_suffix("ch") {
            parse_canonical_u16(number)
                .map(Length::Chars)
                .ok_or_else(invalid)
        } else {
            Err(invalid())
        }
    }
}

/// Parses a canonical unsigned decimal: ASCII digits only, no leading zero
/// unless the value is exactly `"0"`, and a value that fits a `u16`.
fn parse_canonical_u16(number: &str) -> Option<u16> {
    if number.is_empty()
        || (number.len() > 1 && number.starts_with('0'))
        || !number.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    number.parse().ok()
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Length {
    fn schema_name() -> alloc::borrow::Cow<'static, str> {
        "Length".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "description": "A distance on paper: dots, a percentage of the parent, or characters of the current font.",
            "oneOf": [
                { "type": "integer", "minimum": 0, "maximum": 65535, "description": "Printer dots" },
                { "type": "string", "pattern": "^(0|[1-9][0-9]?|100)%$", "description": "Percentage of the parent, e.g. \"50%\"" },
                { "type": "string", "pattern": "^(0|[1-9][0-9]{0,3}|[1-5][0-9]{4}|6[0-4][0-9]{3}|65[0-4][0-9]{2}|655[0-2][0-9]|6553[0-5])ch$", "description": "Character cells, e.g. \"12ch\"" }
            ]
        })
    }
}
