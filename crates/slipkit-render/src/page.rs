//! Page rendering: print operations into a page bitmap and PNG.
//!
//! The renderer emulates the printer state machine over a decoded operation
//! list. It measures the page first, allocates one bitmap, then draws the
//! operations again into it.
//!
//! # Fidelity
//!
//! The result is a print, not a screenshot. These choices approximate what the
//! printer does:
//!
//! - A barcode draws at its operation's module width. Code 39 and ITF also use
//!   a wide element that depends on the protocol and the vendor.
//! - QR and barcode symbols carry no quiet zone. The layout supplies the white
//!   space around them.
//! - Human-readable barcode text uses font A at normal size.
//! - A cut draws a dashed marker and advances eight dots, for both cut modes.
//!   A function-B receipt's preview ends at the last printed line; the
//!   printer's own feed to the cutter is not drawn.
//! - Text pending before a graphic prints on its own line, then the graphic
//!   starts below it.
//! - Raster images honor the current alignment.
//! - Text still pending when the operation list ends is dropped.
//! - A line feeds at least the tallest character height, so taller characters
//!   keep their full height, and mixed sizes on one line share a baseline.
//! - A Code 128 symbol draws in set C for a non-empty, even, all-digit
//!   payload and in set B otherwise. The decoder expands a leading `{C` back
//!   to digits; a foreign `{B` payload of even digits is drawn in set C, so it
//!   is narrower than the printer's set B.
//! - A foreign Code 128 stream that switches sets with `{A` draws the switch as
//!   literal set B data.
//! - An overlong foreign text line is clipped at the page edge. A printer
//!   wraps it.

use slipkit_core::layout::TextStyle;
use slipkit_core::model::{Font, TextAlign};
use slipkit_core::profile::Profile;
use slipkit_core::protocol::{Bitmap, Op};

use crate::Error;
use crate::geometry::{Point, Size, fill_rect};
use crate::painter::{BarcodeSpec, Painter, barcode_matrix, qr_matrix};

/// Renders operations into a page bitmap with a new painter.
///
/// The page width comes from the profile's printable width. The page height is
/// the paper position after the last operation, at least one row.
///
/// # Errors
///
/// Returns [`Error::Font`] when the bundled font cannot be loaded and
/// [`Error::PageTooLarge`] when the page is taller than a bitmap can hold. A
/// symbol the encoder rejects is drawn as a placeholder.
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::by_id;
/// use slipkit_core::protocol::Op;
/// use slipkit_render::render;
///
/// let profile = by_id("generic-80mm").unwrap();
/// # let Ok(_painter) = slipkit_render::Painter::new() else { return };
/// let ops = [Op::Init, Op::Text(String::from("Hi")), Op::LineFeed];
/// let page = render(&ops, &profile).unwrap();
/// assert_eq!(page.width(), 576);
/// assert!(page.height() >= 1);
/// ```
pub fn render(ops: &[Op], profile: &Profile) -> Result<Bitmap, Error> {
    render_with(&Painter::new()?, ops, profile)
}

/// Renders operations into a page bitmap with a supplied painter.
///
/// The page width comes from the profile's printable width. The page height is
/// the paper position after the last operation, at least one row.
///
/// # Errors
///
/// Returns [`Error::PageTooLarge`] when the page is taller than a bitmap can
/// hold. A symbol the encoder rejects is drawn as a placeholder.
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::by_id;
/// use slipkit_core::protocol::Op;
/// use slipkit_render::{Painter, render_with};
///
/// let profile = by_id("generic-80mm").unwrap();
/// # let Ok(painter) = Painter::new() else { return };
/// let ops = [Op::Init, Op::Text(String::from("Hi")), Op::LineFeed];
/// let page = render_with(&painter, &ops, &profile).unwrap();
/// assert_eq!(page.width(), 576);
/// ```
pub fn render_with(painter: &Painter, ops: &[Op], profile: &Profile) -> Result<Bitmap, Error> {
    let paper = page_width(profile);
    let mut measure = Machine::new(profile, paper);
    let mut nothing = None;
    let height = measure.execute(ops, &mut nothing)?.max(1);

    let width = paper.max(8).next_multiple_of(8);
    let widest = (u16::MAX / 8) * 8;
    let width = u16::try_from(width).unwrap_or(widest);
    let height = u16::try_from(height).map_err(|_| Error::PageTooLarge)?;
    let mut bitmap = Bitmap::new(width, height).ok_or(Error::PageTooLarge)?;

    let mut draw = Machine::new(profile, paper);
    let mut target = Some((&mut bitmap, painter));
    draw.execute(ops, &mut target)?;
    Ok(bitmap)
}

/// Renders operations as a one-bit grayscale PNG with a new painter.
///
/// Black dots are stored as the zero bit and white paper as the one bit, so
/// the image looks like the printed page in any viewer.
///
/// # Errors
///
/// Returns [`Error::Png`] when the encoder fails, or any error from
/// [`render`].
///
/// # Examples
///
/// ```
/// use slipkit_core::profile::by_id;
/// use slipkit_core::protocol::Op;
/// use slipkit_render::render_png;
///
/// let profile = by_id("generic-80mm").unwrap();
/// # let Ok(_painter) = slipkit_render::Painter::new() else { return };
/// let png = render_png(&[Op::Init], &profile).unwrap();
/// assert_eq!(&png[..4], b"\x89PNG");
/// ```
pub fn render_png(ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    render_png_with(&Painter::new()?, ops, profile)
}

/// Renders operations as a one-bit grayscale PNG with a supplied painter.
///
/// Black dots are stored as the zero bit and white paper as the one bit, so
/// the image looks like the printed page in any viewer.
///
/// # Errors
///
/// Returns [`Error::Png`] when the encoder fails, or any error from
/// [`render_with`].
pub fn render_png_with(painter: &Painter, ops: &[Op], profile: &Profile) -> Result<Vec<u8>, Error> {
    let bitmap = render_with(painter, ops, profile)?;
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(
            &mut out,
            u32::from(bitmap.width()),
            u32::from(bitmap.height()),
        );
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::One);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder
            .write_header()
            .map_err(|error| Error::Png(error.to_string()))?;
        let data: Vec<u8> = bitmap.data().iter().map(|byte| !byte).collect();
        writer
            .write_image_data(&data)
            .map_err(|error| Error::Png(error.to_string()))?;
    }
    Ok(out)
}

/// Returns the printable width of the page in dots.
///
/// The profile's width wins when it is set. Otherwise the column count of font
/// A times its cell width wins, and otherwise a 384-dot page rounded down to a
/// whole number of cells.
fn page_width(profile: &Profile) -> u32 {
    if let Some(width) = profile.media.width_dots.filter(|width| *width != 0) {
        return u32::from(width);
    }
    let cell = profile.cell(Font::A);
    if let Some(columns) = profile.columns(0).filter(|columns| *columns != 0) {
        return u32::from(columns) * u32::from(cell.width);
    }
    let cell_width = u32::from(cell.width).max(1);
    384 / cell_width * cell_width
}

/// The printer state machine, and the paper position it has reached.
struct Machine<'a> {
    profile: &'a Profile,
    /// Printable width in dots, before rounding for a bitmap.
    paper: u32,
    /// Paper position in dots.
    y: u32,
    /// Default line advance in dots.
    advance: u32,
    /// Print resolution in dots per inch.
    dpi: u32,
    /// Vertical motion-unit resolution in dots per inch.
    units: u32,
    bold: bool,
    underline: bool,
    invert: bool,
    size: [u8; 2],
    font: Font,
    align: TextAlign,
    /// Buffered text and its style, in draw order.
    pending: Vec<(String, TextStyle)>,
}

impl<'a> Machine<'a> {
    /// Starts in the power-on state at the top of the page.
    fn new(profile: &'a Profile, paper: u32) -> Self {
        let dpi = u32::from(profile.dpi());
        let mut machine = Self {
            profile,
            paper,
            y: 0,
            advance: u32::from(profile.native_line_advance()),
            dpi,
            units: dpi,
            bold: false,
            underline: false,
            invert: false,
            size: [1, 1],
            font: Font::A,
            align: TextAlign::Left,
            pending: Vec::new(),
        };
        machine.reset();
        machine
    }

    /// Restores the power-on state while keeping the paper position.
    fn reset(&mut self) {
        self.bold = false;
        self.underline = false;
        self.invert = false;
        self.size = [1, 1];
        self.font = Font::A;
        self.align = TextAlign::Left;
        self.units = self.dpi;
        self.advance = u32::from(self.profile.native_line_advance());
        self.pending.clear();
    }

    /// The current text style.
    fn style(&self) -> TextStyle {
        TextStyle {
            bold: self.bold,
            underline: self.underline,
            invert: self.invert,
            size: self.size,
            font: self.font,
            align: self.align,
            wrap: true,
            overflow: None,
        }
    }

    /// Runs every operation, drawing into `target` when it is present.
    ///
    /// Returns the final paper position in dots.
    fn execute(
        &mut self,
        ops: &[Op],
        target: &mut Option<(&mut Bitmap, &Painter)>,
    ) -> Result<u32, Error> {
        for op in ops {
            match op {
                Op::Init => self.reset(),
                Op::MotionUnits { vertical, .. } => {
                    self.units = if *vertical == 0 {
                        self.dpi
                    } else {
                        u32::from(*vertical)
                    };
                }
                Op::Bold(on) => self.bold = *on,
                Op::Underline(on) => self.underline = *on,
                Op::Invert(on) => self.invert = *on,
                Op::Size { width, height } => {
                    self.size = [(*width).clamp(1, 8), (*height).clamp(1, 8)];
                }
                Op::Font(font) => self.font = *font,
                Op::Align(align) => self.align = *align,
                Op::LineSpacing(units) => {
                    self.advance = scale(u32::from(*units), self.dpi, self.units);
                }
                Op::LineSpacingDefault => {
                    self.advance = u32::from(self.profile.native_line_advance());
                }
                Op::CodePage(_) => {}
                Op::Text(text) => self.pending.push((text.clone(), self.style())),
                Op::LineFeed => {
                    let height = self.flush(target);
                    self.advance_by(self.advance.max(height));
                }
                Op::FeedLines(lines) => {
                    let height = self.flush(target);
                    let count = u32::from(*lines);
                    let first = if count == 0 {
                        height
                    } else {
                        self.advance.max(height)
                    };
                    let rest = count.saturating_sub(1).saturating_mul(self.advance);
                    self.advance_by(first.saturating_add(rest));
                }
                Op::FeedDots(dots) => {
                    let height = self.flush(target);
                    self.advance_by(scale(u32::from(*dots), self.dpi, self.units).max(height));
                }
                Op::Raster(source) => {
                    self.before_graphic(target);
                    let width = u32::from(source.width());
                    let x = self.aligned_x(u64::from(width));
                    if let Some((page, _painter)) = target.as_mut() {
                        blit(page, source, Point { x, y: self.y_dot() });
                    }
                    self.advance_by(u32::from(source.height()));
                }
                Op::Qr { data, module, ecc } => {
                    self.before_graphic(target);
                    let module = (*module).clamp(1, 16);
                    let extent = qr_extent(data, *ecc, module)?;
                    let x = self.aligned_x(u64::from(extent));
                    let mut drawn = extent;
                    let at = Point { x, y: self.y_dot() };
                    if let Some((page, painter)) = target.as_mut() {
                        match painter.draw_qr(page, data, module, *ecc, at) {
                            Ok(size) => drawn = size.height,
                            Err(Error::Symbol(_)) => {
                                dashed_box(
                                    page,
                                    at,
                                    Size {
                                        width: extent,
                                        height: extent,
                                    },
                                );
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    self.advance_by(drawn);
                }
                Op::Barcode {
                    kind,
                    data,
                    height,
                    hri,
                    module,
                } => {
                    self.before_graphic(target);
                    let spec = BarcodeSpec {
                        kind: *kind,
                        data,
                        height: (*height).max(1),
                        hri: *hri,
                        module: *module,
                    };
                    let cell = self.profile.cell(Font::A);
                    let rows = hri_rows(*hri);
                    let total =
                        u32::from(spec.height) + rows.saturating_mul(u32::from(cell.height));
                    let width = match barcode_matrix(&spec, self.profile) {
                        Ok((matrix, scale)) => matrix.width().saturating_mul(scale),
                        Err(Error::Symbol(_)) => self.paper.min(300),
                        Err(error) => return Err(error),
                    };
                    let x = self.aligned_x(u64::from(width));
                    let mut drawn = total;
                    let at = Point { x, y: self.y_dot() };
                    if let Some((page, painter)) = target.as_mut() {
                        match painter.draw_barcode(page, &spec, self.profile, at) {
                            Ok(size) => drawn = size.height,
                            Err(Error::Symbol(_)) => {
                                dashed_box(
                                    page,
                                    at,
                                    Size {
                                        width,
                                        height: total,
                                    },
                                );
                            }
                            Err(error) => return Err(error),
                        }
                    }
                    self.advance_by(drawn);
                }
                Op::Cut(_) | Op::TearOff => {
                    self.before_graphic(target);
                    if let Some((page, _painter)) = target.as_mut() {
                        dashed_line(page, self.y_dot(), self.paper);
                    }
                    self.advance_by(8);
                }
                Op::Drawer { .. } | Op::Unknown(_) => {}
                _ => {}
            }
        }
        if self.y > u32::from(u16::MAX) {
            return Err(Error::PageTooLarge);
        }
        Ok(self.y)
    }

    /// Flushes a pending line before a graphic and advances one line when it
    /// held text.
    fn before_graphic(&mut self, target: &mut Option<(&mut Bitmap, &Painter)>) {
        let height = self.flush(target);
        if height > 0 {
            self.advance_by(self.advance.max(height));
        }
    }

    /// Draws the pending line at the current position without moving it.
    ///
    /// Runs of different sizes align on one baseline. Returns the tallest
    /// pending character height in dots, or zero when the line holds no
    /// printable character.
    fn flush(&mut self, target: &mut Option<(&mut Bitmap, &Painter)>) -> u32 {
        let printable = |text: &str| text.chars().any(|character| !character.is_control());
        let height = self
            .pending
            .iter()
            .filter(|(text, _style)| printable(text))
            .map(|(_, style)| {
                u32::from(self.profile.cell(style.font).height)
                    * u32::from(style.size[1].clamp(1, 8))
            })
            .max()
            .unwrap_or(0);
        if height == 0 {
            self.pending.clear();
            return 0;
        }
        if let Some((page, painter)) = target.as_mut() {
            let width = self.pending.iter().fold(0u64, |total, (text, style)| {
                let size = painter.measure_cell_text(text, style, self.profile);
                total.saturating_add(u64::from(size.width))
            });
            let max_baseline = self
                .pending
                .iter()
                .filter(|(text, _style)| printable(text))
                .map(|(_, style)| painter.style_baseline(style, self.profile))
                .max()
                .unwrap_or(0);
            let mut x = i64::from(self.aligned_x(width));
            let y = self.y_dot();
            for (text, style) in std::mem::take(&mut self.pending) {
                let top = if printable(&text) {
                    y.saturating_add(
                        max_baseline.saturating_sub(painter.style_baseline(&style, self.profile)),
                    )
                } else {
                    y
                };
                let at = Point {
                    x: clamp_dot(x),
                    y: top,
                };
                let size = painter.draw_cell_text(page, &text, &style, self.profile, at);
                x = x.saturating_add(i64::from(size.width));
            }
        } else {
            self.pending.clear();
        }
        height
    }

    /// The left edge of an element of `width` dots under the current
    /// alignment, clamped at zero.
    fn aligned_x(&self, width: u64) -> i32 {
        let paper = i64::from(self.paper);
        let width = i64::try_from(width).unwrap_or(i64::MAX);
        let x = match self.align {
            TextAlign::Left => 0,
            TextAlign::Center => (paper - width) / 2,
            TextAlign::Right => paper - width,
        };
        clamp_dot(x.max(0))
    }

    /// The current paper position, saturated to the `i32` range.
    fn y_dot(&self) -> i32 {
        i32::try_from(self.y).unwrap_or(i32::MAX)
    }

    /// Moves the paper down by `dots`, saturating at the `u32` range.
    fn advance_by(&mut self, dots: u32) {
        self.y = self.y.saturating_add(dots);
    }
}

/// The number of human-readable text rows a barcode setting adds.
fn hri_rows(hri: slipkit_core::model::Hri) -> u32 {
    use slipkit_core::model::Hri;
    match hri {
        Hri::None => 0,
        Hri::Above | Hri::Below => 1,
        Hri::Both => 2,
    }
}

/// The side of a QR symbol in dots, or of its placeholder when the payload is
/// invalid.
fn qr_extent(data: &str, ecc: slipkit_core::model::Ecc, module: u8) -> Result<u32, Error> {
    let side = match qr_matrix(data, ecc) {
        Ok(matrix) => matrix.width(),
        Err(Error::Symbol(_)) => 21,
        Err(error) => return Err(error),
    };
    Ok(side.saturating_mul(u32::from(module)))
}

/// Scales `units` motion units to dots at `dpi`, rounding to the nearest dot.
fn scale(units: u32, dpi: u32, resolution: u32) -> u32 {
    let numerator = u64::from(units) * u64::from(dpi) + u64::from(resolution) / 2;
    let dots = numerator / u64::from(resolution);
    u32::try_from(dots).unwrap_or(u32::MAX)
}

/// Clamps a dot position to the `i32` range.
fn clamp_dot(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// Copies the black dots of `source` into `target` at `at`, clipping.
fn blit(target: &mut Bitmap, source: &Bitmap, at: Point) {
    let left = i64::from(at.x);
    let top = i64::from(at.y);
    let right = i64::from(target.width());
    let bottom = i64::from(target.height());
    for y in 0..source.height() {
        let target_y = top + i64::from(y);
        if target_y < 0 || target_y >= bottom {
            continue;
        }
        for x in 0..source.width() {
            if !source.get(x, y) {
                continue;
            }
            let target_x = left + i64::from(x);
            if target_x < 0 || target_x >= right {
                continue;
            }
            target.set(target_x as u16, target_y as u16, true);
        }
    }
}

/// Draws a dashed horizontal marker across `width` dots at `y`.
fn dashed_line(target: &mut Bitmap, y: i32, width: u32) {
    let mut x = 0u32;
    while x < width {
        let length = 4.min(width - x);
        fill_rect(
            target,
            Point {
                x: i32::try_from(x).unwrap_or(i32::MAX),
                y,
            },
            Size {
                width: length,
                height: 1,
            },
        );
        x = x.saturating_add(8);
    }
}

/// Draws a dashed rectangle with the given size at `at`.
fn dashed_box(target: &mut Bitmap, at: Point, size: Size) {
    let mut x = 0u32;
    while x < size.width {
        let length = 4.min(size.width - x);
        let left = at.x.saturating_add(i32::try_from(x).unwrap_or(i32::MAX));
        for row in [
            at.y,
            at.y.saturating_add(
                i32::try_from(size.height)
                    .unwrap_or(i32::MAX)
                    .saturating_sub(1),
            ),
        ] {
            fill_rect(
                target,
                Point { x: left, y: row },
                Size {
                    width: length,
                    height: 1,
                },
            );
        }
        x = x.saturating_add(8);
    }
    let mut y = 0u32;
    while y < size.height {
        let length = 4.min(size.height - y);
        let top = at.y.saturating_add(i32::try_from(y).unwrap_or(i32::MAX));
        for column in [
            at.x,
            at.x.saturating_add(
                i32::try_from(size.width)
                    .unwrap_or(i32::MAX)
                    .saturating_sub(1),
            ),
        ] {
            fill_rect(
                target,
                Point { x: column, y: top },
                Size {
                    width: 1,
                    height: length,
                },
            );
        }
        y = y.saturating_add(8);
    }
}
