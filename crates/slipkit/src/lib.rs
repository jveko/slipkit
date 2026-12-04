//! slipkit: one API for receipt printers, any brand, any language.
//!
//! Describe a receipt as a [`Document`], pick a printer [`Profile`], and
//! slipkit decides how each part prints on that printer.
//!
//! # Examples
//!
//! Parse a document:
//!
//! ```
//! let document = slipkit::Document::from_json(r#"{
//!     "schema": 1,
//!     "root": { "type": "column", "children": [
//!         { "type": "text", "content": "Hello" },
//!         { "type": "cut" }
//!     ]}
//! }"#)?;
//! assert_eq!(document.schema, slipkit::SCHEMA_VERSION);
//! # Ok::<(), slipkit::Error>(())
//! ```
//!
//! Encode it for a printer:
//!
//! ```
//! let document = slipkit::Document::from_json(r#"{
//!     "schema": 1,
//!     "root": { "type": "text", "content": "Hello" }
//! }"#)?;
//! # #[cfg(feature = "builtin-profiles")]
//! # {
//! let profile = slipkit::profile::by_id("TM-T88V")?;
//! let bytes = slipkit::encode(&document, &profile, slipkit::RenderMode::Auto)?;
//! assert!(bytes.starts_with(b"\x1B@"));
//! # }
//! # Ok::<(), slipkit::Error>(())
//! ```

pub use slipkit_core::{
    Document, Error, Node, Profile, RenderMode, SCHEMA_VERSION, encode, model, profile,
};

/// Draws a document as a PNG preview for a printer.
///
/// The preview follows the printer path. The document is encoded for the
/// profile, the printer bytes are decoded back into operations, and the
/// operations are drawn into a one-bit PNG. The image width is the profile's
/// printable width and its height is the paper length after the last
/// operation. Paper is white and printed dots are black.
///
/// Nothing is sent to a printer.
///
/// # Errors
///
/// Returns the same errors as [`encode`] when the document cannot be printed
/// natively, for example when it holds an image, because images need raster
/// output. Returns [`Error::Render`] when the operations cannot be drawn, for
/// example because the page is too tall for a bitmap.
///
/// # Examples
///
/// ```
/// let document = slipkit::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// # #[cfg(feature = "builtin-profiles")]
/// # {
/// let profile = slipkit::profile::by_id("TM-T88V")?;
/// let png = slipkit::preview(&document, &profile)?;
/// assert_eq!(&png[..4], b"\x89PNG");
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
#[cfg(feature = "preview")]
pub fn preview(document: &Document, profile: &Profile) -> Result<Vec<u8>, Error> {
    let bytes = encode(document, profile, RenderMode::Auto)?;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, profile);
    slipkit_render::render_png(&ops, profile).map_err(|error| Error::Render(error.to_string()))
}
