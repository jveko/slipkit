//! Cell-grid text drawing.

use slipkit_core::Profile;
use slipkit_core::layout::TextStyle;
use slipkit_core::profile::Cell;
use slipkit_core::protocol::Bitmap;
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::{Bounds, GlyphPen, Painter, ShapedLine, dot, fill_box, shape_lines};
use crate::geometry::{Point, Size, TextOptions};

/// The cell grid of one line of text.
struct CellLayout {
    cell: Cell,
    scale_x: u32,
    scale_y: u32,
    cell_width: u32,
    cell_height: u32,
    total: u32,
    size: Size,
}

impl CellLayout {
    /// Measures `text` on the cell grid of `profile`.
    fn new(text: &str, style: &TextStyle, profile: &Profile) -> Self {
        let cell = profile.cell(style.font);
        let scale_x = u32::from(style.size[0].clamp(1, 8));
        let scale_y = u32::from(style.size[1].clamp(1, 8));
        let cell_width = u32::from(cell.width).saturating_mul(scale_x);
        let cell_height = u32::from(cell.height).saturating_mul(scale_y);
        let total = width_of(text);
        let size = Size {
            width: total.saturating_mul(cell_width),
            height: cell_height,
        };
        Self {
            cell,
            scale_x,
            scale_y,
            cell_width,
            cell_height,
            total,
            size,
        }
    }
}

/// The shaped lines of a whole string and its unclipped size.
struct ShapedLayout {
    lines: Vec<ShapedLine>,
    scale_x: u32,
    scale_y: u32,
    cell_height: u32,
    size: Size,
}

impl Painter {
    /// Shapes a whole string and computes its unclipped size.
    fn shaped_layout(&self, text: &str, style: &TextStyle, profile: &Profile) -> ShapedLayout {
        let cell = profile.cell(style.font);
        let scale_x = u32::from(style.size[0].clamp(1, 8));
        let scale_y = u32::from(style.size[1].clamp(1, 8));
        let px = self.cell_px(cell);
        let lines = {
            let mut state = self.state.borrow_mut();
            let primary = state.primary.clone();
            shape_lines(&mut state.fonts, &primary, text, px, f32::from(cell.height))
        };
        let mut line_count = 0u32;
        let mut widest = 0.0f32;
        for line in &lines {
            line_count = line_count.max(u32::try_from(line.index + 1).unwrap_or(u32::MAX));
            widest = widest.max(line.width);
        }
        let width = (widest * scale_x as f32).ceil() as u32;
        let height = line_count
            .saturating_mul(u32::from(cell.height))
            .saturating_mul(scale_y);
        ShapedLayout {
            lines,
            scale_x,
            scale_y,
            cell_height: u32::from(cell.height),
            size: Size { width, height },
        }
    }
}

impl Painter {
    /// Draws one line of text on the printer's cell grid.
    ///
    /// Each grapheme cluster is shaped alone and centered in the cells that
    /// the whole-string display width gives it. Controls draw no glyph but keep
    /// their cells. Whitespace draws no glyph but keeps its cells. Ink never
    /// leaves the returned box, so a cluster that shapes wider than its cells
    /// cannot spill into a neighbor.
    ///
    /// The origin may be negative. The returned size is the unclipped text
    /// extent in dots.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::layout::TextStyle;
    /// use slipkit_core::profile::by_id;
    /// use slipkit_core::protocol::Bitmap;
    /// use slipkit_render::{Painter, Point};
    ///
    /// let profile = by_id("TM-T88V").unwrap();
    /// # let Ok(painter) = Painter::new() else { return };
    /// let mut bitmap = Bitmap::new(48, 24).unwrap();
    /// let size = painter.draw_cell_text(
    ///     &mut bitmap,
    ///     "Hi",
    ///     &TextStyle::default(),
    ///     &profile,
    ///     Point { x: 0, y: 0 },
    /// );
    /// assert_eq!(size.width, 24);
    /// ```
    pub fn draw_cell_text(
        &self,
        target: &mut Bitmap,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        at: Point,
    ) -> Size {
        let layout = CellLayout::new(text, style, profile);
        if layout.total == 0 || layout.cell_width == 0 || layout.cell_height == 0 {
            return layout.size;
        }
        let bounds = Bounds {
            x0: at.x,
            y0: at.y,
            x1: dot(i64::from(at.x) + i64::from(layout.size.width)),
            y1: dot(i64::from(at.y) + i64::from(layout.size.height)),
        }
        .intersection(Bounds::of_bitmap(target));
        let px = self.cell_px(layout.cell);
        let baseline = i64::from(self.style_baseline(style, profile));
        let cell_y = i64::from(at.y);
        let baseline_y = dot(cell_y + baseline);

        for (start, cluster) in text.grapheme_indices(true) {
            let Some(first) = cluster.chars().next() else {
                continue;
            };
            let prefix = width_of(&text[..start]);
            let next = width_of(&text[..start + cluster.len()]);
            let cols = next.saturating_sub(prefix);
            if cols == 0 || first.is_control() {
                continue;
            }
            let box_width = cols.saturating_mul(layout.cell_width);
            let cell_x = i64::from(at.x) + i64::from(prefix) * i64::from(layout.cell_width);
            let right = cell_x + i64::from(box_width);
            let bottom = cell_y + i64::from(layout.cell_height);

            if style.invert {
                fill_box(target, bounds, cell_x, cell_y, right, bottom, true);
            }

            if !first.is_whitespace()
                && let Some(shape) = self.shape_cluster(cluster, px, layout.cell.height)
            {
                let shaped_width = (shape.advance * layout.scale_x as f32).round() as i64;
                let offset = (i64::from(box_width) - shaped_width) / 2;
                let pen = GlyphPen {
                    x: dot(cell_x + offset),
                    baseline_y,
                    scale_x: layout.scale_x,
                    scale_y: layout.scale_y,
                    ink_white: style.invert,
                    bold: style.bold,
                    bounds,
                };
                self.draw_glyph_masks(target, &shape.glyphs, &pen);
            }

            if style.underline {
                let row = (cell_y + baseline + 2).min(bottom - 1);
                fill_box(target, bounds, cell_x, row, right, row + 1, !style.invert);
            }
        }

        layout.size
    }

    /// Draws shaped text into a bitmap.
    ///
    /// The whole string is shaped at once, so joining, reordering, marks and
    /// fallback work across cluster boundaries. Glyphs keep their shaped
    /// advances instead of the cell grid. Each line starts one cell height
    /// below the previous one. Bold, underline, invert and magnification follow
    /// the cell-grid rules.
    ///
    /// When [`TextOptions::clip`] is set, every dot and fill is also clipped to
    /// that rectangle. The returned size is the unclipped extent of the text.
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::layout::TextStyle;
    /// use slipkit_core::profile::by_id;
    /// use slipkit_core::protocol::Bitmap;
    /// use slipkit_render::{Painter, Point, TextOptions};
    ///
    /// let profile = by_id("TM-T88V").unwrap();
    /// # let Ok(painter) = Painter::new() else { return };
    /// let mut bitmap = Bitmap::new(64, 24).unwrap();
    /// let size = painter.draw_shaped_text(
    ///     &mut bitmap,
    ///     "Kopi",
    ///     &TextStyle::default(),
    ///     &profile,
    ///     Point { x: 0, y: 0 },
    ///     TextOptions::default(),
    /// );
    /// assert!(size.height > 0);
    /// ```
    pub fn draw_shaped_text(
        &self,
        target: &mut Bitmap,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        at: Point,
        options: TextOptions,
    ) -> Size {
        let layout = self.shaped_layout(text, style, profile);
        let cell = profile.cell(style.font);
        let primary = i64::from(self.primary_baseline(self.cell_px(cell), cell.height));
        let mut bounds = Bounds::of_bitmap(target);
        if let Some(clip) = options.clip {
            bounds = bounds.intersection(Bounds::of_rect(clip));
        }
        for line in &layout.lines {
            let advance = dot((line.width * layout.scale_x as f32).ceil() as i64);
            let line_index = i64::try_from(line.index).unwrap_or(i64::MAX);
            let baseline = dot(i64::from(at.y)
                + (primary + line_index * i64::from(cell.height)) * i64::from(layout.scale_y));
            if style.invert {
                let top = dot(i64::from(at.y)
                    + line_index * i64::from(layout.cell_height) * i64::from(layout.scale_y));
                let height = dot(i64::from(layout.cell_height) * i64::from(layout.scale_y));
                fill_box(
                    target,
                    bounds,
                    i64::from(at.x),
                    i64::from(top),
                    i64::from(at.x) + i64::from(advance),
                    i64::from(top) + i64::from(height),
                    true,
                );
            }
            let pen = GlyphPen {
                x: at.x,
                baseline_y: baseline,
                scale_x: layout.scale_x,
                scale_y: layout.scale_y,
                ink_white: style.invert,
                bold: style.bold,
                bounds,
            };
            self.draw_glyph_masks(target, &line.glyphs, &pen);
            if style.underline {
                let row = i64::from(baseline) + 2;
                fill_box(
                    target,
                    bounds,
                    i64::from(at.x),
                    row,
                    i64::from(at.x) + i64::from(advance),
                    row + 1,
                    !style.invert,
                );
            }
        }
        layout.size
    }

    /// Measures shaped text without drawing it.
    ///
    /// The width is the widest shaped line times the horizontal magnification,
    /// rounded up to whole dots. The height is the line count times the cell
    /// height and the vertical magnification. These are the values
    /// [`Painter::draw_shaped_text`] returns.
    pub fn measure_shaped_text(&self, text: &str, style: &TextStyle, profile: &Profile) -> Size {
        self.shaped_layout(text, style, profile).size
    }

    /// Measures one line of cell-grid text without drawing it.
    ///
    /// The width is the whole-string display width times the cell width and
    /// horizontal magnification. The height is the cell height times the
    /// vertical magnification.
    pub fn measure_cell_text(&self, text: &str, style: &TextStyle, profile: &Profile) -> Size {
        CellLayout::new(text, style, profile).size
    }

    /// The baseline of `style` in dots, from the top of its cell.
    ///
    /// The primary face's baseline is scaled by the vertical magnification, so
    /// runs of different sizes can align on one baseline.
    pub(crate) fn style_baseline(&self, style: &TextStyle, profile: &Profile) -> i32 {
        let cell = profile.cell(style.font);
        let baseline = self.primary_baseline(self.cell_px(cell), cell.height);
        baseline.saturating_mul(i32::from(style.size[1].clamp(1, 8)))
    }

    /// Characters no loaded face can draw, in input order, without duplicates.
    ///
    /// Control characters are ignored. A cluster is reported when it shapes to
    /// no glyphs or to a glyph index of zero, including whitespace that no face
    /// has, and the first character of that cluster is reported.
    pub fn missing_glyphs(&self, text: &str, style: &TextStyle, profile: &Profile) -> Vec<char> {
        let cell = profile.cell(style.font);
        let px = self.cell_px(cell);
        let mut missing = Vec::new();
        for (_, cluster) in text.grapheme_indices(true) {
            let Some(first) = cluster.chars().next() else {
                continue;
            };
            if first.is_control() {
                continue;
            }
            let absent = match self.shape_cluster(cluster, px, cell.height) {
                None => true,
                Some(shape) => {
                    shape.glyphs.is_empty()
                        || shape
                            .glyphs
                            .iter()
                            .any(|glyph| glyph.cache_key.glyph_id == 0)
                }
            };
            if absent && !missing.contains(&first) {
                missing.push(first);
            }
        }
        missing
    }
}

/// The whole-string display width, saturated to `u32`.
fn width_of(text: &str) -> u32 {
    u32::try_from(UnicodeWidthStr::width(text)).unwrap_or(u32::MAX)
}
