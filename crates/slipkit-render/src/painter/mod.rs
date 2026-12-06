//! Font shaping, glyph rasterization and text drawing.

mod codes;
mod fonts;
mod images;
mod text;

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use cosmic_text::fontdb::{self, Source};
use cosmic_text::{
    Align, Buffer, FontSystem, Hinting, Metrics, PhysicalGlyph, Shaping, SwashCache, SwashContent,
    Wrap,
};
use slipkit_core::profile::Cell;
use slipkit_core::protocol::Bitmap;

use crate::Error;
use crate::geometry::Rect;
pub use codes::BarcodeSpec;
pub(crate) use codes::{barcode_matrix, qr_matrix};
use fonts::{FaceRef, bundled_db, face_attrs, fonts_from, select_primary};
pub(crate) use text::normalized_text;

/// The shaping and glyph caches of a [`Painter`].
struct State {
    fonts: FontSystem,
    cache: SwashCache,
    primary: FaceRef,
    advance_ratio: f32,
    clusters: HashMap<ClusterKey, ShapedCluster>,
    baselines: HashMap<(u32, u16), i32>,
    wght_axes: HashMap<fontdb::ID, Option<(f32, f32)>>,
    cell_px: HashMap<(u16, u16), f32>,
    ink_heights: HashMap<u32, u16>,
}

/// A cluster cache key.
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
struct ClusterKey {
    text: String,
    px_bits: u32,
    cell_height: u16,
    weight: fontdb::Weight,
}

/// One shaped grapheme cluster.
#[derive(Clone)]
struct ShapedCluster {
    advance: f32,
    glyphs: Vec<PhysicalGlyph>,
}

/// One shaped run, before it is split into a cluster.
struct ShapedRun {
    advance: f32,
    baseline: f32,
    glyphs: Vec<PhysicalGlyph>,
}

/// One shaped line of a whole string.
struct ShapedLine {
    /// Index of the source text line.
    index: usize,
    /// Advance width in pixels.
    width: f32,
    /// Glyphs in visual order.
    glyphs: Vec<PhysicalGlyph>,
}

/// Half-open dot bounds `[x0, x1) × [y0, y1)`.
#[derive(Clone, Copy)]
struct Bounds {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Bounds {
    /// The bounds of a bitmap.
    fn of_bitmap(bitmap: &Bitmap) -> Self {
        Self {
            x0: 0,
            y0: 0,
            x1: i32::from(bitmap.width()),
            y1: i32::from(bitmap.height()),
        }
    }

    /// The overlap of two bounds.
    fn intersection(self, other: Self) -> Self {
        Self {
            x0: self.x0.max(other.x0),
            y0: self.y0.max(other.y0),
            x1: self.x1.min(other.x1),
            y1: self.y1.min(other.y1),
        }
    }

    /// The dot bounds of a rectangle, saturated to the `i32` range.
    fn of_rect(rect: Rect) -> Self {
        Self {
            x0: rect.x,
            y0: rect.y,
            x1: rect
                .x
                .saturating_add(i32::try_from(rect.width).unwrap_or(i32::MAX)),
            y1: rect
                .y
                .saturating_add(i32::try_from(rect.height).unwrap_or(i32::MAX)),
        }
    }
}

/// The smallest alpha value that the draw prints as ink.
const INK_ALPHA: u8 = 128;

/// The printable Latin-1 characters the bundled faces print.
const LATIN_1: &str = " !\"#$%&'()*+,-./0123456789:;<=>?@ABCDEFGHIJKLMNOPQRSTUVWXYZ[\\]^_`abcdefghijklmnopqrstuvwxyz{|}~\u{a0}¡¢£¤¥¦§¨©ª«¬\u{ad}®¯°±²³´µ¶·¸¹º»¼½¾¿ÀÁÂÃÄÅÆÇÈÉÊËÌÍÎÏÐÑÒÓÔÕÖ×ØÙÚÛÜÝÞßàáâãäåæçèéêëìíîïðñòóôõö÷øùúûüýþÿ";

/// How one glyph mask is scaled and inked.
struct GlyphPen {
    /// Left edge of the cluster box in target dots.
    x: i32,
    /// Baseline row in target dots.
    baseline_y: i32,
    /// Horizontal magnification, 1 to 8.
    scale_x: u32,
    /// Vertical magnification, 1 to 8.
    scale_y: u32,
    /// Draw the mask white instead of black.
    ink_white: bool,
    /// Request the bold face of the shaped glyph.
    bold: bool,
    /// Dot bounds that every write is clipped to.
    bounds: Bounds,
}

/// Draws text and symbols into printer bitmaps.
///
/// A painter owns its font system and its shaping and glyph caches.
///
/// `Painter` is `Send` but not `Sync`. Wrap it in a `Mutex` to share it between
/// threads.
///
/// With the `bundled-font` feature the painter is deterministic: it draws with
/// the bundled IBM Plex Mono Medium face for regular text and the bundled IBM
/// Plex Mono Bold face for bold text, fixes the locale to `en-US`, disables
/// layout hinting, rasterizes hinted glyph masks, and inks a mask dot when its
/// coverage reaches 50 percent. A fallback face that cannot reach the requested
/// weight draws as its nearest face plus a one-dot strike.
/// [`Painter::with_system_fonts`] adds the installed system fonts as fallback
/// for symbols the bundled faces lack, but drops system faces of the bundled
/// family so they cannot shadow the bundled weights.
pub struct Painter {
    state: RefCell<State>,
}

impl fmt::Debug for Painter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Painter").finish_non_exhaustive()
    }
}

impl Painter {
    /// Creates a painter that uses only the bundled fonts.
    ///
    /// This is the deterministic route. Use [`Painter::with_font_data`] to add
    /// another face from bytes, or [`Painter::with_system_fonts`] when the
    /// picture should draw symbols outside the bundled faces, such as CJK text.
    /// Bold text uses the bundled bold face; a fallback face that cannot reach
    /// the bold weight gets a one-dot strike.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Font`] when the crate is built without the
    /// `bundled-font` feature, because no deterministic face is available.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_render::Painter;
    ///
    /// # let Ok(painter) = Painter::new() else { return };
    /// println!("{painter:?}");
    /// ```
    pub fn new() -> Result<Self, Error> {
        #[cfg(feature = "bundled-font")]
        {
            Self::from_db(bundled_db(false))
        }

        #[cfg(not(feature = "bundled-font"))]
        {
            Err(Error::Font(String::from("no bundled font")))
        }
    }

    /// Creates a painter from the bundled fonts and every installed system font.
    ///
    /// The bundled faces stay first, and system faces of their family are
    /// dropped, so a copy of IBM Plex Mono cannot shadow the bundled Medium or
    /// Bold face. System faces are only fallback.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Font`] when the database holds no usable face.
    pub fn with_system_fonts() -> Result<Self, Error> {
        Self::from_db(bundled_db(true))
    }

    /// Creates a painter from the bundled fonts and the given face data.
    ///
    /// `data` holds a TrueType or OpenType file, or a font collection. When the
    /// `bundled-font` feature is off the given face is the only face. A face of
    /// the bundled family in `data` can win the regular weight query, so it
    /// replaces the bundled face for that weight. Pass a copy of the bundled
    /// family only when that replacement is wanted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Font`] when the bytes hold no usable face.
    pub fn with_font_data(data: Vec<u8>) -> Result<Self, Error> {
        let mut db = bundled_db(false);
        let ids = db.load_font_source(Source::Binary(Arc::new(data)));
        if ids.is_empty() {
            return Err(Error::Font(String::from("font data could not be parsed")));
        }
        Self::from_db(db)
    }

    /// Adds another fallback face to this painter.
    ///
    /// The cluster, baseline and weight caches are cleared so a cluster that
    /// used to fall back to `.notdef` can resolve against the new face. The
    /// pixel-size and ink-height caches stay: they measure the primary
    /// family at a fixed weight, which a face of another family cannot
    /// change. A face of the bundled family in `data` joins the fallback set
    /// and can win that weight query, shadowing the bundled weights and the
    /// sizes these caches hold, so add a copy of the bundled family only
    /// when that is wanted.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Font`] when the bytes hold no usable face. The painter
    /// keeps its previous faces in that case.
    pub fn add_font_data(&mut self, data: Vec<u8>) -> Result<(), Error> {
        let loaded = {
            let mut state = self.state.borrow_mut();
            !state
                .fonts
                .db_mut()
                .load_font_source(Source::Binary(Arc::new(data)))
                .is_empty()
        };
        if !loaded {
            return Err(Error::Font(String::from("font data could not be parsed")));
        }
        let mut state = self.state.borrow_mut();
        state.clusters.clear();
        state.baselines.clear();
        state.wght_axes.clear();
        Ok(())
    }

    /// Builds a painter from an already populated database.
    fn from_db(db: fontdb::Database) -> Result<Self, Error> {
        let primary =
            select_primary(&db).ok_or_else(|| Error::Font(String::from("no font is loaded")))?;
        let mut fonts = fonts_from(db);
        let advance_ratio = advance_ratio(&mut fonts, &primary);
        Ok(Self {
            state: RefCell::new(State {
                fonts,
                cache: SwashCache::new(),
                primary,
                advance_ratio,
                clusters: HashMap::new(),
                baselines: HashMap::new(),
                wght_axes: HashMap::new(),
                cell_px: HashMap::new(),
                ink_heights: HashMap::new(),
            }),
        })
    }

    /// The pixel size that fits a cell.
    ///
    /// The largest whole size from 6 dots to the width bound whose regular
    /// Latin-1 ink fits the cell height. The width bound is
    /// `floor(cell width / advance ratio)`, the widest integer size at which
    /// the cell still holds one character advance. A cell too short for any
    /// size uses 6 dots.
    pub(crate) fn cell_px(&self, cell: Cell) -> f32 {
        let key = (cell.width, cell.height);
        if let Some(px) = self.state.borrow().cell_px.get(&key) {
            return *px;
        }
        let width_px = {
            let state = self.state.borrow();
            (f32::from(cell.width) / state.advance_ratio).floor() as u16
        };
        let px = clean_px(|px| self.regular_ink_height(px), width_px, cell.height);
        self.state.borrow_mut().cell_px.insert(key, px);
        px
    }

    /// The pixel size the height factor gives a cell.
    ///
    /// It is `floor(cell width / advance ratio)` or three quarters of the cell
    /// height, whichever is smaller, and never below 6 dots. Shaped parts stop
    /// their size search here.
    pub(crate) fn height_factor_px(&self, cell: Cell) -> f32 {
        let width_px = {
            let state = self.state.borrow();
            (f32::from(cell.width) / state.advance_ratio).floor()
        };
        let height_px = (f32::from(cell.height) * 0.75).floor();
        width_px.min(height_px).max(6.0)
    }

    /// The printed Latin-1 height of the primary face at `px`, in cell rows.
    ///
    /// The value is the smallest cell height whose cell baseline prints every
    /// Latin-1 dot of the coverage inside the cell. It counts the rows from
    /// the top of the ink to its bottom plus the rows the cell baseline pushes
    /// the ink down by. The measurement runs the shaping, raster and baseline
    /// paths, not the cell grid, so [`Painter::cell_px`] can ask for it without
    /// recursing. It is cached per pixel size.
    fn regular_ink_height(&self, px: f32) -> u16 {
        let key = px.to_bits();
        if let Some(height) = self.state.borrow().ink_heights.get(&key) {
            return *height;
        }
        let span = {
            let mut state = self.state.borrow_mut();
            let primary = state.primary.clone();
            let lines = shape_lines(
                &mut state.fonts,
                &primary,
                LATIN_1,
                px,
                px,
                requested_weight(false),
            );
            let state = &mut *state;
            let mut top: Option<i64> = None;
            let mut bottom: Option<i64> = None;
            for glyph in lines.iter().flat_map(|line| &line.glyphs) {
                let Some(image) = state.cache.get_image(&mut state.fonts, glyph.cache_key) else {
                    continue;
                };
                let (step, alpha_offset) = match image.content {
                    SwashContent::Mask => (1, 0),
                    SwashContent::Color | SwashContent::SubpixelMask => (4, 3),
                };
                let mask_width = image.placement.width as usize;
                let mut first: Option<u32> = None;
                let mut last: Option<u32> = None;
                for row in 0..image.placement.height {
                    for column in 0..image.placement.width {
                        let pixel = row as usize * mask_width + column as usize;
                        let Some(&alpha) = image.data.get(pixel * step + alpha_offset) else {
                            continue;
                        };
                        if alpha < INK_ALPHA {
                            continue;
                        }
                        first = Some(first.map_or(row, |value| value.min(row)));
                        last = Some(last.map_or(row, |value| value.max(row)));
                    }
                }
                let (Some(first), Some(last)) = (first, last) else {
                    continue;
                };
                let base = i64::from(glyph.y) - i64::from(image.placement.top);
                let glyph_top = base + i64::from(first);
                let glyph_bottom = base + i64::from(last);
                top = Some(top.map_or(glyph_top, |value| value.min(glyph_top)));
                bottom = Some(bottom.map_or(glyph_bottom, |value| value.max(glyph_bottom)));
            }
            top.zip(bottom)
        };
        let Some((top, bottom)) = span else {
            return 0;
        };
        let raw = bottom - top + 1;
        let limit = u16::try_from((px * 2.0 + 8.0).ceil() as i64).unwrap_or(u16::MAX);
        let mut height = raw;
        let ink = loop {
            let cell = u16::try_from(height).unwrap_or(u16::MAX);
            let baseline = i64::from(self.primary_baseline(px, cell));
            if baseline + top >= 0 && baseline + bottom < i64::from(cell) {
                break cell;
            }
            if cell >= limit {
                break u16::try_from(raw).unwrap_or(u16::MAX);
            }
            height += 1;
        };
        self.state.borrow_mut().ink_heights.insert(key, ink);
        ink
    }

    /// Shapes one grapheme cluster at `px` and `weight`, caching the result.
    fn shape_cluster(
        &self,
        text: &str,
        px: f32,
        cell_height: u16,
        weight: fontdb::Weight,
    ) -> Option<ShapedCluster> {
        let key = ClusterKey {
            text: text.to_owned(),
            px_bits: px.to_bits(),
            cell_height,
            weight,
        };
        {
            let state = self.state.borrow();
            if let Some(shaped) = state.clusters.get(&key) {
                return Some(shaped.clone());
            }
        }
        let mut state = self.state.borrow_mut();
        let primary = state.primary.clone();
        let run = shape_text(
            &mut state.fonts,
            &primary,
            text,
            px,
            f32::from(cell_height),
            weight,
        )?;
        let shaped = ShapedCluster {
            advance: run.advance,
            glyphs: run.glyphs,
        };
        state.clusters.insert(key, shaped.clone());
        Some(shaped)
    }

    /// The primary face's baseline at `px`, cached per pixel size and cell height.
    fn primary_baseline(&self, px: f32, cell_height: u16) -> i32 {
        let key = (px.to_bits(), cell_height);
        {
            let state = self.state.borrow();
            if let Some(baseline) = state.baselines.get(&key) {
                return *baseline;
            }
        }
        let baseline = {
            let mut state = self.state.borrow_mut();
            let primary = state.primary.clone();
            shape_text(
                &mut state.fonts,
                &primary,
                "M",
                px,
                f32::from(cell_height),
                requested_weight(false),
            )
            .map_or(0, |run| run.baseline.round() as i32)
        };
        self.state.borrow_mut().baselines.insert(key, baseline);
        baseline
    }

    /// Draws glyph masks scaled by the pen's magnification.
    ///
    /// A bold request draws the glyph's own bold face. The one-dot strike is
    /// added only for a glyph whose face cannot reach the requested weight.
    fn draw_glyph_masks(&self, target: &mut Bitmap, glyphs: &[PhysicalGlyph], pen: &GlyphPen) {
        let mut state = self.state.borrow_mut();
        let state = &mut *state;
        for glyph in glyphs {
            let cache_key = glyph.cache_key;
            let strike = pen.bold
                && !face_reaches_weight(
                    state.fonts.db(),
                    &mut state.wght_axes,
                    cache_key.font_id,
                    cache_key.font_weight,
                );
            let Some(image) = state.cache.get_image(&mut state.fonts, cache_key) else {
                continue;
            };
            let (step, alpha_offset) = match image.content {
                SwashContent::Mask => (1, 0),
                SwashContent::Color | SwashContent::SubpixelMask => (4, 3),
            };
            let mask_width = image.placement.width as usize;
            for row in 0..image.placement.height {
                for col in 0..image.placement.width {
                    let pixel = row as usize * mask_width + col as usize;
                    let Some(&alpha) = image.data.get(pixel * step + alpha_offset) else {
                        continue;
                    };
                    if alpha < INK_ALPHA {
                        continue;
                    }
                    let dx = i64::from(pen.x)
                        + (i64::from(glyph.x) + i64::from(image.placement.left) + i64::from(col))
                            * i64::from(pen.scale_x);
                    let dy = i64::from(pen.baseline_y)
                        - i64::from(image.placement.top) * i64::from(pen.scale_y)
                        + (i64::from(glyph.y) + i64::from(row)) * i64::from(pen.scale_y);
                    for oy in 0..pen.scale_y {
                        for ox in 0..pen.scale_x {
                            let x = dx + i64::from(ox);
                            let y = dy + i64::from(oy);
                            plot(target, pen.bounds, x, y, !pen.ink_white);
                            if strike {
                                plot(target, pen.bounds, x + 1, y, !pen.ink_white);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The weight that regular or bold text asks a face to draw.
fn requested_weight(bold: bool) -> fontdb::Weight {
    if bold {
        fontdb::Weight::BOLD
    } else {
        fontdb::Weight::NORMAL
    }
}

/// Whether the face behind a shaped glyph reaches the requested weight.
///
/// The `wght` axis is read once per face and cached, because a system face
/// backed by a file would otherwise be reopened for every glyph.
fn face_reaches_weight(
    db: &fontdb::Database,
    axes: &mut HashMap<fontdb::ID, Option<(f32, f32)>>,
    id: fontdb::ID,
    requested: fontdb::Weight,
) -> bool {
    let Some(face) = db.face(id) else {
        return true;
    };
    let axis = match axes.get(&id) {
        Some(axis) => *axis,
        None => {
            let axis = fonts::wght_axis(db, id);
            axes.insert(id, axis);
            axis
        }
    };
    fonts::face_can_reach_weight(face.weight, axis, requested)
}

/// Shapes a string with the primary face's attributes.
fn shape_text(
    fonts: &mut FontSystem,
    primary: &FaceRef,
    text: &str,
    px: f32,
    line_height: f32,
    weight: fontdb::Weight,
) -> Option<ShapedRun> {
    let buffer = shape_buffer(fonts, primary, text, px, line_height, weight);
    let run = buffer.layout_runs().next()?;
    Some(ShapedRun {
        advance: run.line_w,
        baseline: run.line_y,
        glyphs: run
            .glyphs
            .iter()
            .map(|glyph| glyph.physical((0.0, 0.0), 1.0))
            .collect(),
    })
}

/// Shapes every line of a whole string.
fn shape_lines(
    fonts: &mut FontSystem,
    primary: &FaceRef,
    text: &str,
    px: f32,
    line_height: f32,
    weight: fontdb::Weight,
) -> Vec<ShapedLine> {
    let buffer = shape_buffer(fonts, primary, text, px, line_height, weight);
    buffer
        .layout_runs()
        .map(|run| ShapedLine {
            index: run.line_i,
            width: run.line_w,
            glyphs: run
                .glyphs
                .iter()
                .map(|glyph| glyph.physical((0.0, 0.0), 1.0))
                .collect(),
        })
        .collect()
}

/// Builds and shapes a buffer with the primary face's attributes.
fn shape_buffer(
    fonts: &mut FontSystem,
    primary: &FaceRef,
    text: &str,
    px: f32,
    line_height: f32,
    weight: fontdb::Weight,
) -> Buffer {
    let family = primary.family.clone();
    let attrs = face_attrs(&family, primary, weight);
    let mut buffer = Buffer::new_empty(Metrics::new(px, line_height.max(1.0)));
    buffer.set_hinting(Hinting::Disabled);
    buffer.set_wrap(Wrap::None);
    buffer.set_size(None, None);
    buffer.set_text(text, &attrs, Shaping::Advanced, Some(Align::Left));
    buffer.shape_until_scroll(fonts, false);
    buffer
}

/// The largest whole size whose measured ink height fits `height`.
///
/// The search steps down from `width_px`, the width bound, one pixel at a
/// time and stops at the first size whose `ink_height` is at most `height`.
/// It returns 6 when no larger size fits.
fn clean_px(ink_height: impl Fn(f32) -> u16, width_px: u16, height: u16) -> f32 {
    let mut px = f32::from(width_px);
    while px > 6.0 {
        if ink_height(px) <= height {
            return px;
        }
        px -= 1.0;
    }
    6.0
}

/// The advance of "M" at 100 px over 100, with a sane fallback.
fn advance_ratio(fonts: &mut FontSystem, primary: &FaceRef) -> f32 {
    let ratio = shape_text(fonts, primary, "M", 100.0, 100.0, requested_weight(false))
        .map_or(0.6, |run| run.advance / 100.0);
    if (0.1..=3.0).contains(&ratio) {
        ratio
    } else {
        0.6
    }
}

/// Sets one dot when it is inside `bounds` and the bitmap.
fn plot(target: &mut Bitmap, bounds: Bounds, x: i64, y: i64, black: bool) {
    if x < i64::from(bounds.x0)
        || x >= i64::from(bounds.x1)
        || y < i64::from(bounds.y0)
        || y >= i64::from(bounds.y1)
    {
        return;
    }
    target.set(x as u16, y as u16, black);
}

/// Fills a rectangle, clipped to `bounds` and the bitmap.
fn fill_box(target: &mut Bitmap, bounds: Bounds, x0: i64, y0: i64, x1: i64, y1: i64, black: bool) {
    let x0 = x0.max(i64::from(bounds.x0));
    let y0 = y0.max(i64::from(bounds.y0));
    let x1 = x1.min(i64::from(bounds.x1));
    let y1 = y1.min(i64::from(bounds.y1));
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    for y in y0..y1 {
        for x in x0..x1 {
            target.set(x as u16, y as u16, black);
        }
    }
}

/// Clamps a dot position to the `i32` range.
fn dot(value: i64) -> i32 {
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

#[cfg(test)]
mod tests {
    use cosmic_text::fontdb::Weight;

    use super::{clean_px, requested_weight};

    #[test]
    fn the_requested_weights_are_four_hundred_and_seven_hundred() {
        assert_eq!(requested_weight(false), Weight(400));
        assert_eq!(requested_weight(true), Weight(700));
    }

    #[test]
    fn clean_px_takes_the_largest_size_that_fits() {
        let ink_height = |px: f32| (px * 1.2).ceil() as u16;
        assert_eq!(clean_px(ink_height, 30, 24), 20.0);
        assert_eq!(clean_px(ink_height, 30, 17), 14.0);
        assert_eq!(clean_px(ink_height, 30, 28), 23.0);
        assert_eq!(clean_px(ink_height, 30, 8), 6.0);
        assert_eq!(clean_px(ink_height, 30, 7), 6.0);
    }
}

#[cfg(all(test, feature = "bundled-font"))]
mod bundled_face_tests {
    use std::sync::Arc;

    use cosmic_text::fontdb::{Family, Query, Source, Stretch, Style, Weight};
    use slipkit_core::profile::Cell;

    use super::Painter;
    use super::fonts::bundled_db_with;

    #[test]
    fn height_factor_px_pins_the_height_factor_sizes() {
        let painter = Painter::new().unwrap();
        let pins = [
            (12, 24, 18.0),
            (9, 17, 12.0),
            (9, 24, 14.0),
            (16, 16, 12.0),
            (19, 19, 14.0),
            (5, 8, 6.0),
            (5, 5, 6.0),
            (10, 100, 16.0),
            (13, 100, 21.0),
        ];
        for (width, height, expected) in pins {
            let cell = Cell { width, height };
            assert_eq!(painter.height_factor_px(cell), expected, "{cell:?}");
        }
    }

    #[test]
    fn cell_px_pins_the_bundled_sizes() {
        let painter = Painter::new().unwrap();
        let pins = [
            (
                Cell {
                    width: 12,
                    height: 24,
                },
                20.0,
            ),
            (
                Cell {
                    width: 9,
                    height: 17,
                },
                12.0,
            ),
            (
                Cell {
                    width: 9,
                    height: 24,
                },
                14.0,
            ),
            (
                Cell {
                    width: 16,
                    height: 16,
                },
                11.0,
            ),
            (
                Cell {
                    width: 19,
                    height: 19,
                },
                15.0,
            ),
            (
                Cell {
                    width: 13,
                    height: 24,
                },
                20.0,
            ),
        ];
        for (cell, expected) in pins {
            assert_eq!(painter.cell_px(cell), expected, "{cell:?}");
        }
        assert!(
            painter.regular_ink_height(20.0) <= 24,
            "twenty pixels fit a twenty-four dot cell"
        );
        assert!(
            painter.regular_ink_height(21.0) > 24,
            "twenty-one pixels do not"
        );
    }

    #[test]
    fn a_plex_regular_system_face_does_not_shadow_medium() {
        let regular = include_bytes!("../../testdata/IBMPlexMono-Regular.ttf");
        let naskh = include_bytes!("../../testdata/noto-naskh-arabic-subset.ttf");
        let (db, bundled) = bundled_db_with(|db| {
            db.load_font_source(Source::Binary(Arc::new(regular)));
            db.load_font_source(Source::Binary(Arc::new(naskh)));
        });
        let medium = bundled.regular.expect("the bundled regular face loads");
        let family = String::from("IBM Plex Mono");
        let faces: Vec<_> = db
            .faces()
            .filter(|face| {
                face.families
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&family))
            })
            .collect();
        assert_eq!(faces.len(), 2, "only the bundled faces keep the family");
        assert!(
            db.faces().any(|face| face
                .families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case("Noto Naskh Arabic"))),
            "a face outside the bundled family survives the filter"
        );
        let query = Query {
            families: &[Family::Name(&family)],
            weight: Weight::NORMAL,
            stretch: Stretch::Normal,
            style: Style::Normal,
        };
        let resolved = db.query(&query).expect("the family resolves");
        assert_eq!(resolved, medium, "the bundled face wins the family");
        assert_eq!(
            db.face(resolved).map(|face| face.weight),
            Some(Weight::MEDIUM)
        );
    }
}
