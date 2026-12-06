//! Cell-grid text drawing.

use cosmic_text::SwashContent;
use slipkit_core::Profile;
use slipkit_core::layout::{
    MeasuredText, TextFit, TextMeasure, TextStyle, collapse_spaces, display_width, line_chunks,
};
use slipkit_core::profile::Cell;
use slipkit_core::protocol::Bitmap;
use unicode_segmentation::UnicodeSegmentation;

use super::{
    Bounds, GlyphPen, INK_ALPHA, Painter, ShapedLine, dot, face_reaches_weight, fill_box,
    requested_weight, shape_buffer, shape_lines,
};
use crate::Error;
use crate::geometry::{Point, ShapedInk, Size, TextOptions};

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
        let total = u32::try_from(display_width(text)).unwrap_or(u32::MAX);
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
            shape_lines(
                &mut state.fonts,
                &primary,
                text,
                px,
                f32::from(cell.height),
                requested_weight(style.bold),
            )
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
            let prefix = u32::try_from(display_width(&text[..start])).unwrap_or(u32::MAX);
            let next =
                u32::try_from(display_width(&text[..start + cluster.len()])).unwrap_or(u32::MAX);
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
                && let Some(shape) = self.shape_cluster(
                    cluster,
                    px,
                    layout.cell.height,
                    requested_weight(style.bold),
                )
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
    /// advances instead of the cell grid. Each line starts one line box below
    /// the previous one; the box is the cell height times the vertical
    /// magnification unless [`TextOptions::line_height`] sets it. Bold,
    /// underline, invert and magnification follow the cell-grid rules.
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
        let scale_y = style.size[1].clamp(1, 8);
        let box_height = options.line_height.unwrap_or_else(|| {
            u16::try_from(u32::from(cell.height).saturating_mul(u32::from(scale_y)))
                .unwrap_or(u16::MAX)
        });
        let primary = i64::from(self.shaped_baseline(style, profile, box_height));
        let box_height = i64::from(box_height);
        let mut bounds = Bounds::of_bitmap(target);
        if let Some(clip) = options.clip {
            bounds = bounds.intersection(Bounds::of_rect(clip));
        }
        for line in &layout.lines {
            let advance = dot((line.width * layout.scale_x as f32).ceil() as i64);
            let line_index = i64::try_from(line.index).unwrap_or(i64::MAX);
            let baseline = dot(i64::from(at.y) + primary + line_index * box_height);
            if style.invert {
                let top = dot(i64::from(at.y) + line_index * box_height);
                let height = dot(box_height);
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
                scale_y: u32::from(scale_y),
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
        let mut size = layout.size;
        if let Some(last) = layout.lines.iter().map(|line| line.index).max() {
            let lines = u32::try_from(last.saturating_add(1)).unwrap_or(u32::MAX);
            size.height = lines.saturating_mul(u32::try_from(box_height).unwrap_or(u32::MAX));
        }
        size
    }

    /// Measures shaped text without drawing it.
    ///
    /// The width is the widest shaped line times the horizontal magnification,
    /// rounded up to whole dots. The height is the line count times the cell
    /// height and the vertical magnification. These are the values
    /// [`Painter::draw_shaped_text`] returns with default [`TextOptions`].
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
            let absent =
                match self.shape_cluster(cluster, px, cell.height, requested_weight(style.bold)) {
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

impl Painter {
    /// The shaped width of one candidate line in target dots.
    fn shaped_width(&self, text: &str, style: &TextStyle, profile: &Profile) -> u32 {
        let cell = profile.cell(style.font);
        let px = self.cell_px(cell);
        let scale_x = u32::from(style.size[0].clamp(1, 8));
        let widest = {
            let mut state = self.state.borrow_mut();
            let primary = state.primary.clone();
            shape_lines(
                &mut state.fonts,
                &primary,
                text,
                px,
                f32::from(cell.height),
                requested_weight(style.bold),
            )
            .iter()
            .map(|line| line.width)
            .fold(0.0_f32, f32::max)
        };
        (widest * scale_x as f32).ceil() as u32
    }

    /// The widest piece of `text` as one line.
    fn min_content_lines(&self, text: &str, style: &TextStyle, profile: &Profile) -> Vec<String> {
        let mut widest: Option<(u32, String)> = None;
        for paragraph in text.split('\n') {
            let normalized = collapse_spaces(paragraph);
            for chunk in line_chunks(&normalized) {
                let width = self.shaped_width(chunk.text, style, profile);
                if widest.as_ref().is_none_or(|(best, _)| width > *best) {
                    widest = Some((width, chunk.text.to_owned()));
                }
            }
        }
        match widest {
            Some((_, piece)) => vec![piece],
            None => vec![String::new()],
        }
    }

    /// Wraps `text` greedily at the Unicode line-break opportunities for a
    /// `limit` dot box.
    fn wrap_lines(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        limit: u16,
    ) -> Vec<String> {
        let limit = u32::from(limit);
        let mut lines = Vec::new();
        for paragraph in text.split('\n') {
            let normalized = collapse_spaces(paragraph);
            let mut current = String::new();
            for chunk in line_chunks(&normalized) {
                let separator = usize::from(chunk.space_before && !current.is_empty());
                let mut candidate =
                    String::with_capacity(current.len() + separator + chunk.text.len());
                candidate.push_str(&current);
                if separator == 1 {
                    candidate.push(' ');
                }
                candidate.push_str(chunk.text);
                if self.shaped_width(&candidate, style, profile) <= limit {
                    current = candidate;
                } else if current.is_empty() {
                    current.push_str(chunk.text);
                } else {
                    lines.push(core::mem::replace(&mut current, chunk.text.to_owned()));
                }
            }
            lines.push(current);
        }
        lines
    }
}

impl TextMeasure for Painter {
    /// Measures shaped text for layout.
    ///
    /// The width is the widest line times the horizontal magnification, rounded
    /// up to whole dots. The lines break at `\n` into paragraphs, then greedily
    /// at the positions where the Unicode line-breaking rules allow a break for
    /// [`TextFit::Width`]. Adjacent spaces collapse to one before the break
    /// rules run, so a run of ordinary spaces prints as one space. A piece with
    /// no break opportunity stays alone on its line; the drawing caller reports
    /// a line wider than its box. [`TextFit::MinContent`] returns the widest
    /// piece and [`TextFit::MaxContent`] returns the paragraphs unwrapped. When
    /// the style turns wrapping off, every fit returns the paragraphs.
    ///
    /// `line_height` is the minimum room for the ink: the profile cell height
    /// plus a twelfth of it, times the vertical magnification. That is 26 dots
    /// for a 24-dot cell and 18 for a 17-dot cell. Layout raises it to the line
    /// stride and stores the stride in
    /// [`slipkit_core::layout::PlacedLeaf::line_box`]. A caller that draws the
    /// leaf passes that box here, so the draw and the ink check share one
    /// height. [`Painter::measure_shaped_text`] reports the cell-height size of
    /// a default draw instead.
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        let cell = profile.cell(style.font);
        let scale_y = u32::from(style.size[1].clamp(1, 8));
        let reserve = u32::from(cell.height) + (u32::from(cell.height) / 12).max(1);
        let line_height = reserve.saturating_mul(scale_y).min(u32::from(u16::MAX)) as u16;
        let lines = if !style.wrap {
            paragraphs(text)
        } else {
            match fit {
                TextFit::MinContent => self.min_content_lines(text, style, profile),
                TextFit::MaxContent => paragraphs(text),
                TextFit::Width(limit) => self.wrap_lines(text, style, profile, limit),
            }
        };
        let width = lines
            .iter()
            .map(|line| self.shaped_width(line, style, profile))
            .max()
            .unwrap_or(0)
            .min(u32::from(u16::MAX)) as u16;
        MeasuredText {
            width,
            lines,
            line_height,
        }
    }
}

impl Painter {
    /// Returns the baseline offset in dots that a shaped draw uses inside a
    /// line box of `line_height`.
    ///
    /// The baseline comes from the primary face measured in the box, so a
    /// taller box moves it down and keeps room above and below the glyphs. The
    /// vertical magnification scales both the box and the baseline. Layout
    /// stores the line stride in [`slipkit_core::layout::PlacedLeaf::line_box`].
    /// A caller that draws the leaf passes that box here, so the draw and the
    /// ink check share one height.
    pub fn shaped_baseline(&self, style: &TextStyle, profile: &Profile, line_height: u16) -> u16 {
        let cell = profile.cell(style.font);
        let scale_y = u32::from(style.size[1].clamp(1, 8));
        let unscaled = (u32::from(line_height) / scale_y).max(1);
        let unscaled = u16::try_from(unscaled).unwrap_or(u16::MAX);
        let baseline = self.primary_baseline(self.cell_px(cell), unscaled);
        let scaled = i64::from(baseline.max(0)) * i64::from(scale_y);
        scaled.clamp(0, i64::from(line_height)) as u16
    }

    /// Measures the greatest ink around the line origin, in dots.
    ///
    /// The vertical extents are the bounding box of the same glyph images the
    /// draw plots, so text whose ink fits its box draws without clipping. Only
    /// images with nonzero width and height count, and a blank glyph
    /// contributes nothing. The horizontal extents come from the mask columns
    /// the draw plots, that is only pixels whose alpha reaches the ink
    /// threshold, so anti-aliasing that never prints does not count as ink. A
    /// glyph with no plotted pixel contributes no horizontal extents. A
    /// non-blank glyph with no image is an error, because its ink would go
    /// unmeasured. The vertical magnification scales the vertical extents and
    /// the horizontal magnification scales the horizontal ones. Inverted text
    /// fills its box, so its horizontal extents are zero.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Font`] when a glyph that is not blank has no raster
    /// image.
    pub fn shaped_ink(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
    ) -> Result<ShapedInk, Error> {
        let cell = profile.cell(style.font);
        let px = self.cell_px(cell);
        let scale_x = u32::from(style.size[0].clamp(1, 8));
        let scale_y = u32::from(style.size[1].clamp(1, 8));
        let mut above = 0u32;
        let mut below = 0u32;
        let mut left = 0u32;
        let mut right = 0u32;
        let mut seen = false;
        {
            let mut state = self.state.borrow_mut();
            let primary = state.primary.clone();
            let buffer = shape_buffer(
                &mut state.fonts,
                &primary,
                text,
                px,
                f32::from(cell.height),
                requested_weight(style.bold),
            );
            let state = &mut *state;
            for run in buffer.layout_runs() {
                let advance = (run.line_w * scale_x as f32).ceil() as i64;
                for glyph in run.glyphs {
                    let blank = glyph_is_blank(run.text, glyph.start, glyph.end);
                    let physical = glyph.physical((0.0, 0.0), 1.0);
                    let strike = style.bold
                        && !face_reaches_weight(
                            state.fonts.db(),
                            &mut state.wght_axes,
                            physical.cache_key.font_id,
                            physical.cache_key.font_weight,
                        );
                    let Some(image) = state.cache.get_image(&mut state.fonts, physical.cache_key)
                    else {
                        if blank {
                            continue;
                        }
                        return Err(Error::Font(format!(
                            "no image for glyph {}",
                            physical.cache_key.glyph_id
                        )));
                    };
                    if image.placement.width == 0 || image.placement.height == 0 {
                        continue;
                    }
                    seen = true;
                    let top = i64::from(image.placement.top) - i64::from(physical.y);
                    let height = i64::from(image.placement.height);
                    if top > 0 {
                        above = above.max(u32::try_from(top).unwrap_or(u32::MAX));
                    }
                    let bottom = height - top;
                    if bottom > 0 {
                        below = below.max(u32::try_from(bottom).unwrap_or(u32::MAX));
                    }
                    if !style.invert {
                        let (step, alpha_offset) = match image.content {
                            SwashContent::Mask => (1, 0),
                            SwashContent::Color | SwashContent::SubpixelMask => (4, 3),
                        };
                        let mask_width = image.placement.width as usize;
                        let mut first: Option<usize> = None;
                        let mut last: Option<usize> = None;
                        for row in 0..image.placement.height as usize {
                            for column in 0..mask_width {
                                let pixel = row * mask_width + column;
                                let Some(&alpha) = image.data.get(pixel * step + alpha_offset)
                                else {
                                    continue;
                                };
                                if alpha < INK_ALPHA {
                                    continue;
                                }
                                first = Some(first.map_or(column, |value| value.min(column)));
                                last = Some(last.map_or(column, |value| value.max(column)));
                            }
                        }
                        if let (Some(first), Some(last)) = (first, last) {
                            let base = i64::from(physical.x) + i64::from(image.placement.left);
                            let start = (base + i64::from(first as u32)) * i64::from(scale_x);
                            let mut end = (base + i64::from(last as u32) + 1) * i64::from(scale_x);
                            if strike {
                                end += 1;
                            }
                            if start < 0 {
                                left = left.max(u32::try_from(-start).unwrap_or(u32::MAX));
                            }
                            if end > advance {
                                right = right.max(u32::try_from(end - advance).unwrap_or(u32::MAX));
                            }
                        }
                    }
                }
            }
        }
        if !seen {
            return Ok(ShapedInk::default());
        }
        let above = above.saturating_mul(scale_y);
        let below = below.saturating_mul(scale_y);
        Ok(ShapedInk {
            above: above.min(u32::from(u16::MAX)) as u16,
            below: below.min(u32::from(u16::MAX)) as u16,
            left: left.min(u32::from(u16::MAX)) as u16,
            right: right.min(u32::from(u16::MAX)) as u16,
        })
    }
}

/// Whether the glyph's text slice holds only whitespace or control characters.
///
/// A slice that is out of range has no text to judge, so it is not blank.
fn glyph_is_blank(text: &str, start: usize, end: usize) -> bool {
    text.get(start..end)
        .is_some_and(|slice| slice.chars().all(|c| c.is_whitespace() || c.is_control()))
}

/// The paragraphs of `text`, preserving each one byte for byte.
fn paragraphs(text: &str) -> Vec<String> {
    text.split('\n').map(String::from).collect()
}

#[cfg(test)]
mod tests {
    use super::glyph_is_blank;

    #[test]
    fn an_unreadable_glyph_slice_is_not_blank() {
        assert!(!glyph_is_blank("abc", 3, 5));
        assert!(!glyph_is_blank("abc", 2, 1));
        assert!(glyph_is_blank("a b", 1, 2));
        assert!(glyph_is_blank("a\tb", 1, 2));
        assert!(glyph_is_blank("abc", 3, 3));
    }
}
