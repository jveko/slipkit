//! slipkit: one API for receipt printers, any brand, any language.
//!
//! Describe a receipt as a [`Document`], pick a printer [`Profile`], and
//! slipkit decides how each part prints on that printer.
//!
//! # Raster fallback
//!
//! Every band first tries the printer's native commands. A band is a
//! horizontal strip of the receipt that prints as one unit. A band the profile
//! cannot reproduce exactly, such as an image, a character outside its code
//! pages, or text in a script that needs shaping, is drawn by a painter and
//! printed as a raster image. A painter is the font and drawing engine,
//! [`Painter`]. `encode` uses the bundled font only. `encode_with` takes a
//! caller's painter. `preview` and `preview_with` draw the Auto output as a
//! PNG. `RenderMode::Raster` draws every content band with neutral 12x24 cells
//! built from the paper width and dpi only, so equal media give equal output
//! whatever the brand. `RenderMode::Native` prints every band with the native
//! commands and reports a band that needs drawing as an error.
//!
//! # Features
//!
//! Enabled by default: `builtin-profiles`, `preview`, `bundled-font`.
//!
//! - `raster`: drawing and fallback
//! - `preview`: PNG preview, implies `raster`
//! - `bundled-font`: the bundled face for the default painter; without it the
//!   default painter cannot be created, so `encode` returns a render error when
//!   a band needs drawing and `preview` always returns a render error; use
//!   `preview_with` with a painter that has a font to preview
//! - `builtin-profiles`: profiles for common printers
//! - `schema`: the JSON schema for documents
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
    Document, Error, MAX_DEPTH, Node, Options, Profile, RenderMode, SCHEMA_VERSION, model, profile,
};

#[cfg(feature = "raster")]
use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
#[cfg(feature = "raster")]
use slipkit_core::protocol::Bitmap;
#[cfg(feature = "raster")]
use slipkit_core::raster::{BandImage, RasterError, Rasterize};

#[cfg(feature = "raster")]
pub use slipkit_render::Painter;

#[cfg(not(feature = "raster"))]
pub use slipkit_core::encode;

#[cfg(feature = "raster")]
thread_local! {
    static DEFAULT_PAINTER: std::cell::RefCell<Option<Result<Painter, String>>> =
        const { std::cell::RefCell::new(None) };
}

/// Runs `f` with this thread's bundled-font painter, creating it on first use.
#[cfg(feature = "raster")]
fn with_default_painter<T>(f: impl FnOnce(&Painter) -> T) -> Result<T, String> {
    DEFAULT_PAINTER.with(|cell| {
        let mut slot = cell.borrow_mut();
        match slot.get_or_insert_with(|| Painter::new().map_err(|error| error.to_string())) {
            Ok(painter) => Ok(f(painter)),
            Err(reason) => Err(reason.clone()),
        }
    })
}

/// Encodes a document as printer bytes, drawing what the printer cannot print
/// natively.
///
/// The document prints natively where the profile's command set reproduces
/// it. A band it cannot reproduce is drawn with the bundled font and printed
/// as a raster image. A character that no loaded font covers returns
/// [`Error::Invalid`] naming the character. Use [`encode_with`] to register
/// another face or to draw with system fonts.
///
/// In Auto mode the bundled painter is created once per thread and loaded only
/// when a band needs drawing, so a document that prints natively never loads a
/// font.
///
/// With [`RenderMode::Raster`] every content band is drawn with neutral 12x24
/// cells built from the paper width and dpi only. Equal media therefore give
/// equal output whatever the brand, while cuts and the cash drawer follow the
/// profile.
///
/// With [`RenderMode::Native`] every band must print with the profile's own
/// commands. A band that would need drawing is [`Error::Unsupported`], naming
/// the node, even though the bundled painter is available.
///
/// # Errors
///
/// Returns the validation and lowering errors of applying the document to the
/// profile, plus:
///
/// - [`Error::Invalid`] when the rasterizer cannot draw part of the document:
///   a missing glyph, a shaped line wider than its box, shaped ink outside the
///   box, or an image or symbol the painter rejects;
/// - [`Error::Render`] when it cannot draw at all, for example because the
///   page is too tall or wide to draw or the bundled font cannot be loaded;
/// - [`Error::Unsupported`] when the profile has no raster graphics and a band
///   must be drawn, the printer dpi does not fit the motion-unit command, a
///   text line is wider than the grid, or a code box is narrower than its
///   symbol;
/// - [`Error::Unsupported`] when an operation needs a capability the profile
///   does not report, a value does not fit its command, the text has no
///   mapping in the profile's code page (the table that maps bytes to
///   characters on the printer), or a StarPRNT profile does not use 203 dpi,
///   reported as `StarPRNT needs 203 dpi, got {dpi}`.
///
/// An error about a node names the node in [`Error::path()`].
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
/// let bytes = slipkit::encode(&document, &profile, slipkit::RenderMode::Auto)?;
/// assert!(bytes.starts_with(b"\x1B@"));
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
#[cfg(feature = "raster")]
pub fn encode(document: &Document, profile: &Profile, mode: RenderMode) -> Result<Vec<u8>, Error> {
    match mode {
        RenderMode::Raster => {
            with_default_painter(|painter| encode_with(document, profile, mode, painter))
                .map_err(|reason| Error::Render { path: None, reason })?
        }
        _ => {
            let options = Options::default().mode(mode);
            let ops = slipkit_core::to_ops_with(document, profile, &options, &DefaultRasterizer)?;
            slipkit_core::protocol::encode(&ops, profile)
        }
    }
}

/// Encodes a document as printer bytes with a supplied painter.
///
/// The caller's painter measures shaped text and draws every band the native
/// command set cannot reproduce, so it decides which characters the output can
/// hold. With [`RenderMode::Native`] it only measures shaped text, and a band
/// that needs drawing is [`Error::Unsupported`]. [`encode`] uses a painter with
/// the bundled font only. Use this function to register another face with
/// [`Painter::with_font_data`] or
/// [`Painter::add_font_data`], or to draw with system fonts from
/// [`Painter::with_system_fonts`].
///
/// # Errors
///
/// Returns the validation and lowering errors of applying the document to the
/// profile, plus:
///
/// - [`Error::Invalid`] when the rasterizer cannot draw part of the document:
///   a missing glyph, a shaped line wider than its box, shaped ink outside the
///   box, or an image or symbol the painter rejects;
/// - [`Error::Render`] when it cannot draw at all, for example because the
///   page is too tall or wide to draw;
/// - [`Error::Unsupported`] when the profile has no raster graphics and a band
///   must be drawn, the printer dpi does not fit the motion-unit command, a
///   text line is wider than the grid, or a code box is narrower than its
///   symbol;
/// - [`Error::Unsupported`] when an operation needs a capability the profile
///   does not report, a value does not fit its command, the text has no
///   mapping in the profile's code page (the table that maps bytes to
///   characters on the printer), or a StarPRNT profile does not use 203 dpi,
///   reported as `StarPRNT needs 203 dpi, got {dpi}`.
///
/// An error about a node names the node in [`Error::path()`].
///
/// # Examples
///
/// ```
/// # #[cfg(all(feature = "raster", feature = "builtin-profiles", feature = "bundled-font"))]
/// # {
/// let painter = slipkit::Painter::new().expect("the bundled font loads");
/// let document = slipkit::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// let profile = slipkit::profile::by_id("TM-T88V")?;
/// let bytes = slipkit::encode_with(&document, &profile, slipkit::RenderMode::Auto, &painter)?;
/// assert!(bytes.starts_with(b"\x1B@"));
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
///
/// Draw CJK text through the system fonts, which are only loaded at run time:
///
/// ```no_run
/// # #[cfg(all(feature = "raster", feature = "builtin-profiles"))]
/// # {
/// let painter = slipkit::Painter::with_system_fonts().expect("system fonts load");
/// let document = slipkit::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#,
/// )?;
/// let profile = slipkit::profile::by_id("TM-T88V")?;
/// let bytes = slipkit::encode_with(&document, &profile, slipkit::RenderMode::Auto, &painter)?;
/// assert!(bytes.len() > 4);
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
#[cfg(feature = "raster")]
pub fn encode_with(
    document: &Document,
    profile: &Profile,
    mode: RenderMode,
    painter: &Painter,
) -> Result<Vec<u8>, Error> {
    let options = Options::default().mode(mode);
    let ops = slipkit_core::to_ops_with(
        document,
        profile,
        &options,
        &slipkit_render::Rasterizer::new(painter),
    )?;
    slipkit_core::protocol::encode(&ops, profile)
}

/// Draws a document as a PNG preview for a printer.
///
/// The preview follows the [`RenderMode::Auto`] output. The document is
/// encoded for the profile, the printer bytes are decoded back into
/// operations, and the operations are drawn into a one-bit PNG. The image
/// width is the profile's printable width and its height is the paper length
/// after the last operation. Paper is white and printed dots are black.
///
/// The bundled font is used. Use [`preview_with`] to draw with a painter that
/// has other fonts registered. Nothing is sent to a printer.
///
/// A document from 65,536 up to
/// [`MAX_DOTS`](slipkit_core::layout::MAX_DOTS) dots encodes correctly, but the
/// preview fails because the page bitmap is at most 65,535 dots tall.
///
/// # Errors
///
/// Returns the errors of [`encode`] when the document cannot be printed,
/// [`Error::Unsupported`] when the preview needs an ESC/POS profile, and
/// [`Error::Render`] when the operations cannot be drawn, for example because
/// the page is too tall for a bitmap.
///
/// An error about a node names the node in [`Error::path()`].
///
/// # Examples
///
/// ```
/// let document = slipkit::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// # #[cfg(all(feature = "builtin-profiles", feature = "bundled-font"))]
/// # {
/// let profile = slipkit::profile::by_id("TM-T88V")?;
/// let png = slipkit::preview(&document, &profile)?;
/// assert_eq!(&png[..4], b"\x89PNG");
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
#[cfg(feature = "preview")]
pub fn preview(document: &Document, profile: &Profile) -> Result<Vec<u8>, Error> {
    with_default_painter(|painter| preview_with(document, profile, painter))
        .map_err(|reason| Error::Render { path: None, reason })?
}

/// Draws a document as a PNG preview with a supplied painter.
///
/// Like [`preview`], but the printer bytes come from [`encode_with`] and the
/// operations are drawn with the caller's painter, so one painter decides what
/// both steps can draw. Use it to register another face or to draw with system
/// fonts.
///
/// Nothing is sent to a printer.
///
/// A document from 65,536 up to
/// [`MAX_DOTS`](slipkit_core::layout::MAX_DOTS) dots encodes correctly, but the
/// preview fails because the page bitmap is at most 65,535 dots tall.
///
/// # Errors
///
/// Returns the errors of [`encode_with`] when the document cannot be printed,
/// [`Error::Unsupported`] when the profile protocol is not supported, because
/// the preview needs an ESC/POS profile, and [`Error::Render`] when the
/// operations cannot be drawn, for example because the page is too tall for a
/// bitmap.
///
/// An error about a node names the node in [`Error::path()`].
///
/// # Examples
///
/// ```
/// # #[cfg(all(
/// #     feature = "raster",
/// #     feature = "builtin-profiles",
/// #     feature = "bundled-font"
/// # ))]
/// # {
/// let painter = slipkit::Painter::new().expect("the bundled font loads");
/// let document = slipkit::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// let profile = slipkit::profile::by_id("TM-T88V")?;
/// let png = slipkit::preview_with(&document, &profile, &painter)?;
/// assert_eq!(&png[..4], b"\x89PNG");
/// # }
/// # Ok::<(), slipkit::Error>(())
/// ```
#[cfg(feature = "preview")]
pub fn preview_with(
    document: &Document,
    profile: &Profile,
    painter: &Painter,
) -> Result<Vec<u8>, Error> {
    let bytes = encode_with(document, profile, RenderMode::Auto, painter)?;
    if profile.protocol != slipkit_core::profile::Protocol::EscPos {
        return Err(Error::Unsupported {
            path: None,
            reason: String::from("preview needs an ESC/POS profile"),
        });
    }
    let ops = slipkit_core::protocol::escpos::decode(&bytes, profile);
    slipkit_render::render_png_with(painter, &ops, profile).map_err(|error| Error::Render {
        path: None,
        reason: error.to_string(),
    })
}

/// Draws fallback bands with the thread's bundled-font painter.
///
/// Lowering measures and draws through this value in [`RenderMode::Auto`], so
/// a document that prints natively never loads a font.
#[cfg(feature = "raster")]
struct DefaultRasterizer;

#[cfg(feature = "raster")]
impl TextMeasure for DefaultRasterizer {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        with_default_painter(|painter| painter.measure_shaped(text, style, profile, fit))
            // A zero width would let lowering skip the band as empty and drop
            // the text, so the band still reaches draw and reports the cached
            // render error.
            .unwrap_or_else(|_| MeasuredText {
                width: 1,
                lines: vec![text.to_owned()],
                line_height: 0,
            })
    }
}

#[cfg(feature = "raster")]
impl Rasterize for DefaultRasterizer {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        with_default_painter(|painter| slipkit_render::Rasterizer::new(painter).draw(profile, band))
            .map_err(RasterError::Render)?
    }
}

#[cfg(test)]
mod tests {
    /// The facade publishes the model's nesting limit.
    #[test]
    fn max_depth_matches_the_model_limit() {
        assert_eq!(super::MAX_DEPTH, 16);
        assert_eq!(super::MAX_DEPTH, slipkit_core::MAX_DEPTH);
    }
}
