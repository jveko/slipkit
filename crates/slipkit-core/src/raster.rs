//! Turns a band description into a bitmap.
//!
//! The printer protocol lives in [`crate::protocol`].
//!
//! A printer prints text, symbols and images natively when its command set can
//! reproduce them at the layout position. Everything else is drawn into a
//! 1-bit bitmap and printed as one or more raster graphics commands. This
//! module defines what a rasterizer receives and how lowering builds it.
//!
//! Lowering describes one *band*, a group of content boxes that overlap
//! vertically, as a [`BandImage`]: the canvas size and the parts to draw at
//! positions relative to the band's top edge. A [`Rasterize`] implementation
//! turns that into a [`Bitmap`] of exactly the requested size.
//!
//! Lowering prints the bitmap in chunks of 48 rows. The command stays inside
//! a 4 KB receive buffer and under firmware row limits, and the chunks abut
//! with no line feed between them.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Document;
use crate::Error;
use crate::layout::{self, PlacedLeaf, TextStyle, display_width};
use crate::lower::State;
use crate::model::{Dither, Ecc, Hri, Node, Overflow, TextAlign};
use crate::profile::{Capabilities, Profile, Protocol};
use crate::protocol::{Bitmap, Op};
use crate::text::needs_shaping;

/// Rows in one printed raster chunk.
const CHUNK_ROWS: u16 = 48;

/// Widest StarPRNT raster row, in dots.
///
/// The StarPRNT raster command counts a row in bytes and its header holds one
/// byte of width, so a band over this many dots cannot be sent.
const RASTER_WIDTH_LIMIT: u32 = 1024;

/// Draws bands into bitmaps.
///
/// Implementations draw with fonts and settings the caller chose, so equal
/// configuration and equal bands give equal bitmaps. Core never knows about
/// fonts, images or dithering; this trait is the only link between them.
///
/// In [`RenderMode::Raster`](crate::RenderMode::Raster) the profile is the
/// drawing profile: only its media and canonical cell metrics are meaningful.
/// In [`RenderMode::Auto`](crate::RenderMode::Auto) it is the target profile,
/// so a drawn band lines up with the native lines around it.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
/// use slipkit_core::profile::Profile;
/// use slipkit_core::protocol::Bitmap;
/// use slipkit_core::raster::{BandImage, RasterError, Rasterize};
///
/// struct Blank;
///
/// impl TextMeasure for Blank {
///     fn measure_shaped(
///         &self,
///         text: &str,
///         _style: &TextStyle,
///         _profile: &Profile,
///         _fit: TextFit,
///     ) -> MeasuredText {
///         MeasuredText {
///             width: 0,
///             lines: vec![text.to_owned()],
///             line_height: 26,
///         }
///     }
/// }
///
/// impl Rasterize for Blank {
///     fn draw(&self, _profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
///         Bitmap::new(band.width, band.height)
///             .ok_or_else(|| RasterError::Render(String::from("bad band size")))
///     }
/// }
/// ```
pub trait Rasterize: layout::TextMeasure {
    /// Draws one band and returns a bitmap of exactly the band size.
    ///
    /// # Errors
    ///
    /// Returns [`RasterError::Content`] when one part cannot be drawn, for
    /// example because no loaded font has a glyph for a character, or a shaped
    /// line is wider than its box. Returns [`RasterError::Render`] when the
    /// rasterizer cannot draw at all, for example with no loaded font.
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError>;
}

/// The size and parts of one band, in printer dots.
///
/// Positions are relative to the band's top edge and the left edge of the
/// grid. A caller builds it with [`BandImage::new`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct BandImage<'a> {
    /// Bitmap width in dots, a multiple of 8.
    pub width: u16,
    /// Bitmap height in dots.
    pub height: u16,
    /// Drawable parts by top edge, then document order.
    pub parts: &'a [BandPart<'a>],
}

impl<'a> BandImage<'a> {
    /// Builds a band description.
    pub fn new(width: u16, height: u16, parts: &'a [BandPart<'a>]) -> Self {
        Self {
            width,
            height,
            parts,
        }
    }
}

/// One item to draw inside a band.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum BandPart<'a> {
    /// One line of text, in the style the document resolved.
    Text {
        /// The line to draw. Never empty.
        text: &'a str,
        /// Bold, underline, invert, size, font and alignment.
        style: TextStyle,
        /// Whether the line is drawn by cells or shaped.
        mode: TextMode,
        /// Left edge. Cell text: the snapped final position including
        /// alignment. Shaped text: the left edge of the layout box.
        x: u16,
        /// Top of the line, relative to the band.
        y: u16,
        /// Cell text: the measured line width in dots. Shaped text: the box
        /// width in dots.
        width: u16,
        /// The leaf's line box in dots: the cell height times the height
        /// multiplier for cell text, and the line stride for shaped text.
        height: u16,
    },
    /// A picture, dithered to black and white.
    Image {
        /// PNG or JPEG bytes.
        data: &'a [u8],
        /// How gray levels become black and white dots.
        dither: Dither,
        /// Left edge in dots.
        x: u16,
        /// Top edge, relative to the band.
        y: u16,
        /// Width in dots.
        width: u16,
        /// Height in dots.
        height: u16,
    },
    /// A QR code.
    Qr {
        /// Encoded payload.
        data: &'a str,
        /// Module size in dots.
        module: u8,
        /// Error correction level.
        ecc: Ecc,
        /// Left edge in dots.
        x: u16,
        /// Top edge, relative to the band.
        y: u16,
        /// Width in dots.
        width: u16,
        /// Height in dots.
        height: u16,
    },
    /// A one-dimensional barcode.
    Barcode {
        /// Symbology.
        kind: crate::model::BarcodeKind,
        /// Encoded payload.
        data: &'a str,
        /// Bar height in dots.
        bar_height: u8,
        /// Where the human-readable text goes.
        hri: Hri,
        /// Module width in dots.
        ///
        /// The protocol accepts 2 to 6 on ESC/POS and 2 to 4 on StarPRNT.
        module: u8,
        /// Left edge in dots.
        x: u16,
        /// Top edge, relative to the band.
        y: u16,
        /// Width in dots.
        width: u16,
        /// Height in dots.
        height: u16,
    },
}

/// How a rasterizer draws a line of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextMode {
    /// One grapheme cluster per cell, wide characters across two cells.
    ///
    /// The left edge is already snapped to the cell grid and aligned inside
    /// the box, so the rasterizer draws at `x` without re-aligning.
    Cell,
    /// Natural shaped advances for scripts that join or reorder.
    ///
    /// The rasterizer aligns each line inside the box width using the style's
    /// alignment.
    Shaped,
}

/// A failure while drawing a band.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum RasterError {
    /// One part cannot be drawn. Lowering turns this into
    /// [`Error::Invalid`] with the node path and field.
    #[error("{reason}")]
    Content {
        /// Index into [`BandImage::parts`].
        part: usize,
        /// What is wrong, written for the document author.
        reason: String,
    },
    /// The rasterizer cannot draw at all.
    ///
    /// Lowering turns this into [`Error::Render`].
    #[error("{0}")]
    Render(String),
}

/// Builds the drawing profile for a target profile.
///
/// The drawing profile keeps the media, drops everything that identifies the
/// printer, and uses the ESC/POS line base. Font tables, code pages and
/// capabilities are empty or default. Empty font tables make [`Profile::cell`]
/// return the canonical 12x24 and 9x17 cells, and make the grid derive from
/// the paper width. The ESC/POS protocol keeps the line grid at one sixth of
/// an inch, so equal media give equal layouts and equal bands, whatever the
/// brand.
pub(crate) fn drawing_profile(profile: &Profile) -> Profile {
    Profile {
        id: String::new(),
        name: String::new(),
        vendor: String::new(),
        notes: String::new(),
        aliases: Vec::new(),
        protocol: Protocol::EscPos,
        media: profile.media.clone(),
        fonts: Vec::new(),
        code_pages: Vec::new(),
        caps: Capabilities::default(),
    }
}

/// A cell text line placed on the grid: its column and width in cells.
pub(crate) struct CellLine {
    /// First cell the line occupies.
    pub column: u32,
    /// Number of normal cells the line covers.
    pub cells: u32,
}

/// Checks the geometry that is fatal for any content leaf.
///
/// A text line must fit its box and grid, except that a shaped line is checked
/// only through its box right edge. An image box must fit the grid. A QR code
/// or barcode must print its whole symbol inside its box and the paper, as
/// [`check_code`] describes.
pub(crate) fn check_geometry(
    document: &Document,
    placed: &PlacedLeaf<'_>,
    profile: &Profile,
    grid: u16,
) -> Result<(), Error> {
    match placed.node {
        Node::Text(_) => check_text_geometry(document, placed, profile, grid),
        Node::Image(_) => {
            if u32::from(placed.width) > u32::from(grid) {
                return Err(crate::lower::unsupported_at(
                    leaf_path(document, placed.node),
                    "an image is wider than the print grid",
                ));
            }
            Ok(())
        }
        Node::Qr(_) | Node::Barcode(_) => check_code(document, placed, profile, grid),
        _ => Ok(()),
    }
}

/// Checks that a code leaf prints its whole symbol.
///
/// The symbol must fit its box, and the box must end inside the paper. A box
/// wider than the print grid is rejected, naming the print area; an explicit
/// box and a box that is its symbol are worded differently. The error names the
/// node path, and the message names the symbol width and its module.
pub(crate) fn check_code(
    document: &Document,
    placed: &PlacedLeaf<'_>,
    profile: &Profile,
    grid: u16,
) -> Result<(), Error> {
    let (natural, what, module, explicit) = match placed.node {
        Node::Qr(qr) => {
            let module = qr.module.unwrap_or(6);
            (
                crate::layout::qr_size(&qr.data, qr.ecc.unwrap_or(Ecc::M), module),
                "a QR code",
                module,
                qr.style.width.is_some(),
            )
        }
        Node::Barcode(barcode) => {
            let module = placed.barcode_module.unwrap_or(3);
            (
                crate::barcode::barcode_width(barcode.kind, &barcode.data, module, profile),
                "a barcode",
                module,
                barcode.style.width.is_some(),
            )
        }
        _ => return Ok(()),
    };
    let path = || leaf_path(document, placed.node);
    let width = u32::from(placed.width);
    let natural = u32::from(natural);
    if natural > width {
        return Err(crate::lower::unsupported_at(
            path(),
            &format!(
                "{what} is {natural} dots wide at the {module}-dot module but its box is {width} dots"
            ),
        ));
    }
    let paper = paper_width(profile, grid);
    let x = u32::from(placed.x);
    if x.saturating_add(natural) > paper {
        return Err(crate::lower::unsupported_at(
            path(),
            &format!(
                "{what} is {natural} dots wide at the {module}-dot module but the paper is {paper} dots wide{}",
                remaining(x, paper)
            ),
        ));
    }
    if width > u32::from(grid) {
        let message = if explicit {
            format!("{what} box is {width} dots wide but the print area is {grid} dots wide")
        } else {
            format!(
                "{what} is {natural} dots wide at the {module}-dot module but the print area is {grid} dots wide"
            )
        };
        return Err(crate::lower::unsupported_at(path(), &message));
    }
    Ok(())
}

/// Names the room left after a placed box, or nothing when it starts at zero.
fn remaining(x: u32, paper: u32) -> String {
    if x == 0 {
        String::new()
    } else {
        format!(" and only {} dots remain", paper.saturating_sub(x))
    }
}

/// Checks the text geometry that is fatal in both the native and raster path.
///
/// A cell text line must fit its box and the print grid. A right-aligned line
/// is placed from the snapped right edge of its box, as [`cell_line`]
/// describes. A clipped or ellipsized leaf must keep its box inside the grid,
/// even when its trimmed lines fit. A shaped leaf is checked only for its box
/// right edge: a shaped line wider than its box is a content error from the
/// rasterizer, never a fatal cell overflow. Dividers and other leaves are
/// always valid here.
pub(crate) fn check_text_geometry(
    document: &Document,
    placed: &PlacedLeaf<'_>,
    profile: &Profile,
    grid: u16,
) -> Result<(), Error> {
    let Node::Text(text) = placed.node else {
        return Ok(());
    };
    let path = || leaf_path(document, placed.node);
    if matches!(
        placed.style.overflow,
        Some(Overflow::Clip | Overflow::Ellipsis)
    ) && u32::from(placed.x) + u32::from(placed.width) > u32::from(grid)
    {
        return Err(crate::lower::unsupported_at(
            path(),
            "a text box is wider than the print grid",
        ));
    }
    if needs_shaping(&text.content) {
        if u32::from(placed.x) + u32::from(placed.width) > u32::from(grid) {
            return Err(crate::lower::unsupported_at(
                path(),
                "a text line is wider than the print grid",
            ));
        }
        return Ok(());
    }
    let cell_width = u32::from(profile.cell(placed.style.font).width);
    let grid_cells = u32::from(grid) / cell_width;
    for line in &placed.lines {
        if !line.is_empty() {
            cell_line(placed, line, cell_width, grid_cells, path)?;
        }
    }
    Ok(())
}

/// Places one cell text line on the grid or reports why it cannot fit.
///
/// Alignment is on the print grid. A left- or center-aligned line starts at
/// the snapped left box edge; a right-aligned line ends at the snapped right
/// box edge. A box edge between two cells belongs to the nearer cell. The line
/// must fit the box and stay on the grid, and a right-aligned line that would
/// start left of its box is a grid error. Shaped text never takes this path:
/// its width is checked by the rasterizer, so a wide shaped run is a content
/// error and not a fatal cell overflow.
pub(crate) fn cell_line(
    placed: &PlacedLeaf<'_>,
    line: &str,
    cell_width: u32,
    grid_cells: u32,
    path: impl FnOnce() -> String,
) -> Result<CellLine, Error> {
    let cells = u32::try_from(display_width(line))
        .unwrap_or(u32::MAX)
        .saturating_mul(u32::from(placed.style.size[0]));
    let box_cells = (u32::from(placed.width) / cell_width).max(1);
    if cells > box_cells {
        return Err(Error::Unsupported {
            path: Some(path()),
            reason: String::from("a text line is wider than its box"),
        });
    }
    let left = crate::lower::snap(u32::from(placed.x), cell_width);
    let inset = match placed.style.align {
        TextAlign::Left => 0,
        TextAlign::Center => (box_cells - cells) / 2,
        TextAlign::Right => {
            let right =
                crate::lower::snap(u32::from(placed.x) + u32::from(placed.width), cell_width);
            let right = right.max(left + box_cells);
            let column = right.min(grid_cells).saturating_sub(cells);
            if column < left || column + cells > grid_cells {
                return Err(Error::Unsupported {
                    path: Some(path()),
                    reason: String::from("a text line is wider than the print grid"),
                });
            }
            return Ok(CellLine { column, cells });
        }
    };
    let column = left + inset;
    if column > grid_cells || column + cells > grid_cells {
        return Err(Error::Unsupported {
            path: Some(path()),
            reason: String::from("a text line is wider than the print grid"),
        });
    }
    Ok(CellLine { column, cells })
}

/// One band of a laid-out document, with the profiles that govern it.
#[derive(Clone, Copy)]
pub(crate) struct BandJob<'a> {
    /// The document the leaves came from.
    pub(crate) document: &'a Document,
    /// The layout whose leaves form the band.
    pub(crate) laid: &'a layout::Layout<'a>,
    /// Absolute top edge of the band, in printer dots.
    pub(crate) top: u32,
    /// Layout indices of the band members.
    pub(crate) members: &'a [usize],
    /// The profile used for capabilities, cut and drawer decisions.
    pub(crate) target: &'a Profile,
    /// The profile that measured the layout and receives the band.
    pub(crate) draw_profile: &'a Profile,
}

/// The paper advance and bitmap size of one drawn band.
pub(crate) struct Rasterized {
    /// Bitmap height in dots, the vertical advance of the band.
    pub(crate) height: u16,
    /// Uncompressed bitmap size in bytes.
    pub(crate) bitmap_bytes: usize,
}

/// Why one band could not be emitted.
///
/// Lowering retries a failure that reduced clear space can fix, and reports
/// the rest as they are.
#[derive(Debug)]
pub(crate) enum EmitError {
    /// Dropping clear space may let the band print.
    Retryable(Error),
    /// The band is rejected whatever the layout.
    Final(Error),
}

impl EmitError {
    /// Splits the error from whether a retry can help.
    pub(crate) fn into_parts(self) -> (Error, bool) {
        match self {
            Self::Retryable(error) => (error, true),
            Self::Final(error) => (error, false),
        }
    }
}

impl From<Error> for EmitError {
    fn from(error: Error) -> Self {
        Self::Retryable(error)
    }
}

/// Draws one band and prints it as raster chunks.
///
/// Returns the advance and bitmap size of the drawn band. A band with no ink
/// returns zero for both and prints nothing.
pub(crate) fn emit_band(
    ops: &mut Vec<Op>,
    band: &BandJob<'_>,
    rasterizer: &dyn Rasterize,
    state: &mut State,
) -> Result<Rasterized, EmitError> {
    let BandJob {
        document,
        laid,
        top,
        members,
        target,
        draw_profile,
    } = *band;
    if !target.caps.bit_image_raster {
        return Err(
            crate::lower::unsupported(&format!("no raster graphics on {}", target.id)).into(),
        );
    }

    let grid = u32::from(laid.width);
    // Fatal geometry runs over every member before any probe or drawing, so
    // member order cannot change which error is reported.
    for &index in members {
        check_geometry(document, &laid.leaves[index], draw_profile, laid.width)?;
    }

    let mut dividers: Vec<String> = Vec::new();
    // A divider fill string index, its first cell and its width in dots.
    let mut divider_of: Vec<Option<(usize, u32, u32)>> = alloc_none(members.len());
    let mut images: Vec<Vec<u8>> = Vec::new();
    let mut image_of: Vec<Option<usize>> = alloc_none(members.len());

    for (slot, &index) in members.iter().enumerate() {
        let placed = &laid.leaves[index];
        match placed.node {
            Node::Divider(divider) => {
                let cell_width = u32::from(draw_profile.cell(placed.style.font).width);
                let grid_cells = grid / cell_width;
                let column = crate::lower::snap(u32::from(placed.x), cell_width);
                let fill = divider.fill.unwrap_or('-');
                // One fill takes its display cells, each sized by the
                // magnification. A wide character takes two cells.
                let fill_cells =
                    u32::try_from(unicode_width::UnicodeWidthChar::width(fill).unwrap_or(1))
                        .unwrap_or(1)
                        .max(1);
                let per_fill_cells = fill_cells * u32::from(placed.style.size[0]);
                let advance = cell_width * per_fill_cells;
                let count = (u32::from(placed.width) / advance)
                    .min(grid_cells.saturating_sub(column) / per_fill_cells);
                if count > 0 {
                    divider_of[slot] = Some((dividers.len(), column, count * advance));
                    dividers.push(repeat(fill, count));
                }
            }
            Node::Image(image) => {
                let bytes = crate::image::decode(&image.data)
                    .ok_or_else(|| invalid_data(document, placed.node, "must be base64"))?;
                if crate::image::probe(&bytes).is_none() {
                    return Err(invalid_data(
                        document,
                        placed.node,
                        "image data is not a PNG or JPEG",
                    )
                    .into());
                }
                image_of[slot] = Some(images.len());
                images.push(bytes);
            }
            _ => {}
        }
    }

    // Measure the band before any part is converted. The lowest part names a
    // page too tall and the rightmost part names a page too wide, so a part
    // that overflows on its own cannot hide the part that reaches further.
    let mut right = 0_u32;
    let mut right_leaf = None;
    let mut bottom = 0_u32;
    let mut bottom_leaf = None;
    for (slot, &index) in members.iter().enumerate() {
        let placed = &laid.leaves[index];
        let relative_y = placed.y.saturating_sub(top);
        let cell_width = u32::from(draw_profile.cell(placed.style.font).width);
        let grid_cells = grid / cell_width;
        match placed.node {
            Node::Text(text) => {
                let shaped = needs_shaping(&text.content);
                for (line_index, line) in placed.lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let y = relative_y.saturating_add(
                        u32::try_from(line_index)
                            .unwrap_or(u32::MAX)
                            .saturating_mul(u32::from(placed.line_height)),
                    );
                    let (x, width) = if shaped {
                        (u32::from(placed.x), u32::from(placed.width))
                    } else {
                        let placed_line = cell_line(placed, line, cell_width, grid_cells, || {
                            leaf_path(document, placed.node)
                        })?;
                        (
                            placed_line.column * cell_width,
                            placed_line.cells * cell_width,
                        )
                    };
                    let ink = x + width;
                    if ink > right {
                        right = ink;
                        right_leaf = Some(index);
                    }
                    let candidate = y + u32::from(placed.line_box);
                    if candidate > bottom {
                        bottom = candidate;
                        bottom_leaf = Some(index);
                    }
                }
            }
            Node::Divider(_) => {
                if let Some((_, column, width)) = divider_of[slot] {
                    let x = column * cell_width;
                    let ink = x + width;
                    if ink > right {
                        right = ink;
                        right_leaf = Some(index);
                    }
                    let candidate = relative_y + u32::from(placed.line_box);
                    if candidate > bottom {
                        bottom = candidate;
                        bottom_leaf = Some(index);
                    }
                }
            }
            Node::Image(_) => {
                if image_of[slot].is_some() && placed.width > 0 && placed.height > 0 {
                    let ink = u32::from(placed.x) + u32::from(placed.width);
                    if ink > right {
                        right = ink;
                        right_leaf = Some(index);
                    }
                    let candidate = relative_y + placed.height;
                    if candidate > bottom {
                        bottom = candidate;
                        bottom_leaf = Some(index);
                    }
                }
            }
            Node::Qr(_) | Node::Barcode(_) => {
                let ink = u32::from(placed.x) + u32::from(placed.width);
                if ink > right {
                    right = ink;
                    right_leaf = Some(index);
                }
                let candidate = relative_y + placed.height;
                if candidate > bottom {
                    bottom = candidate;
                    bottom_leaf = Some(index);
                }
            }
            _ => unreachable!("bands hold content leaves only"),
        }
    }

    if right == 0 || bottom == 0 {
        return Ok(Rasterized {
            height: 0,
            bitmap_bytes: 0,
        });
    }
    let height = u16::try_from(bottom).map_err(|_| {
        let leaf = bottom_leaf.expect("a band with ink has a bottom leaf");
        page_too_tall(leaf_path(document, laid.leaves[leaf].node))
    })?;
    // The path of the rightmost part, built only when an error names it.
    let right_path = || {
        right_leaf.map_or_else(
            || String::from("root"),
            |leaf| leaf_path(document, laid.leaves[leaf].node),
        )
    };
    let paper = paper_width(draw_profile, laid.width);
    let width = canvas_width(right, paper, right_path)?;
    if target.protocol == Protocol::StarPrnt && u32::from(width) > RASTER_WIDTH_LIMIT {
        // Reduced clear space cannot make the command hold more dots, so the
        // width is final for this band.
        return Err(EmitError::Final(crate::lower::unsupported_at(
            right_path(),
            &format!(
                "a raster band is {width} dots wide but the StarPRNT raster command holds at most {RASTER_WIDTH_LIMIT} dots"
            ),
        )));
    }

    let mut parts: Vec<BandPart<'_>> = Vec::new();
    let mut part_leaf: Vec<usize> = Vec::new();
    for (slot, &index) in members.iter().enumerate() {
        let placed = &laid.leaves[index];
        let relative_y = placed.y.saturating_sub(top);
        let cell_width = u32::from(draw_profile.cell(placed.style.font).width);
        let grid_cells = grid / cell_width;
        match placed.node {
            Node::Text(text) => {
                let shaped = needs_shaping(&text.content);
                let mode = if shaped {
                    TextMode::Shaped
                } else {
                    TextMode::Cell
                };
                for (line_index, line) in placed.lines.iter().enumerate() {
                    if line.is_empty() {
                        continue;
                    }
                    let y = relative_y.saturating_add(
                        u32::try_from(line_index)
                            .unwrap_or(u32::MAX)
                            .saturating_mul(u32::from(placed.line_height)),
                    );
                    let (x, width) = if shaped {
                        (u32::from(placed.x), u32::from(placed.width))
                    } else {
                        let placed_line = cell_line(placed, line, cell_width, grid_cells, || {
                            leaf_path(document, placed.node)
                        })?;
                        (
                            placed_line.column * cell_width,
                            placed_line.cells * cell_width,
                        )
                    };
                    parts.push(BandPart::Text {
                        text: line.as_str(),
                        style: placed.style,
                        mode,
                        x: dots(x, || leaf_path(document, placed.node))?,
                        y: dots(y, || leaf_path(document, placed.node))?,
                        width: dots(width, || leaf_path(document, placed.node))?,
                        height: placed.line_box,
                    });
                    part_leaf.push(index);
                }
            }
            Node::Divider(_) => {
                if let Some((string, column, width)) = divider_of[slot] {
                    let x = column * cell_width;
                    parts.push(BandPart::Text {
                        text: dividers[string].as_str(),
                        style: placed.style,
                        mode: TextMode::Cell,
                        x: dots(x, || leaf_path(document, placed.node))?,
                        y: dots(relative_y, || leaf_path(document, placed.node))?,
                        width: dots(width, || leaf_path(document, placed.node))?,
                        height: placed.line_box,
                    });
                    part_leaf.push(index);
                }
            }
            Node::Image(image) => {
                if let Some(position) = image_of[slot]
                    && placed.width > 0
                    && placed.height > 0
                {
                    parts.push(BandPart::Image {
                        data: images[position].as_slice(),
                        dither: image.dither.unwrap_or(Dither::FloydSteinberg),
                        x: placed.x,
                        y: dots(relative_y, || leaf_path(document, placed.node))?,
                        width: placed.width,
                        height: dots(placed.height, || leaf_path(document, placed.node))?,
                    });
                    part_leaf.push(index);
                }
            }
            Node::Qr(qr) => {
                parts.push(BandPart::Qr {
                    data: qr.data.as_str(),
                    module: qr.module.unwrap_or(6),
                    ecc: qr.ecc.unwrap_or(Ecc::M),
                    x: placed.x,
                    y: dots(relative_y, || leaf_path(document, placed.node))?,
                    width: placed.width,
                    height: dots(placed.height, || leaf_path(document, placed.node))?,
                });
                part_leaf.push(index);
            }
            Node::Barcode(barcode) => {
                let bar_height = u8::try_from(barcode.height.unwrap_or(80)).map_err(|_| {
                    crate::lower::unsupported_at(
                        leaf_path(document, placed.node),
                        "barcode height is outside 1 to 255",
                    )
                })?;
                parts.push(BandPart::Barcode {
                    kind: barcode.kind,
                    data: barcode.data.as_str(),
                    bar_height,
                    hri: barcode.hri.unwrap_or(Hri::Below),
                    module: placed.barcode_module.unwrap_or(3),
                    x: placed.x,
                    y: dots(relative_y, || leaf_path(document, placed.node))?,
                    width: placed.width,
                    height: dots(placed.height, || leaf_path(document, placed.node))?,
                });
                part_leaf.push(index);
            }
            _ => unreachable!("bands hold content leaves only"),
        }
    }

    if state.align != TextAlign::Left {
        ops.push(Op::Align(TextAlign::Left));
        state.align = TextAlign::Left;
    }

    let image = BandImage::new(width, height, &parts);
    let bitmap = match rasterizer.draw(draw_profile, &image) {
        Ok(bitmap) => bitmap,
        Err(RasterError::Content { part, reason }) => {
            if part >= parts.len() {
                return Err(Error::Render {
                    path: None,
                    reason: String::from("the rasterizer reported a part that does not exist"),
                }
                .into());
            }
            let node = laid.leaves[part_leaf[part]].node;
            let path = leaf_path(document, node);
            let field = match (&parts[part], node) {
                (BandPart::Text { .. }, Node::Divider(_)) => "char",
                (BandPart::Text { .. }, _) => "content",
                _ => "data",
            };
            return Err(Error::Invalid {
                path: format!("{path}.{field}"),
                reason,
            }
            .into());
        }
        Err(RasterError::Render(reason)) => {
            return Err(Error::Render { path: None, reason }.into());
        }
    };
    if bitmap.width() != width || bitmap.height() != height {
        return Err(Error::Render {
            path: None,
            reason: String::from("the rasterizer returned a different bitmap size"),
        }
        .into());
    }

    let row_bytes = usize::from(width / 8);
    let mut start = 0_u16;
    while start < height {
        let rows = u16::min(CHUNK_ROWS, height - start);
        let begin = usize::from(start) * row_bytes;
        let end = begin + usize::from(rows) * row_bytes;
        let chunk = Bitmap::from_data(width, rows, bitmap.data()[begin..end].to_vec())
            .expect("a chunk of a valid bitmap");
        ops.push(Op::Raster(chunk));
        start += rows;
    }

    // Some printers reset the selected code page after a raster image, so the
    // next native text band selects one again.
    state.page = None;
    Ok(Rasterized {
        height,
        bitmap_bytes: row_bytes * usize::from(height),
    })
}

/// Returns a vector of `None` with `len` entries.
fn alloc_none<T>(len: usize) -> Vec<Option<T>> {
    let mut values = Vec::with_capacity(len);
    values.resize_with(len, || None);
    values
}

/// Converts a dot count into a band position, or rejects a page too tall.
fn dots(value: u32, path: impl FnOnce() -> String) -> Result<u16, Error> {
    u16::try_from(value).map_err(|_| page_too_tall(path()))
}

/// Builds the error for a band that does not fit the dot range.
fn page_too_tall(path: String) -> Error {
    Error::Render {
        path: Some(path),
        reason: String::from("the page is too tall to draw"),
    }
}

/// Returns the printable width in dots for a drawing profile.
///
/// The media width wins; without one the grid is the printable width.
pub(crate) fn paper_width(profile: &Profile, grid: u16) -> u32 {
    profile.media.width_dots.map_or(u32::from(grid), u32::from)
}

/// Rounds the ink extent up to whole bytes, or rejects ink past the paper.
///
/// `GS v 0` counts width in whole bytes. The last byte may extend up to seven
/// blank columns past the printable area, which printers drop.
fn canvas_width(right: u32, paper: u32, path: impl FnOnce() -> String) -> Result<u16, Error> {
    if right > paper {
        return Err(ink_past_media(&path(), right, paper));
    }
    u16::try_from(right.div_ceil(8) * 8).map_err(|_| Error::Render {
        path: Some(path()),
        reason: String::from("the page is too wide to draw"),
    })
}

/// Builds the error for ink that passes the media's printable width.
fn ink_past_media(path: &str, ink: u32, paper: u32) -> Error {
    Error::Unsupported {
        path: Some(String::from(path)),
        reason: format!("ink is {ink} dots wide but the media is {paper} dots wide"),
    }
}

/// Repeats a divider fill character.
fn repeat(fill: char, count: u32) -> String {
    core::iter::repeat_n(fill, usize::try_from(count).unwrap_or(usize::MAX)).collect()
}

/// Rejects a symbol box narrower than the symbol's natural width.
pub(crate) fn check_symbol(
    box_width: u16,
    natural: u16,
    what: &str,
    module: u8,
    path: impl FnOnce() -> String,
) -> Result<(), Error> {
    if u32::from(natural) > u32::from(box_width) {
        return Err(Error::Unsupported {
            path: Some(path()),
            reason: format!(
                "{what} is {natural} dots wide at the {module}-dot module but its box is {box_width} dots"
            ),
        });
    }
    Ok(())
}

/// Builds an invalid image data error with the node path.
fn invalid_data(document: &Document, node: &Node, reason: &str) -> Error {
    let path = leaf_path(document, node);
    Error::Invalid {
        path: format!("{path}.data"),
        reason: String::from(reason),
    }
}

/// Returns the path of `node` inside `document`, or `root` when it has none.
pub(crate) fn leaf_path(document: &Document, node: &Node) -> String {
    node_path(document, node).unwrap_or_else(|| String::from("root"))
}

/// Maps every node in `document` to its path in one walk.
///
/// Lowering records report entries for many nodes in one call. A path per
/// entry would walk the document once per entry, so it builds the whole table
/// first and looks each node up.
pub(crate) fn node_paths(document: &Document) -> BTreeMap<*const Node, String> {
    fn walk(prefix: &str, node: &Node, paths: &mut BTreeMap<*const Node, String>) {
        paths.insert(node as *const Node, String::from(prefix));
        if let Node::Column(container) | Node::Row(container) = node {
            for (index, child) in container.children.iter().enumerate() {
                let child_path = format!("{prefix}.children[{index}]");
                walk(&child_path, child, paths);
            }
        }
    }

    let mut paths = BTreeMap::new();
    walk("root", &document.root, &mut paths);
    paths
}

/// Returns the path of `target` inside `document`, such as `root.children[3]`.
pub(crate) fn node_path(document: &Document, target: &Node) -> Option<String> {
    fn walk(prefix: &str, node: &Node, target: &Node, path: &mut Option<String>) -> bool {
        if core::ptr::eq(node, target) {
            *path = Some(String::from(prefix));
            return true;
        }
        if let Node::Column(container) | Node::Row(container) = node {
            for (index, child) in container.children.iter().enumerate() {
                let child_path = format!("{prefix}.children[{index}]");
                if walk(&child_path, child, target, path) {
                    return true;
                }
            }
        }
        false
    }

    let mut path = None;
    walk("root", &document.root, target, &mut path);
    path
}

#[cfg(test)]
mod tests {
    use super::{
        RASTER_WIDTH_LIMIT, canvas_width, dots, drawing_profile, ink_past_media, paper_width,
    };
    use crate::Error;
    use crate::model::Font;
    use crate::profile::{Capabilities, Media, MediaKind, Profile, Protocol};
    use alloc::string::String;
    use alloc::vec::Vec;

    #[test]
    fn a_band_position_past_the_dot_limit_is_too_tall() {
        assert_eq!(dots(65_535, String::new).unwrap(), 65_535);
        match dots(65_536, || String::from("root.children[1]")).unwrap_err() {
            Error::Render { path, reason } => {
                assert_eq!(path.as_deref(), Some("root.children[1]"));
                assert_eq!(reason, "the page is too tall to draw");
            }
            other => panic!("expected a render error, got {other:?}"),
        }
    }

    #[test]
    fn the_star_width_limit_is_1024_dots() {
        assert_eq!(RASTER_WIDTH_LIMIT, 1024);
    }

    #[test]
    fn the_canvas_uses_the_media_width_before_the_grid() {
        // Raster mode on TM-P80-42col: the media is 546 dots wide and the
        // canonical drawing grid is 540.
        let profile = Profile {
            id: String::new(),
            name: String::new(),
            vendor: String::new(),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(546),
            },
            fonts: alloc::vec::Vec::new(),
            code_pages: alloc::vec::Vec::new(),
            caps: Capabilities::default(),
        };
        let paper = paper_width(&profile, 540);
        assert_eq!(paper, 546, "the media width wins over the grid");
        assert_eq!(canvas_width(546, paper, String::new).unwrap(), 552);
        assert!(
            canvas_width(546, 540, String::new).is_err(),
            "paper = grid rejects ink at the media edge"
        );
        match canvas_width(547, paper, || String::from("root.children[1]")) {
            Err(Error::Unsupported { path, reason }) => {
                assert_eq!(path.as_deref(), Some("root.children[1]"));
                assert_eq!(
                    reason,
                    "ink is 547 dots wide but the media is 546 dots wide"
                );
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
        assert_eq!(paper_width(&profile_without_media(), 540), 540);
    }

    fn profile_without_media() -> Profile {
        Profile {
            id: String::new(),
            name: String::new(),
            vendor: String::new(),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::EscPos,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: None,
            },
            fonts: alloc::vec::Vec::new(),
            code_pages: alloc::vec::Vec::new(),
            caps: Capabilities::default(),
        }
    }

    #[test]
    fn an_image_wider_than_the_grid_names_the_image() {
        use crate::Node;
        use crate::layout::PlacedLeaf;
        use crate::model::Image;

        let node = Node::Image(Image {
            data: String::new(),
            width: Some(600),
            dither: None,
            style: Default::default(),
        });
        let document = crate::Document::new(node.clone());
        let placed = PlacedLeaf {
            node: &document.root,
            x: 0,
            y: 0,
            width: 600,
            height: 10,
            style: Default::default(),
            lines: alloc::vec::Vec::new(),
            truncated: false,
            line_height: 0,
            line_box: 0,
            barcode_module: None,
        };
        let error = super::check_geometry(&document, &placed, &profile_without_media(), 576)
            .expect_err("an over-wide image box must fail");
        assert_eq!(error.path(), Some("root"));
        match error {
            Error::Unsupported { reason, .. } => {
                assert_eq!(reason, "an image is wider than the print grid");
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }

    #[test]
    fn the_drawing_profile_uses_the_escpos_line_base() {
        let profile = Profile {
            id: String::from("star"),
            name: String::from("star"),
            vendor: String::new(),
            notes: String::new(),
            aliases: Vec::new(),
            protocol: Protocol::StarPrnt,
            media: Media {
                kind: MediaKind::Roll,
                dpi: Some(203),
                width_mm: None,
                width_dots: Some(576),
            },
            fonts: Vec::new(),
            code_pages: Vec::new(),
            caps: Capabilities::default(),
        };
        let drawing = drawing_profile(&profile);
        assert_eq!(drawing.protocol, Protocol::EscPos);
        assert_eq!(drawing.line_advance(Font::A, 1), 34);
    }

    #[test]
    fn ink_past_the_media_names_the_node_path_and_both_widths() {
        match ink_past_media("root.children[3]", 600, 576) {
            Error::Unsupported { path, reason } => {
                assert_eq!(path.as_deref(), Some("root.children[3]"));
                assert_eq!(
                    reason,
                    "ink is 600 dots wide but the media is 576 dots wide"
                );
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod quiet_tests {
    use super::check_symbol;
    use crate::Error;
    use alloc::string::String;

    #[test]
    fn a_narrow_symbol_box_names_its_module() {
        match check_symbol(100, 126, "a QR code", 6, || {
            String::from("root.children[0]")
        }) {
            Err(Error::Unsupported { path, reason }) => {
                assert_eq!(path.as_deref(), Some("root.children[0]"));
                assert_eq!(
                    reason,
                    "a QR code is 126 dots wide at the 6-dot module but its box is 100 dots"
                );
            }
            other => panic!("expected an unsupported error, got {other:?}"),
        }
        assert!(
            check_symbol(126, 126, "a QR code", 6, || String::from(
                "root.children[0]"
            ))
            .is_ok()
        );
    }
}
