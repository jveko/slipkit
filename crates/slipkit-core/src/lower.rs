//! Turns laid-out documents into protocol-neutral print operations.
//!
//! Lowering is the bridge between the geometry from [`layout`] and the printer
//! command languages: every position and size comes from the layout, and this
//! module only decides which [`Op`]s reproduce them.
//!
//! A *band* is a group of content boxes that overlap vertically, such as the
//! cells of one row. The printer prints a band in one pass, so the ops for a
//! band are emitted together and then the paper moves down by the height the
//! band printed.
//!
//! The grid is defined in [`layout`]: the width the layout fills,
//! [`Layout::width`](layout::Layout::width). One cell is the width and height a
//! font gives a character, as [`Profile::cell`] reports it. Text starts on cell
//! boundaries, and a code box must sit close to the left edge, the center or the
//! right edge of the grid. A box that does not fit the grid cannot be printed.
//!
//! Positions and sizes are in motion units: the smallest movement the printer
//! can command. Lowering sets one unit to one dot by sending the profile dpi in
//! [`Op::MotionUnits`] after [`Op::Init`]. It also cancels Kanji mode and selects
//! the USA character set first, so the profile's single-byte code pages read the
//! bytes as their tables say.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};
use unicode_width::UnicodeWidthChar;

use crate::Document;
use crate::Error;
use crate::codepage;
use crate::layout::{self, PlacedLeaf, TextStyle};
use crate::model::{CutMode, Ecc, Font, Hri, Node, Overflow, TextAlign};
use crate::profile::{Profile, Protocol};
use crate::protocol::Op;
use crate::raster::{Rasterize, drawing_profile};
use crate::report::{RasterBand, RawCommand, Report, Substitution, SubstitutionKind};

/// Selects how a document becomes printer commands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[non_exhaustive]
pub enum RenderMode {
    /// Prints each part natively when the profile supports it.
    ///
    /// A band the native command set cannot express is drawn as a bitmap when
    /// a rasterizer is available, as with [`to_ops_with`]. Without one,
    /// [`to_ops`] returns [`Error::Unsupported`]. Native text keeps the
    /// profile's own cells and columns, so this mode's output depends on the
    /// profile.
    #[default]
    Auto,
    /// Draws every content band as a bitmap of dots.
    ///
    /// The drawing profile removes the printer's font, code page and column
    /// data, so for documents without raw nodes, equal media give equal raster
    /// bands whatever the brand. Cuts and the cash drawer still follow the
    /// printer's capabilities. This mode needs a rasterizer: [`to_ops`] returns
    /// [`Error::Unsupported`], and [`to_ops_with`] draws the bands.
    Raster,
    /// Prints every band with the printer's native commands.
    ///
    /// A band the native command set cannot express is [`Error::Unsupported`],
    /// naming the node that needs drawing, even when a rasterizer is supplied.
    /// A rasterizer still measures shaped text, as in [`RenderMode::Auto`], so
    /// a shaped band names the same node with and without one.
    Native,
}

/// Settings that select how a document becomes printer commands.
///
/// The options form a JSON object. [`Options::from_json`] reads them from a
/// string, and the derived [`Deserialize`] reads them from any deserializer.
/// An unknown field is an error, so a misspelled option is reported instead of
/// ignored. A field left out keeps its default: [`RenderMode::Auto`], three
/// blank lines before a cut on a profile whose cut command cuts at the current
/// position and none on a profile whose cut command feeds to the cutter, and a
/// 100 ms on, 500 ms off drawer pulse.
///
/// # Examples
///
/// ```
/// let options = slipkit_core::Options::from_json(
///     r#"{"mode":"native","cut_feed_lines":2,"drawer_on_ms":150,"drawer_off_ms":400}"#,
/// )?;
/// assert_eq!(options.mode, slipkit_core::RenderMode::Native);
/// assert_eq!(options.cut_feed_lines, Some(2));
/// assert_eq!(options.drawer_on_ms, 150);
/// assert_eq!(options.drawer_off_ms, 400);
/// # Ok::<(), slipkit_core::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct Options {
    /// How each band becomes printer commands.
    pub mode: RenderMode,
    /// Blank lines printed before a cut.
    ///
    /// When unset, a profile whose cut command feeds to the cutter prints none,
    /// and an ESC/POS profile whose cut command cuts at the current position
    /// prints three. StarPRNT ignores this field because its cut command feeds
    /// to the cutter itself. A set value always prints that many lines before a
    /// cut that reaches a cutter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_feed_lines: Option<u8>,
    /// Cash drawer pulse on time in milliseconds. Default 100.
    pub drawer_on_ms: u16,
    /// Cash drawer pulse off time in milliseconds. Default 500.
    pub drawer_off_ms: u16,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            mode: RenderMode::Auto,
            cut_feed_lines: None,
            drawer_on_ms: 100,
            drawer_off_ms: 500,
        }
    }
}

impl Options {
    /// Returns these options with `mode` selected.
    ///
    /// # Examples
    ///
    /// ```
    /// let options = slipkit_core::Options::default().mode(slipkit_core::RenderMode::Raster);
    /// assert_eq!(options.mode, slipkit_core::RenderMode::Raster);
    /// ```
    pub fn mode(mut self, mode: RenderMode) -> Self {
        self.mode = mode;
        self
    }

    /// Reads options from a string holding a JSON object.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Json`] when `json` is not a JSON object of options:
    /// malformed JSON, a value that is not an object, an unknown field, or an
    /// unknown mode name.
    ///
    /// # Examples
    ///
    /// ```
    /// let options = slipkit_core::Options::from_json(r#"{"mode":"raster"}"#)?;
    /// assert_eq!(options.mode, slipkit_core::RenderMode::Raster);
    /// # Ok::<(), slipkit_core::Error>(())
    /// ```
    pub fn from_json(json: &str) -> Result<Self, Error> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        if !value.is_object() {
            return Err(Error::Json(
                <serde_json::Error as serde::de::Error>::invalid_type(
                    serde::de::Unexpected::Other("a value that is not a JSON object"),
                    &"a JSON object of options",
                ),
            ));
        }
        Ok(serde_json::from_str(json)?)
    }
}

/// One emission point in the print stream.
///
/// Bands and controls are ordered by `(top, minimum document index)`, so
/// position decides first and document order breaks ties.
enum Emission {
    /// Content leaves sharing one band of strictly overlapping intervals.
    Band(Band),
    /// A control node at its placement.
    Control {
        /// Absolute top edge in printer dots.
        y: u32,
        /// Index of the leaf in the layout.
        index: usize,
    },
}

impl Emission {
    /// Absolute top edge of this emission point in printer dots.
    fn position(&self) -> u32 {
        match self {
            Self::Band(band) => band.top,
            Self::Control { y, .. } => *y,
        }
    }

    /// Sort key: position first, document order second.
    fn key(&self) -> (u32, usize) {
        match self {
            Self::Band(band) => (band.top, band.index),
            Self::Control { y, index } => (*y, *index),
        }
    }
}

/// Content leaves whose vertical intervals strictly overlap.
struct Band {
    /// Absolute top edge in printer dots.
    top: u32,
    /// Current bottom edge in printer dots, used while the band grows.
    bottom: u32,
    /// Smallest layout index among the members. Always a member.
    index: usize,
    /// Layout indices of the members, ascending by y, then document order.
    members: Vec<usize>,
}

impl Band {
    /// Starts a band at `placed`.
    fn start(placed: &PlacedLeaf<'_>, index: usize) -> Self {
        Self {
            top: placed.y,
            bottom: placed.y.saturating_add(placed.height),
            index,
            members: alloc::vec![index],
        }
    }

    /// Absorbs a leaf whose interval overlaps this band.
    fn grow(&mut self, placed: &PlacedLeaf<'_>, index: usize) {
        self.bottom = self.bottom.max(placed.y.saturating_add(placed.height));
        self.index = self.index.min(index);
        self.members.push(index);
    }
}

/// Printer state tracked between bands.
///
/// Values start at the defaults set by [`Op::Init`]. Text bands never emit
/// [`Op::Align`] because runs and gaps place the text. The code page starts
/// unknown because the power-on page is not trusted.
#[derive(Clone)]
pub(crate) struct State {
    /// Bold is active.
    pub(crate) bold: bool,
    /// Underline is active.
    pub(crate) underline: bool,
    /// White-on-black is active.
    pub(crate) invert: bool,
    /// Character magnification.
    pub(crate) size: [u8; 2],
    /// Selected font.
    pub(crate) font: Font,
    /// Selected line justification.
    pub(crate) align: TextAlign,
    /// Selected code page slot. `None` until one is set.
    pub(crate) page: Option<u8>,
    /// Custom line advance. `None` means the printer default.
    pub(crate) advance: Option<u8>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            bold: false,
            underline: false,
            invert: false,
            size: [1, 1],
            font: Font::A,
            align: TextAlign::Left,
            page: None,
            advance: None,
        }
    }
}

/// One printed line within a band row.
struct Run {
    /// First normal cell the run occupies.
    column: u32,
    /// Number of normal cells the run covers.
    cells: u32,
    /// Text to print.
    text: String,
    /// Text style of the run.
    style: TextStyle,
    /// Layout index of the leaf the run prints.
    leaf: usize,
}

/// Lowers `document` to the operations `profile` executes.
///
/// Every position and size comes from [`layout`]. Each band becomes the ops
/// that print it, and gaps between bands become [`Op::FeedDots`] moves. The
/// document is validated first, because documents built in code bypass the
/// checks [`Document::from_json`] performs.
///
/// A barcode prints at a 3-dot module. When the document does not fit, an
/// affected barcode prints at 2 dots instead.
///
/// The options select how bands print. Without a rasterizer,
/// [`RenderMode::Auto`] and [`RenderMode::Native`] both print only with native
/// commands, so a band that needs a bitmap fails with [`Error::Unsupported`].
/// Use [`to_ops_with`] to draw such bands.
///
/// # Errors
///
/// Returns [`Error::Invalid`] or [`Error::Schema`] when validation fails.
/// Returns [`Error::Render`] when the document is taller than
/// [`MAX_DOTS`](layout::MAX_DOTS), the limit the layout places exactly.
/// Returns [`Error::Unsupported`] when the mode is [`RenderMode::Raster`],
/// when the profile dpi is outside 1 to 255, the range of [`Op::MotionUnits`],
/// when a band cannot be printed with the native commands, or when a raw node
/// has no bytes for the profile's protocol, which names the protocol in the
/// reason. A band that needs raster output is always such an error in
/// [`RenderMode::Native`]. Examples are mixed fonts or sizes, a line wider
/// than the grid, overlapping text, unencodable text, text with a character
/// that is not one cell wide (such as a combining mark, a soft hyphen or a wide
/// character), an image, text in a script that needs shaping (shaping joins,
/// reorders or mirrors letters, and the native command set cannot do that),
/// and a QR code or barcode that the profile cannot print. An error about a
/// node names the node in [`Error::path()`].
///
/// # Examples
///
/// ```
/// # use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
/// let profile = Profile {
///     id: "example".into(),
///     name: "Example".into(),
///     vendor: "Example".into(),
///     notes: String::new(),
///     aliases: Vec::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities::default(),
/// };
/// let document = slipkit_core::Document::from_json(
///     r#"{"schema":1,"root":{"type":"feed","lines":1}}"#,
/// )?;
/// let options = slipkit_core::Options::default();
/// let ops = slipkit_core::to_ops(&document, &profile, &options)?;
/// assert!(matches!(ops.first(), Some(slipkit_core::protocol::Op::Init)));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn to_ops(document: &Document, profile: &Profile, options: &Options) -> Result<Vec<Op>, Error> {
    lower(document, profile, options, None).map(|lowered| lowered.ops)
}

/// Lowers `document` to the operations `profile` executes, drawing bands with
/// `rasterizer`.
///
/// With [`RenderMode::Auto`], every band first tries the native commands. A
/// band the printer cannot print exactly is described as a
/// [`BandImage`](crate::raster::BandImage) and drawn through `rasterizer`, then
/// printed as [`Op::Raster`] chunks. Native bands keep the profile's cells and
/// columns, and a drawn band aligns with them.
///
/// With [`RenderMode::Raster`], every content band is drawn on the drawing
/// profile, which keeps only the media.
///
/// With [`RenderMode::Native`], every band must print with the native commands,
/// so a band `rasterizer` could draw is [`Error::Unsupported`] instead. The
/// rasterizer still measures shaped text, so the error names the same node with
/// and without one.
///
/// A shaped text leaf is measured through `rasterizer`, which also implements
/// [`TextMeasure`](crate::layout::TextMeasure).
///
/// # Errors
///
/// Returns the validation errors of [`to_ops`], plus [`Error::Invalid`] with
/// the node path and field when the rasterizer reports that a part cannot be
/// drawn, and [`Error::Render`] when it cannot draw at all. A document taller
/// than [`MAX_DOTS`](layout::MAX_DOTS), the limit the layout places exactly, is
/// a render error. A band that needs raster output and a profile without raster
/// graphics also fail with [`Error::Unsupported`], and so does a raw node with
/// no bytes for the profile's protocol. An error about a node names the node
/// in [`Error::path()`].
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
/// use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
/// use slipkit_core::protocol::Bitmap;
/// use slipkit_core::raster::{BandImage, RasterError, Rasterize};
/// use slipkit_core::{Document, Options, RenderMode, to_ops_with};
/// # struct Blank;
/// # impl TextMeasure for Blank {
/// #     fn measure_shaped(
/// #         &self,
/// #         _text: &str,
/// #         _style: &TextStyle,
/// #         _profile: &Profile,
/// #         _fit: TextFit,
/// #     ) -> MeasuredText {
/// #         MeasuredText {
/// #             width: 0,
/// #             lines: Vec::new(),
/// #             line_height: 0,
/// #         }
/// #     }
/// # }
/// # impl Rasterize for Blank {
/// #     fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
/// #         Ok(Bitmap::new(band.width, band.height).expect("band size"))
/// #     }
/// # }
/// let profile = Profile {
///     id: "example".into(),
///     name: "Example".into(),
///     vendor: "Example".into(),
///     notes: String::new(),
///     aliases: Vec::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities {
///         bit_image_raster: true,
///         ..Capabilities::default()
///     },
/// };
/// let document = Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#,
/// )?;
/// let options = Options::default().mode(RenderMode::Raster);
/// let ops = to_ops_with(&document, &profile, &options, &Blank)?;
/// assert!(ops.iter().any(|op| matches!(op, slipkit_core::protocol::Op::Raster(_))));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn to_ops_with(
    document: &Document,
    profile: &Profile,
    options: &Options,
    rasterizer: &dyn Rasterize,
) -> Result<Vec<Op>, Error> {
    lower(document, profile, options, Some(rasterizer)).map(|lowered| lowered.ops)
}

/// The operations of one lowered document and a report of how they were made.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Lowered {
    /// The operations that print the document.
    pub ops: Vec<Op>,
    /// What lowering changed to print them.
    pub report: Report,
}

/// Lowers a document to operations and reports what it did.
///
/// The report lists the bands printed as raster images and the silent
/// substitutions lowering made, such as a cut printed as a feed. The
/// operations equal those of [`to_ops`] or [`to_ops_with`] for the same
/// arguments.
///
/// # Errors
///
/// Returns [`Error::Invalid`] or [`Error::Schema`] when validation fails,
/// [`Error::Render`] when the document exceeds the dot limit, a band exceeds
/// the bitmap size, or the rasterizer cannot draw, and [`Error::Unsupported`]
/// with the node path when a band cannot print, or when a raw node has no bytes
/// for the profile's protocol. [`RenderMode::Raster`] without a rasterizer, and
/// any [`RenderMode::Native`] band that would be drawn, are unsupported.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
/// use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
/// use slipkit_core::protocol::Bitmap;
/// use slipkit_core::raster::{BandImage, RasterError, Rasterize};
/// use slipkit_core::{Document, Options, RenderMode, lower};
/// # struct Blank;
/// # impl TextMeasure for Blank {
/// #     fn measure_shaped(
/// #         &self,
/// #         _text: &str,
/// #         _style: &TextStyle,
/// #         _profile: &Profile,
/// #         _fit: TextFit,
/// #     ) -> MeasuredText {
/// #         MeasuredText {
/// #             width: 0,
/// #             lines: Vec::new(),
/// #             line_height: 0,
/// #         }
/// #     }
/// # }
/// # impl Rasterize for Blank {
/// #     fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
/// #         Ok(Bitmap::new(band.width, band.height).expect("band size"))
/// #     }
/// # }
/// let profile = Profile {
///     id: "example".into(),
///     name: "Example".into(),
///     vendor: "Example".into(),
///     notes: String::new(),
///     aliases: Vec::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities {
///         bit_image_raster: true,
///         ..Capabilities::default()
///     },
/// };
/// let document = Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#,
/// )?;
/// let options = Options::default().mode(RenderMode::Raster);
/// let lowered = lower(&document, &profile, &options, Some(&Blank))?;
/// assert_eq!(lowered.report.raster_bands.len(), 1);
/// assert_eq!(
///     lowered.report.raster_bands[0].reason,
///     "the render mode draws every band"
/// );
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn lower(
    document: &Document,
    profile: &Profile,
    options: &Options,
    rasterizer: Option<&dyn Rasterize>,
) -> Result<Lowered, Error> {
    document.validate()?;
    let mode = options.mode;

    match mode {
        RenderMode::Raster if rasterizer.is_none() => {
            return Err(unsupported("raster output needs a rasterizer"));
        }
        _ => {}
    }

    let dpi = u8::try_from(profile.dpi())
        .ok()
        .filter(|dpi| *dpi > 0)
        .ok_or_else(|| unsupported("printer dpi does not fit the motion-unit command"))?;

    let drawing = match (mode, rasterizer) {
        (RenderMode::Raster, Some(_)) => Some(drawing_profile(profile)),
        _ => None,
    };
    let draw_profile = drawing.as_ref().unwrap_or(profile);
    let layout_profile = if mode == RenderMode::Raster {
        drawing.as_ref().expect("drawing profile")
    } else {
        profile
    };
    let measurer: Option<&dyn crate::layout::TextMeasure> = match rasterizer {
        Some(rasterizer) => Some(rasterizer),
        None => None,
    };
    // Paths for the report entries and errors of every pass, built once so a
    // document with many bands is not walked once per entry.
    let paths = crate::raster::node_paths(document);
    let mut quiet = layout::Quiet::Full;
    let mut module_plan = BTreeMap::new();
    // The codes that reserved clear space in the full pass. The successful
    // pass usually runs with the quiet reduced, so it records none.
    let mut full_quiet_nodes: Vec<*const Node> = Vec::new();
    loop {
        let run = layout::layout_pass(document, layout_profile, measurer, quiet, &module_plan);
        let retry_without_quiet = !run.quiet_nodes.is_empty();
        if quiet == layout::Quiet::Full {
            full_quiet_nodes = run.quiet_nodes;
        }
        match lower_layout(
            document,
            profile,
            options,
            rasterizer,
            draw_profile,
            (&run.layout, &paths),
            dpi,
        ) {
            Ok((ops, mut report)) => {
                let control = core::mem::take(&mut report.substitutions);
                let mut substitutions = Vec::new();
                for placed in &run.layout.leaves {
                    if module_plan.contains_key(&(placed.node as *const Node)) {
                        substitutions.push(Substitution {
                            node: recorded_path(&paths, placed.node),
                            kind: SubstitutionKind::BarcodeModule {
                                requested: 3,
                                printed: 2,
                            },
                        });
                    }
                }
                if quiet == layout::Quiet::Reduced {
                    for placed in &run.layout.leaves {
                        if full_quiet_nodes.contains(&(placed.node as *const Node)) {
                            substitutions.push(Substitution {
                                node: recorded_path(&paths, placed.node),
                                kind: SubstitutionKind::ClearSpaceDropped,
                            });
                        }
                    }
                }
                for placed in &run.layout.leaves {
                    if !placed.truncated {
                        continue;
                    }
                    let kind = match placed.style.overflow {
                        Some(Overflow::Clip) => SubstitutionKind::TextClipped,
                        Some(Overflow::Ellipsis) => SubstitutionKind::TextEllipsized,
                        _ => continue,
                    };
                    substitutions.push(Substitution {
                        node: recorded_path(&paths, placed.node),
                        kind,
                    });
                }
                substitutions.extend(control);
                report.substitutions = substitutions;
                return Ok(Lowered { ops, report });
            }
            Err(failure) => {
                if retry_without_quiet && failure.retry {
                    quiet = layout::Quiet::Reduced;
                    continue;
                }
                if failure.retry
                    && module_plan.is_empty()
                    && let Some(plan) = thin_plan(document, draw_profile, &run.layout)
                {
                    module_plan = plan;
                    quiet = layout::Quiet::Reduced;
                    continue;
                }
                return Err(failure.error);
            }
        }
    }
}

/// Returns the path `paths` records for `node`.
///
/// Every node of the document has an entry, and `root` stands in for a node
/// that does not, as [`crate::raster::leaf_path`] does.
fn recorded_path(paths: &BTreeMap<*const Node, String>, node: &Node) -> String {
    paths
        .get(&(node as *const Node))
        .cloned()
        .unwrap_or_else(|| String::from("root"))
}

/// A lowering pass that failed, and whether a retry can help.
struct PassError {
    /// The error the pass returned.
    error: Error,
    /// Whether reduced clear space can let the document print.
    retry: bool,
}

impl From<Error> for PassError {
    fn from(error: Error) -> Self {
        Self { error, retry: true }
    }
}

impl From<crate::raster::EmitError> for PassError {
    fn from(failure: crate::raster::EmitError) -> Self {
        let (error, retry) = failure.into_parts();
        Self { error, retry }
    }
}

/// Chooses the 2-dot module for barcodes the last pass could not fit.
///
/// A barcode at 3 dots is affected when its own right edge passes the paper,
/// when its symbol passes its box, when it has no explicit `style.width` and
/// its symbol passes the print grid, or when it shares a row ancestor with a
/// leaf whose box right edge passes the paper. Returns `None` when no barcode
/// is affected, so a third pass would change nothing.
fn thin_plan(
    document: &Document,
    profile: &Profile,
    laid: &layout::Layout<'_>,
) -> Option<BTreeMap<*const Node, u8>> {
    let paper = crate::raster::paper_width(profile, laid.width);
    let mut rows = BTreeMap::new();
    let mut stack = Vec::new();
    collect_rows(&document.root, &mut stack, &mut rows);
    let mut overflowing = BTreeSet::new();
    for placed in &laid.leaves {
        if u32::from(placed.x).saturating_add(u32::from(placed.width)) > paper
            && let Some(ancestors) = rows.get(&(placed.node as *const Node))
        {
            overflowing.extend(ancestors.iter().copied());
        }
    }
    let mut plan = BTreeMap::new();
    for placed in &laid.leaves {
        let Node::Barcode(barcode) = placed.node else {
            continue;
        };
        let natural = u32::from(crate::barcode::barcode_width(
            barcode.kind,
            &barcode.data,
            3,
            profile,
        ));
        let explicit = barcode.style.width.is_some();
        let grid = u32::from(laid.width);
        let own = u32::from(placed.x).saturating_add(natural) > paper
            || natural > u32::from(placed.width)
            || (!explicit && natural > grid);
        let sibling = rows
            .get(&(placed.node as *const Node))
            .is_some_and(|ancestors| ancestors.iter().any(|row| overflowing.contains(row)));
        if own || sibling {
            plan.insert(placed.node as *const Node, 2);
        }
    }
    (!plan.is_empty()).then_some(plan)
}

/// Records the row ancestors of every node pointer in a document.
fn collect_rows(
    node: &Node,
    stack: &mut Vec<*const Node>,
    rows: &mut BTreeMap<*const Node, Vec<*const Node>>,
) {
    rows.insert(node as *const Node, stack.clone());
    if let Node::Row(container) = node {
        stack.push(node as *const Node);
        for child in &container.children {
            collect_rows(child, stack, rows);
        }
        stack.pop();
    } else if let Node::Column(container) = node {
        for child in &container.children {
            collect_rows(child, stack, rows);
        }
    }
}

/// Turns one layout pass into operations, from the height check to the last
/// band, and reports what it printed.
fn lower_layout(
    document: &Document,
    profile: &Profile,
    options: &Options,
    rasterizer: Option<&dyn Rasterize>,
    draw_profile: &Profile,
    layout_paths: (&layout::Layout<'_>, &BTreeMap<*const Node, String>),
    dpi: u8,
) -> Result<(Vec<Op>, Report), PassError> {
    let (laid, paths) = layout_paths;
    let mut report = Report::default();
    let mut ops = alloc::vec![
        Op::Init,
        Op::KanjiMode(false),
        Op::InternationalCharacterSet(0),
        Op::MotionUnits {
            horizontal: dpi,
            vertical: dpi,
        },
    ];

    check_height(
        laid.height,
        laid.leaves
            .iter()
            .map(|placed| u64::from(placed.y) + u64::from(placed.height)),
    )?;

    // Fatal geometry is checked over the whole layout before any band is
    // probed or drawn, so document order cannot change which error is
    // reported. A profile without raster graphics is rejected here, after the
    // height check, matching the per-band gate.
    if rasterizer.is_some() {
        if options.mode == RenderMode::Raster
            && !profile.caps.bit_image_raster
            && laid.leaves.iter().any(|placed| is_content(placed.node))
        {
            return Err(unsupported(&format!("no raster graphics on {}", profile.id)).into());
        }
        for placed in &laid.leaves {
            crate::raster::check_geometry(document, placed, draw_profile, laid.width)?;
        }
    }

    // A code must print its whole symbol inside its box and the paper. The
    // width check runs in every render mode, after the height check and the
    // raster gate, and before any band is probed or drawn.
    for placed in &laid.leaves {
        crate::raster::check_code(document, placed, draw_profile, laid.width)?;
    }

    let mut cursor = 0_u32;
    let mut state = State::default();
    // The bottom of the last band that went through the raster path. A raster
    // band trims trailing empty lines, so the end of the document feeds the
    // rest of its layout bottom; a following control closes the gap instead.
    let mut trailing_fill: Option<u32> = None;
    for emission in collect_emissions(&laid.leaves) {
        let position = emission.position();
        if position > cursor {
            feed_dots(&mut ops, position - cursor);
        }
        match emission {
            Emission::Band(band) => {
                let bottom = band.bottom;
                let (advance, drawn) = match rasterizer {
                    Some(rasterizer) if options.mode == RenderMode::Raster => {
                        let drawn = crate::raster::emit_band(
                            &mut ops,
                            &crate::raster::BandJob {
                                document,
                                laid,
                                top: band.top,
                                members: &band.members,
                                target: profile,
                                draw_profile,
                            },
                            rasterizer,
                            &mut state,
                        )?;
                        (
                            u32::from(drawn.height),
                            Some((drawn, "the render mode draws every band")),
                        )
                    }
                    _ => {
                        let mut scratch_ops = Vec::new();
                        let mut scratch_state = state.clone();
                        match emit_band(
                            document,
                            &mut scratch_ops,
                            laid,
                            &band,
                            profile,
                            &mut scratch_state,
                        ) {
                            Ok(advance) => {
                                ops.append(&mut scratch_ops);
                                state = scratch_state;
                                (advance, None)
                            }
                            Err(NativeError::Fatal(error)) => return Err(error.into()),
                            Err(NativeError::Fallback { leaf, reason }) => match rasterizer {
                                Some(rasterizer) if options.mode != RenderMode::Native => {
                                    let drawn = crate::raster::emit_band(
                                        &mut ops,
                                        &crate::raster::BandJob {
                                            document,
                                            laid,
                                            top: band.top,
                                            members: &band.members,
                                            target: profile,
                                            draw_profile,
                                        },
                                        rasterizer,
                                        &mut state,
                                    )?;
                                    (u32::from(drawn.height), Some((drawn, reason)))
                                }
                                _ => {
                                    let path =
                                        crate::raster::leaf_path(document, laid.leaves[leaf].node);
                                    let error = unsupported_at(path, reason);
                                    // A native mode rejection is not layout
                                    // geometry, so reduced clear space cannot
                                    // turn it into printed output.
                                    return Err(if options.mode == RenderMode::Native {
                                        PassError {
                                            error,
                                            retry: false,
                                        }
                                    } else {
                                        error.into()
                                    });
                                }
                            },
                        }
                    }
                };
                // A band starts at the later of its top edge and the cursor.
                // Top and size are the ones the bitmap prints with, not the
                // layout box the band was grouped from.
                let top = cursor.max(band.top);
                let was_drawn = drawn.is_some();
                if let Some((bitmap, reason)) = drawn
                    && bitmap.bitmap_bytes > 0
                {
                    report.raster_bands.push(RasterBand {
                        nodes: band
                            .members
                            .iter()
                            .map(|&index| recorded_path(paths, laid.leaves[index].node))
                            .collect(),
                        top,
                        height: bitmap.height,
                        reason: String::from(reason),
                        bitmap_bytes: bitmap.bitmap_bytes,
                    });
                }
                // Rounding a line to the next row can print past the band's
                // bottom edge, so the next band starts from the cursor instead
                // of moving the paper backwards.
                cursor = advance_cursor(cursor, band.top, advance);
                trailing_fill = was_drawn.then_some(bottom);
            }
            Emission::Control { y, index } => {
                trailing_fill = None;
                match laid.leaves[index].node {
                    Node::Feed(feed) => {
                        if feed.lines > 0 {
                            restore_spacing(&mut ops, &mut state);
                            ops.push(Op::FeedLines(feed.lines));
                        }
                    }
                    Node::Cut(node) => {
                        restore_spacing(&mut ops, &mut state);
                        if let Some(kind) = cut(
                            &mut ops,
                            node.mode.unwrap_or(CutMode::Partial),
                            profile,
                            options,
                        ) {
                            report.substitutions.push(Substitution {
                                node: recorded_path(paths, laid.leaves[index].node),
                                kind,
                            });
                        }
                    }
                    Node::Drawer(drawer) => {
                        if profile.caps.pulse_standard {
                            validate_drawer(profile, options)?;
                            ops.push(Op::Drawer {
                                pin: drawer.pin.unwrap_or(2),
                                on_ms: options.drawer_on_ms,
                                off_ms: options.drawer_off_ms,
                            });
                        } else {
                            report.substitutions.push(Substitution {
                                node: recorded_path(paths, laid.leaves[index].node),
                                kind: SubstitutionKind::DrawerDropped,
                            });
                        }
                    }
                    Node::Raw(raw) => {
                        let path = recorded_path(paths, laid.leaves[index].node);
                        let (payload, field, label) = match profile.protocol {
                            Protocol::EscPos => (raw.escpos.as_deref(), "escpos", "ESC/POS"),
                            Protocol::StarPrnt => (raw.starprnt.as_deref(), "starprnt", "StarPRNT"),
                        };
                        let Some(payload) = payload else {
                            return Err(PassError {
                                error: unsupported_at(
                                    path,
                                    &format!("the document has no raw bytes for {label}"),
                                ),
                                retry: false,
                            });
                        };
                        let bytes = crate::image::decode(payload).ok_or_else(|| PassError {
                            error: Error::Invalid {
                                path: format!("{path}.{field}"),
                                reason: String::from("must be base64"),
                            },
                            retry: false,
                        })?;
                        let len = bytes.len();
                        ops.push(Op::Unknown(bytes));
                        report.raw_commands.push(RawCommand {
                            node: path,
                            bytes: len,
                        });
                        restore_after_raw(&mut ops, &mut state, profile, dpi);
                    }
                    _ => unreachable!("controls are the only leaves outside a band"),
                }
                cursor = advance_cursor(cursor, y, 0);
            }
        }
    }

    if let Some(bottom) = trailing_fill {
        feed_dots(&mut ops, bottom.saturating_sub(cursor));
    }
    restore_spacing(&mut ops, &mut state);
    Ok((ops, report))
}

/// Encodes `document` as printer bytes for `profile`.
///
/// Lowers the document with [`to_ops`] and serializes the operations with
/// [`crate::protocol::encode`].
///
/// # Errors
///
/// Returns the same errors as [`to_ops`], plus the encoder errors of
/// [`crate::protocol::encode`]. That includes [`Error::Unsupported`] for a raw
/// node with no bytes for the profile's protocol. A document taller than
/// [`MAX_DOTS`](layout::MAX_DOTS), the limit the layout places exactly, is a
/// render error. Both encoders return [`Error::Unsupported`] when an operation
/// needs a capability the profile does not report or a value does not fit its
/// command. The StarPRNT encoder also needs a 203 dpi profile and reports
/// `StarPRNT needs 203 dpi, got {dpi}` for any other resolution from 1 to 255,
/// because above 255 the motion-unit command fails first. A profile that omits
/// a resolution counts as 203 dpi. An error about a node names the node in
/// [`Error::path()`].
///
/// # Examples
///
/// ```
/// # use slipkit_core::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
/// let profile = Profile {
///     id: "example".into(),
///     name: "Example".into(),
///     vendor: "Example".into(),
///     notes: String::new(),
///     aliases: Vec::new(),
///     protocol: Protocol::EscPos,
///     media: Media {
///         kind: MediaKind::Roll,
///         dpi: Some(203),
///         width_mm: None,
///         width_dots: Some(576),
///     },
///     fonts: Vec::new(),
///     code_pages: Vec::new(),
///     caps: Capabilities::default(),
/// };
/// let document = slipkit_core::Document::from_json(
///     r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#,
/// )?;
/// let options = slipkit_core::Options::default();
/// let bytes = slipkit_core::encode(&document, &profile, &options)?;
/// assert!(bytes.starts_with(b"\x1B@"));
/// # Ok::<(), slipkit_core::Error>(())
/// ```
pub fn encode(document: &Document, profile: &Profile, options: &Options) -> Result<Vec<u8>, Error> {
    let ops = to_ops(document, profile, options)?;
    crate::protocol::encode(&ops, profile)
}

/// Rejects a layout taller than [`MAX_DOTS`](layout::MAX_DOTS).
///
/// `height` is the layout height and `bottoms` is each leaf's bottom edge. The
/// comparison uses `u64`, so a saturated `u32` value cannot wrap.
fn check_height(height: u32, bottoms: impl Iterator<Item = u64>) -> Result<(), Error> {
    let required = bottoms.fold(u64::from(height), u64::max);
    if required > u64::from(layout::MAX_DOTS) {
        return Err(Error::Render {
            path: None,
            reason: format!(
                "the document is {required} dots tall, the limit is {} dots",
                layout::MAX_DOTS
            ),
        });
    }
    Ok(())
}

/// Whether a node prints as a band member.
fn is_content(node: &Node) -> bool {
    matches!(
        node,
        Node::Text(_) | Node::Divider(_) | Node::Image(_) | Node::Qr(_) | Node::Barcode(_)
    )
}

/// Collects bands and controls in emission order. Spacers take no part.
///
/// A band is a connected component of strictly overlapping vertical intervals
/// over content leaves. Intervals that only touch stay in separate bands, and
/// controls never join one.
fn collect_emissions(leaves: &[PlacedLeaf<'_>]) -> Vec<Emission> {
    let mut content: Vec<usize> = leaves
        .iter()
        .enumerate()
        .filter(|(_, placed)| is_content(placed.node))
        .map(|(index, _)| index)
        .collect();
    content.sort_unstable_by_key(|&index| (leaves[index].y, index));

    let mut emissions = Vec::new();
    let mut open: Option<Band> = None;
    for index in content {
        let placed = &leaves[index];
        let top = placed.y;
        if let Some(band) = open.as_mut()
            && placed.height > 0
            && top < band.bottom
        {
            band.grow(placed, index);
        } else {
            if let Some(band) = open.take() {
                emissions.push(Emission::Band(band));
            }
            open = Some(Band::start(placed, index));
        }
    }
    if let Some(band) = open {
        emissions.push(Emission::Band(band));
    }

    for (index, placed) in leaves.iter().enumerate() {
        if matches!(
            placed.node,
            Node::Feed(_) | Node::Cut(_) | Node::Drawer(_) | Node::Raw(_)
        ) {
            emissions.push(Emission::Control { y: placed.y, index });
        }
    }

    emissions.sort_unstable_by_key(Emission::key);
    emissions
}

/// Why a native attempt did not print a band.
enum NativeError {
    /// The band can be drawn instead. The reason is reported with the
    /// culprit's path when the band cannot be drawn, either because no
    /// rasterizer is available or because the mode is [`RenderMode::Native`].
    Fallback {
        /// Layout index of the leaf that caused the fallback.
        leaf: usize,
        /// What the native commands cannot print.
        reason: &'static str,
    },
    /// The document cannot print this band at all.
    Fatal(Error),
}

/// Emits one content band and returns the vertical advance it printed, in dots.
///
/// A band holds either text and dividers or exactly one native code. The
/// printer cannot mix the two, nor print an image natively, so those bands
/// fall back to drawing.
fn emit_band(
    document: &Document,
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    band: &Band,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, NativeError> {
    let mut code = None;
    let mut second_code = None;
    let mut has_text = false;
    for &index in &band.members {
        match laid.leaves[index].node {
            Node::Text(_) | Node::Divider(_) => has_text = true,
            Node::Qr(_) | Node::Barcode(_) => {
                if code.is_none() {
                    code = Some(index);
                } else if second_code.is_none() {
                    second_code = Some(index);
                }
            }
            Node::Image(_) => {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "an image needs raster output",
                });
            }
            _ => unreachable!("bands hold content leaves only"),
        }
    }
    if let Some(second) = second_code {
        // The second code in band-member order names the error. Members sort
        // by top edge, then document order, so this is the second code by top
        // edge, whatever its layout index.
        return Err(NativeError::Fallback {
            leaf: second,
            reason: "a line contains more than one code",
        });
    }
    if let Some(index) = code {
        if has_text {
            return Err(NativeError::Fallback {
                leaf: index,
                reason: "a line mixes text with another node kind",
            });
        }
        return emit_code_band(document, ops, laid, index, profile, state);
    }
    emit_text_band(document, ops, laid, band, profile, state)
}

/// Emits one text band and returns the vertical advance it printed, in dots.
///
/// Every line is placed by snapping the layout box onto the printer's cell
/// grid. A line outside its box or the print grid cannot print at all, while
/// the other failures can fall back to drawing.
fn emit_text_band(
    document: &Document,
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    band: &Band,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, NativeError> {
    // Bands start from one content leaf and only grow, so `index` is always a
    // member and there is always at least one member to read the style from.
    let first = band.index;

    // Fatal geometry is shared with the raster path, so the presence of a
    // rasterizer and the member order cannot change the classification.
    for &index in &band.members {
        crate::raster::check_text_geometry(document, &laid.leaves[index], profile, laid.width)
            .map_err(NativeError::Fatal)?;
    }

    let font = laid.leaves[first].style.font;
    let size = laid.leaves[first].style.size;
    for &index in &band.members {
        let style = laid.leaves[index].style;
        if style.font != font || style.size != size {
            return Err(NativeError::Fallback {
                leaf: index,
                reason: "a line mixes fonts or character sizes",
            });
        }
    }

    let max = profile.max_magnification();
    if size[0] > max || size[1] > max {
        // Every member shares the first member's size, so the first member is
        // the leaf over the limit.
        return Err(NativeError::Fallback {
            leaf: first,
            reason: "character size needs raster output on this printer",
        });
    }

    let cell = profile.cell(font);
    let char_width = u32::from(cell.width) * u32::from(size[0]);
    let advance = profile.line_advance(font, size[1]);
    let advance_byte = u8::try_from(advance).map_err(|_| NativeError::Fallback {
        leaf: first,
        reason: "line advance exceeds 255 motion units",
    })?;
    let advance_dots = u32::from(advance);

    // Shaped scripts may encode in the printer's pages but print unjoined or
    // in the wrong order, so they are rejected before a page is chosen.
    let mut fills: Vec<String> = Vec::new();
    for &index in &band.members {
        match laid.leaves[index].node {
            Node::Text(text) => {
                if crate::text::needs_shaping(&text.content) {
                    return Err(NativeError::Fallback {
                        leaf: index,
                        reason: COMPLEX_SCRIPT,
                    });
                }
            }
            Node::Divider(divider) => {
                let fill = divider.fill.unwrap_or('-');
                if crate::text::needs_shaping_char(fill) {
                    return Err(NativeError::Fallback {
                        leaf: index,
                        reason: COMPLEX_SCRIPT,
                    });
                }
                let mut text = String::new();
                text.push(fill);
                fills.push(text);
            }
            _ => unreachable!("text bands hold text and dividers only"),
        }
    }

    // The printer advances one cell per byte, so a natively printed line must
    // be one cell per character. Anything else would print at the wrong
    // position or as a substitute glyph.
    let not_one_cell = |text: &str| {
        text.chars()
            .any(|character| UnicodeWidthChar::width(character) != Some(1))
    };
    for &index in &band.members {
        let offending = match laid.leaves[index].node {
            Node::Text(_) => laid.leaves[index]
                .lines
                .iter()
                .any(|line| not_one_cell(line)),
            Node::Divider(divider) => {
                let mut buffer = [0; 4];
                let fill = divider.fill.unwrap_or('-').encode_utf8(&mut buffer);
                not_one_cell(fill)
            }
            _ => unreachable!("text bands hold text and dividers only"),
        };
        if offending {
            return Err(NativeError::Fallback {
                leaf: index,
                reason: NOT_ONE_CELL,
            });
        }
    }

    let cell_width = u32::from(cell.width);
    let grid_cells = u32::from(laid.width) / cell_width;
    let mut rows: BTreeMap<u32, Vec<Run>> = BTreeMap::new();
    for &index in &band.members {
        let placed = &laid.leaves[index];
        let first_row = snap(placed.y - band.top, advance_dots);
        match placed.node {
            Node::Text(_) => {
                for (offset, line) in placed.lines.iter().enumerate() {
                    let row = first_row + u32::try_from(offset).unwrap_or(u32::MAX);
                    let runs = rows.entry(row).or_default();
                    if line.is_empty() {
                        continue;
                    }
                    let placed_line =
                        crate::raster::cell_line(placed, line, cell_width, grid_cells, || {
                            crate::raster::leaf_path(document, placed.node)
                        })
                        .map_err(NativeError::Fatal)?;
                    runs.push(Run {
                        column: placed_line.column,
                        cells: placed_line.cells,
                        text: line.clone(),
                        style: placed.style,
                        leaf: index,
                    });
                }
            }
            Node::Divider(divider) => {
                let runs = rows.entry(first_row).or_default();
                let column = snap(u32::from(placed.x), cell_width);
                let count = (u32::from(placed.width) / char_width)
                    .min(grid_cells.saturating_sub(column) / u32::from(size[0]));
                if count > 0 {
                    let text: String = core::iter::repeat_n(
                        divider.fill.unwrap_or('-'),
                        usize::try_from(count).unwrap_or(usize::MAX),
                    )
                    .collect();
                    runs.push(Run {
                        column,
                        cells: count * u32::from(size[0]),
                        text,
                        style: placed.style,
                        leaf: index,
                    });
                }
            }
            _ => unreachable!("text bands hold text and dividers only"),
        }
    }

    for runs in rows.values_mut() {
        runs.sort_unstable_by_key(|run| run.column);
        let mut end = 0_u32;
        for run in runs.iter() {
            if run.column < end {
                return Err(NativeError::Fallback {
                    leaf: run.leaf,
                    reason: "text overlaps after snapping to the cell grid",
                });
            }
            end = run.column + run.cells;
        }
    }

    let mut texts: Vec<&str> = Vec::new();
    for &index in &band.members {
        if matches!(laid.leaves[index].node, Node::Text(_)) {
            texts.extend(laid.leaves[index].lines.iter().map(String::as_str));
        }
    }
    texts.extend(fills.iter().map(String::as_str));
    let Some(page) = codepage::choose(profile, &texts) else {
        // Name the first leaf whose own content no page encodes, so the
        // reported node is the one a reader can fix. When each leaf encodes
        // alone but no single page covers the band, the band's first leaf
        // stands in.
        let mut culprit = None;
        for &index in &band.members {
            let failed = match laid.leaves[index].node {
                Node::Text(_) => laid.leaves[index]
                    .lines
                    .iter()
                    .any(|line| !line.is_empty() && codepage::choose(profile, &[line]).is_none()),
                Node::Divider(divider) => {
                    let mut buffer = [0; 4];
                    let fill = divider.fill.unwrap_or('-').encode_utf8(&mut buffer);
                    codepage::choose(profile, &[fill]).is_none()
                }
                _ => false,
            };
            if failed {
                culprit = Some(index);
                break;
            }
        }
        return Err(NativeError::Fallback {
            leaf: culprit.unwrap_or(first),
            reason: "text cannot be encoded in any code page of this printer",
        });
    };

    if state.font != font {
        ops.push(Op::Font(font));
        state.font = font;
        state.page = None;
    }
    if state.page != Some(page) {
        ops.push(Op::CodePage(page));
        state.page = Some(page);
    }
    if state.advance != Some(advance_byte) {
        ops.push(Op::LineSpacing(advance_byte));
        state.advance = Some(advance_byte);
    }

    let row_count = rows.keys().next_back().map_or(0, |&row| row + 1);
    for row in 0..row_count {
        if let Some(runs) = rows.remove(&row) {
            emit_row(ops, state, runs);
        }
        ops.push(Op::LineFeed);
    }
    Ok(row_count * advance_dots)
}

/// Emits one native code band and returns the drawn height in dots.
///
/// The symbol replaces the line, so the cursor advances by the box height and
/// no line feed follows. Alignment comes from the placed box because the
/// printer only knows left, center and right.
fn emit_code_band(
    document: &Document,
    ops: &mut Vec<Op>,
    laid: &layout::Layout<'_>,
    index: usize,
    profile: &Profile,
    state: &mut State,
) -> Result<u32, NativeError> {
    let placed = &laid.leaves[index];
    let op = match placed.node {
        Node::Qr(qr) => {
            let ecc = qr.ecc.unwrap_or(Ecc::M);
            let module = qr.module.unwrap_or(6);
            crate::raster::check_symbol(
                placed.width,
                crate::layout::qr_size(&qr.data, ecc, module),
                "a QR code",
                module,
                || crate::raster::leaf_path(document, placed.node),
            )
            .map_err(NativeError::Fatal)?;
            if !profile.caps.qr {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "a QR code needs raster output on this printer",
                });
            }
            if module > profile.max_qr_module() {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "QR module size needs raster output on this printer",
                });
            }
            let version = crate::qr::version(ecc, qr.data.len());
            if version > profile.max_qr_version() {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "QR symbol version needs raster output on this printer",
                });
            }
            Op::Qr {
                data: qr.data.clone(),
                module,
                ecc,
            }
        }
        Node::Barcode(barcode) => {
            let module = placed.barcode_module.unwrap_or(3);
            crate::raster::check_symbol(
                placed.width,
                crate::barcode::barcode_width(barcode.kind, &barcode.data, module, profile),
                "a barcode",
                module,
                || crate::raster::leaf_path(document, placed.node),
            )
            .map_err(NativeError::Fatal)?;
            if !profile.caps.barcode_b {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "a barcode needs raster output on this printer",
                });
            }
            let hri = barcode.hri.unwrap_or(Hri::Below);
            if !profile.supports_hri(hri) {
                return Err(NativeError::Fallback {
                    leaf: index,
                    reason: "barcode text above the bars needs raster output on this printer",
                });
            }
            // `to_ops` validates the height to 1 to 255 first, so this
            // conversion cannot fail. `map_err` keeps it total without a panic.
            let height = u8::try_from(barcode.height.unwrap_or(80)).map_err(|_| {
                NativeError::Fatal(unsupported_at(
                    crate::raster::leaf_path(document, placed.node),
                    "barcode height is outside 1 to 255",
                ))
            })?;
            Op::Barcode {
                kind: barcode.kind,
                data: barcode.data.clone(),
                height,
                hri,
                module,
            }
        }
        _ => unreachable!("code bands hold one code leaf"),
    };

    let tolerance = u32::from(profile.cell(Font::A).width) / 2;
    let align = code_alignment(
        placed,
        laid.width,
        tolerance,
        || crate::raster::leaf_path(document, placed.node),
        index,
    )?;

    reset_style(ops, state);
    if state.align != align {
        ops.push(Op::Align(align));
        state.align = align;
    }
    ops.push(op);
    if state.align != TextAlign::Left {
        ops.push(Op::Align(TextAlign::Left));
        state.align = TextAlign::Left;
    }
    Ok(placed.height)
}

/// Error message for a code box the print grid cannot classify.
pub(crate) const CODE_ALIGNMENT: &str =
    "a code is not left-, centered or right-aligned on the print grid";

/// Classifies a code box as left, center or right on the native grid.
///
/// The nearest keyword within `tolerance` wins, ties keeping the
/// left/center/right order. A box wider than the grid, or one no keyword fits,
/// is unsupported.
fn code_alignment(
    placed: &PlacedLeaf<'_>,
    grid: u16,
    tolerance: u32,
    path: impl FnOnce() -> String,
    leaf: usize,
) -> Result<TextAlign, NativeError> {
    let width = u32::from(placed.width);
    let grid = u32::from(grid);
    if width > grid {
        return Err(NativeError::Fatal(unsupported_at(path(), CODE_ALIGNMENT)));
    }
    let x = u32::from(placed.x);
    let mut best: Option<(u32, TextAlign)> = None;
    for (distance, align) in [
        (x, TextAlign::Left),
        (((grid - width) / 2).abs_diff(x), TextAlign::Center),
    ] {
        if distance <= tolerance && best.is_none_or(|(nearest, _)| distance < nearest) {
            best = Some((distance, align));
        }
    }
    if let Some(distance) = grid.checked_sub(x.saturating_add(width))
        && distance <= tolerance
        && best.is_none_or(|(nearest, _)| distance < nearest)
    {
        best = Some((distance, TextAlign::Right));
    }
    best.map(|(_, align)| align).ok_or(NativeError::Fallback {
        leaf,
        reason: CODE_ALIGNMENT,
    })
}

/// Turns off bold, underline and inverted text.
fn clear_styles(ops: &mut Vec<Op>, state: &mut State) {
    if state.bold {
        ops.push(Op::Bold(false));
        state.bold = false;
    }
    if state.underline {
        ops.push(Op::Underline(false));
        state.underline = false;
    }
    if state.invert {
        ops.push(Op::Invert(false));
        state.invert = false;
    }
}

/// Resets size and run styles so a code draws at its deterministic extent.
fn reset_style(ops: &mut Vec<Op>, state: &mut State) {
    clear_styles(ops, state);
    if state.size != [1, 1] {
        ops.push(Op::Size {
            width: 1,
            height: 1,
        });
        state.size = [1, 1];
    }
}

/// Emits one row: padding gaps with unstyled spaces and runs with their style.
fn emit_row(ops: &mut Vec<Op>, state: &mut State, runs: Vec<Run>) {
    let mut cursor = 0_u32;
    for run in runs {
        let end = run.column + run.cells;
        if run.column > cursor {
            emit_padding(ops, state, run.column - cursor, run.style.size[1]);
        }
        emit_run(ops, state, run);
        cursor = end;
    }
}

/// Emits unstyled single-width spaces filling `cells` normal cells.
fn emit_padding(ops: &mut Vec<Op>, state: &mut State, cells: u32, height: u8) {
    clear_styles(ops, state);
    let size = [1, height];
    if state.size != size {
        ops.push(Op::Size {
            width: size[0],
            height: size[1],
        });
        state.size = size;
    }
    let spaces = " ".repeat(usize::try_from(cells).unwrap_or(usize::MAX));
    ops.push(Op::Text(spaces));
}

/// Emits one run after applying its size and style differences.
fn emit_run(ops: &mut Vec<Op>, state: &mut State, run: Run) {
    let style = run.style;
    if state.size != style.size {
        ops.push(Op::Size {
            width: style.size[0],
            height: style.size[1],
        });
        state.size = style.size;
    }
    if state.bold != style.bold {
        ops.push(Op::Bold(style.bold));
        state.bold = style.bold;
    }
    if state.underline != style.underline {
        ops.push(Op::Underline(style.underline));
        state.underline = style.underline;
    }
    if state.invert != style.invert {
        ops.push(Op::Invert(style.invert));
        state.invert = style.invert;
    }
    ops.push(Op::Text(run.text));
}

/// Restores the default line advance if a custom one is active.
fn restore_spacing(ops: &mut Vec<Op>, state: &mut State) {
    if state.advance.take().is_some() {
        ops.push(Op::LineSpacingDefault);
    }
}

/// Restores the settings a raw command can change that lowering tracks.
fn restore_after_raw(ops: &mut Vec<Op>, state: &mut State, profile: &Profile, dpi: u8) {
    ops.push(Op::KanjiMode(false));
    ops.push(Op::InternationalCharacterSet(0));
    ops.push(Op::MotionUnits {
        horizontal: dpi,
        vertical: dpi,
    });
    ops.push(Op::Bold(false));
    ops.push(Op::Underline(false));
    ops.push(Op::Invert(false));
    ops.push(Op::Size {
        width: 1,
        height: 1,
    });
    ops.push(Op::Font(Font::A));
    ops.push(Op::Align(TextAlign::Left));
    ops.push(Op::LineSpacingDefault);
    match profile.protocol {
        Protocol::EscPos => {}
        Protocol::StarPrnt => ops.push(Op::Unknown(alloc::vec![0x1B, b'z', 1])),
    }
    *state = State::default();
}

/// Error message for text in a script that needs shaped output.
const COMPLEX_SCRIPT: &str = "text in a script that needs shaping needs raster output";

/// Error message for text the native one-cell character model cannot print.
const NOT_ONE_CELL: &str = "text has characters that are not one cell wide";

/// Integer round-half-up: `(value + unit / 2) / unit`.
pub(crate) fn snap(value: u32, unit: u32) -> u32 {
    (value + unit / 2) / unit
}

/// Moves the cursor after printing at `top`, never backwards.
///
/// Rounding a line to the next row can print past the band's bottom edge, so
/// the next band's top edge may sit above the cursor. The band starts at the
/// cursor and adds its printed height.
fn advance_cursor(cursor: u32, top: u32, advance: u32) -> u32 {
    cursor.max(top) + advance
}

/// Emits a gap as [`Op::FeedDots`] chunks of at most 255 motion units.
fn feed_dots(ops: &mut Vec<Op>, mut dots: u32) {
    while dots > 0 {
        let chunk = dots.min(255) as u8;
        ops.push(Op::FeedDots(chunk));
        dots -= u32::from(chunk);
    }
}

/// Checks the drawer pulse timings against the profile's protocol.
///
/// ESC/POS sends each time in 2 ms units, so it must be even and at most
/// 510 ms; 0 sends no pulse. StarPRNT sends them in 10 ms units, so each must
/// be a multiple of 10 from 10 to 1270 ms. The encoders repeat these checks for
/// callers that build operations themselves.
fn validate_drawer(profile: &Profile, options: &Options) -> Result<(), PassError> {
    let check = |path: &'static str, ms: u16| -> Result<(), PassError> {
        let (valid, rule) = match profile.protocol {
            Protocol::EscPos => (
                ms <= 510 && ms.is_multiple_of(2),
                "must be even, at most 510",
            ),
            Protocol::StarPrnt => (
                (10..=1270).contains(&ms) && ms.is_multiple_of(10),
                "must be a multiple of 10, from 10 to 1270",
            ),
        };
        if valid {
            return Ok(());
        }
        Err(PassError {
            error: Error::Invalid {
                path: String::from(path),
                reason: format!("drawer pulse of {ms} ms ({rule})"),
            },
            retry: false,
        })
    };
    check("options.drawer_on_ms", options.drawer_on_ms)?;
    check("options.drawer_off_ms", options.drawer_off_ms)
}

/// Emits a cut, falling back to the mode the profile supports.
///
/// Returns the substitution when the printed cut differs from the requested
/// one.
fn cut(
    ops: &mut Vec<Op>,
    requested: CutMode,
    profile: &Profile,
    options: &Options,
) -> Option<SubstitutionKind> {
    let supported = |mode: CutMode| match mode {
        CutMode::Full => profile.caps.cut_full,
        CutMode::Partial => profile.caps.cut_partial,
    };
    let chosen = if supported(requested) {
        Some(requested)
    } else {
        let alternate = match requested {
            CutMode::Full => CutMode::Partial,
            CutMode::Partial => CutMode::Full,
        };
        supported(alternate).then_some(alternate)
    };

    match chosen {
        Some(mode) => {
            let feed = match profile.protocol {
                Protocol::StarPrnt => None,
                Protocol::EscPos => options
                    .cut_feed_lines
                    .or_else(|| (!profile.caps.cut_feeds_to_cutter).then_some(3)),
            };
            if let Some(lines) = feed.filter(|lines| *lines > 0) {
                ops.push(Op::FeedLines(lines));
            }
            ops.push(Op::Cut(mode));
            (mode != requested).then_some(SubstitutionKind::CutMode {
                requested,
                printed: mode,
            })
        }
        None if profile.protocol == Protocol::StarPrnt && profile.caps.tear_bar => {
            ops.push(Op::TearOff);
            Some(SubstitutionKind::CutAsTearOff)
        }
        None => {
            ops.push(Op::FeedLines(4));
            Some(SubstitutionKind::CutAsFeed { lines: 4 })
        }
    }
}

/// Builds an unsupported-feature error.
pub(crate) fn unsupported(message: &str) -> Error {
    Error::Unsupported {
        path: None,
        reason: String::from(message),
    }
}

/// Builds an unsupported-feature error naming the node at `path`.
pub(crate) fn unsupported_at(path: String, message: &str) -> Error {
    Error::Unsupported {
        path: Some(path),
        reason: String::from(message),
    }
}

#[cfg(test)]
mod tests {
    use super::{State, advance_cursor, check_height, snap};
    use crate::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
    use crate::model::TextAlign;
    use crate::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
    use crate::protocol::Bitmap;
    use crate::raster::{BandImage, RasterError, Rasterize};
    use alloc::string::String;
    use alloc::vec::Vec;

    #[test]
    fn half_row_offsets_round_up() {
        assert_eq!(snap(15, 30), 1);
        assert_eq!(snap(14, 30), 0);
        assert_eq!(snap(45, 30), 2);
    }

    #[test]
    fn a_half_row_overrun_advances_from_the_cursor() {
        // Rounding a line to the next row can leave a band's top half a row
        // above the cursor. The next band then prints from the cursor.
        assert_eq!(advance_cursor(60, 45, 30), 90);
        // A control never adds height, so it only keeps the cursor in place.
        assert_eq!(advance_cursor(60, 45, 0), 60);
    }

    #[test]
    fn the_height_guard_pins_its_boundary() {
        assert!(check_height(16_777_216, [].into_iter()).is_ok());
        assert!(check_height(16_777_217, [].into_iter()).is_err());
        assert!(check_height(1, [16_777_216].into_iter()).is_ok());
        assert!(check_height(1, [16_777_217].into_iter()).is_err());
        assert!(check_height(u32::MAX, [].into_iter()).is_err());
        assert!(check_height(0, [u64::from(u32::MAX) + u64::from(u32::MAX)].into_iter()).is_err());
        // The document as a whole has no node path.
        match check_height(16_777_217, [].into_iter()) {
            Err(crate::Error::Render { path, .. }) => assert_eq!(path, None),
            other => panic!("expected a render error, got {other:?}"),
        }
    }

    #[test]
    fn a_code_box_wider_than_the_grid_names_the_code() {
        use super::{CODE_ALIGNMENT, NativeError, code_alignment};
        use crate::layout::PlacedLeaf;
        use crate::model::Qr;

        let node = crate::Node::Qr(Qr {
            data: String::from("hi"),
            module: None,
            ecc: None,
            style: Default::default(),
        });
        let placed = PlacedLeaf {
            node: &node,
            x: 0,
            y: 0,
            width: 600,
            height: 0,
            style: TextStyle::default(),
            lines: alloc::vec::Vec::new(),
            truncated: false,
            line_height: 0,
            line_box: 0,
            barcode_module: None,
        };
        let Err(NativeError::Fatal(error)) =
            code_alignment(&placed, 576, 6, || String::from("root.children[0]"), 0)
        else {
            panic!("expected a fatal alignment error");
        };
        match error {
            crate::Error::Unsupported { path, reason } => {
                assert_eq!(path.as_deref(), Some("root.children[0]"));
                assert_eq!(reason, CODE_ALIGNMENT);
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }

    struct Marker;

    impl TextMeasure for Marker {
        fn measure_shaped(
            &self,
            text: &str,
            _style: &TextStyle,
            _profile: &Profile,
            _fit: TextFit,
        ) -> MeasuredText {
            MeasuredText {
                width: 12,
                lines: alloc::vec![String::from(text)],
                line_height: 26,
            }
        }
    }

    impl Rasterize for Marker {
        fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            Ok(Bitmap::new(band.width, band.height).expect("band size"))
        }
    }

    #[test]
    fn a_raster_band_forces_left_alignment() {
        let profile = Profile {
            id: String::from("test"),
            name: String::from("test"),
            vendor: String::new(),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(576),
            },
            fonts: alloc::vec::Vec::new(),
            code_pages: alloc::vec::Vec::new(),
            caps: Capabilities {
                bit_image_raster: true,
                ..Capabilities::default()
            },
        };
        let document = crate::Document::new(crate::Node::Text(crate::model::Text {
            content: String::from("Hi"),
            style: Default::default(),
        }));
        let laid = crate::layout::layout(&document, &profile);
        let mut ops = alloc::vec::Vec::new();
        let mut state = State {
            align: TextAlign::Right,
            ..State::default()
        };

        let rasterized = crate::raster::emit_band(
            &mut ops,
            &crate::raster::BandJob {
                document: &document,
                laid: &laid,
                top: laid.leaves[0].y,
                members: &[0],
                target: &profile,
                draw_profile: &profile,
            },
            &Marker,
            &mut state,
        )
        .expect("raster band");

        assert!(rasterized.height > 0);
        assert!(rasterized.bitmap_bytes > 0);
        assert_eq!(
            ops.first(),
            Some(&crate::protocol::Op::Align(TextAlign::Left))
        );
        assert_eq!(state.align, TextAlign::Left);
    }
}
