//! Drawing a band with the page painter.
//!
//! A band carries the parts to draw in printer dots. The rasterizer walks the
//! parts in order and paints each one into one bitmap of exactly the band
//! size. Text parts are one line each, already placed by the layout.

use std::borrow::Cow;

use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
use slipkit_core::model::TextAlign;
use slipkit_core::profile::Profile;
use slipkit_core::protocol::Bitmap;
use slipkit_core::raster::{BandImage, BandPart, RasterError, Rasterize, TextMode};

use crate::painter::normalized_text;
use crate::{BarcodeSpec, Error, Painter, Point, Rect, ShapedInk, Size, TextOptions};

/// Draws bands with a [`Painter`].
///
/// The rasterizer also measures shaped text for layout, so one value serves
/// both the layout pass and the draw pass. It borrows the painter and draws
/// every part into one bitmap of the band size.
///
/// # Errors
///
/// [`Rasterize::draw`] returns [`RasterError::Content`] for a part that cannot
/// be drawn: a character no loaded font covers, a shaped line wider than its
/// box or one that wraps onto a second line, shaped ink above, below or beside
/// its box, or an image or symbol the painter rejects. A missing whitespace
/// character draws as a space instead. It returns
/// [`RasterError::Render`] for a band size outside the bitmap range, a font
/// failure while measuring ink, and a part kind or text mode this rasterizer
/// does not draw.
///
/// # Examples
///
/// ```
/// use slipkit_core::layout::TextStyle;
/// use slipkit_core::profile::by_id;
/// use slipkit_core::raster::{BandImage, BandPart, Rasterize, TextMode};
/// use slipkit_render::{Painter, Rasterizer};
///
/// # let Ok(painter) = Painter::new() else { return };
/// let profile = by_id("TM-T88V").unwrap();
/// let parts = [BandPart::Text {
///     text: "Hi",
///     style: TextStyle::default(),
///     mode: TextMode::Cell,
///     x: 0,
///     y: 0,
///     width: 24,
///     height: 24,
/// }];
/// let band = BandImage::new(24, 24, &parts);
/// let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
/// assert_eq!(bitmap.height(), 24);
/// ```
pub struct Rasterizer<'a> {
    painter: &'a Painter,
}

impl<'a> Rasterizer<'a> {
    /// Wraps a painter as a band rasterizer.
    pub fn new(painter: &'a Painter) -> Self {
        Self { painter }
    }
}

impl TextMeasure for Rasterizer<'_> {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        self.painter.measure_shaped(text, style, profile, fit)
    }
}

impl Rasterize for Rasterizer<'_> {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        let mut bitmap = Bitmap::new(band.width, band.height).ok_or_else(|| {
            RasterError::Render(String::from("the band size is outside the bitmap range"))
        })?;
        let placements = self.shaped_placements(profile, band)?;
        let shifts = row_shifts(&placements);
        for (index, part) in band.parts.iter().enumerate() {
            match part {
                BandPart::Text {
                    text,
                    style,
                    mode,
                    x,
                    y,
                    width,
                    height,
                } => self.draw_text(
                    &mut bitmap,
                    index,
                    text,
                    style,
                    *mode,
                    *x,
                    *y,
                    *width,
                    *height,
                    profile,
                    row_shift(&shifts, *y),
                    placements[index].as_ref(),
                )?,
                BandPart::Image {
                    data,
                    dither,
                    x,
                    y,
                    width,
                    height,
                } => {
                    let size = Size {
                        width: u32::from(*width),
                        height: u32::from(*height),
                    };
                    self.painter
                        .draw_image(&mut bitmap, data, size, *dither, point(*x, *y))
                        .map_err(|error| content(index, error))?;
                }
                BandPart::Qr {
                    data,
                    module,
                    ecc,
                    x,
                    y,
                    ..
                } => {
                    self.painter
                        .draw_qr(&mut bitmap, data, *module, *ecc, point(*x, *y))
                        .map_err(|error| content(index, error))?;
                }
                BandPart::Barcode {
                    kind,
                    data,
                    bar_height,
                    hri,
                    module,
                    x,
                    y,
                    ..
                } => {
                    let spec = BarcodeSpec {
                        kind: *kind,
                        data,
                        height: *bar_height,
                        hri: *hri,
                        module: *module,
                    };
                    self.painter
                        .draw_barcode(&mut bitmap, &spec, profile, point(*x, *y))
                        .map_err(|error| content(index, error))?;
                }
                _ => {
                    return Err(RasterError::Render(String::from(
                        "the band has a part this rasterizer does not draw",
                    )));
                }
            }
        }
        Ok(bitmap)
    }
}

impl Rasterizer<'_> {
    /// The pixel size and ink of each shaped text part, indexed by part.
    ///
    /// A part that is not shaped text has no entry. The pixel size starts at
    /// the cell size and steps down, one dot at a time, until the part's ink
    /// fits above and below the shifted baseline. It never goes below the
    /// height-factor size, so a part that fit at that size keeps it. A part at the
    /// height-factor size that still does not fit draws there and reports the
    /// overflow.
    ///
    /// Each text row settles its own shift as the greatest rise of the chosen
    /// ink above the cell baseline over that row's shaped parts. Selecting a
    /// smaller size can lower the row's rise, so the choice and the shift are
    /// settled together. A shaped part
    /// whose text has a missing glyph contributes default ink, so the pre-pass
    /// never turns a content error into a render error. The draw pass reports
    /// that glyph for the part. Any other failure while measuring ink is a
    /// render error.
    fn shaped_placements<'a>(
        &self,
        profile: &Profile,
        band: &'a BandImage<'_>,
    ) -> Result<Vec<Option<ShapedPlacement<'a>>>, RasterError> {
        let mut placements = Vec::with_capacity(band.parts.len());
        for part in band.parts {
            let BandPart::Text {
                text,
                style,
                mode: TextMode::Shaped,
                y,
                height,
                ..
            } = part
            else {
                placements.push(None);
                continue;
            };
            let original = text;
            let missing = self
                .painter
                .missing_glyphs(original, style, profile)
                .iter()
                .any(|character| !character.is_whitespace());
            let text = normalized_text(self.painter, original, style, profile);
            let cell = profile.cell(style.font);
            let size = self.painter.cell_px(cell);
            let floor = self.painter.height_factor_px(cell).min(size);
            let ink = if missing {
                ShapedInk::default()
            } else {
                self.painter
                    .shaped_ink_at(text.as_ref(), style, profile, size)
                    .map_err(render)?
            };
            placements.push(Some(ShapedPlacement {
                text,
                style: *style,
                y: *y,
                height: *height,
                baseline: self
                    .painter
                    .shaped_baseline_at(size, style, profile, *height),
                floor,
                size,
                ink,
                missing,
            }));
        }
        loop {
            let shifts = row_shifts(&placements);
            let mut changed = false;
            for placement in placements.iter_mut().flatten() {
                if placement.missing || placement.size <= placement.floor {
                    continue;
                }
                let underline = placement.style.underline && !placement.style.invert;
                let baseline = placement
                    .baseline
                    .saturating_add(row_shift(&shifts, placement.y));
                if shaped_fits(placement.ink, baseline, placement.height, underline) {
                    continue;
                }
                placement.size -= 1.0;
                placement.ink = self
                    .painter
                    .shaped_ink_at(
                        placement.text.as_ref(),
                        &placement.style,
                        profile,
                        placement.size,
                    )
                    .map_err(render)?;
                placement.baseline = self.painter.shaped_baseline_at(
                    placement.size,
                    &placement.style,
                    profile,
                    placement.height,
                );
                changed = true;
            }
            if !changed {
                break;
            }
        }
        Ok(placements)
    }

    /// Draws one text part.
    ///
    /// Shaped text always moves down by its row's shift; the shift only moves
    /// its baseline inside the shaped box, and [`ink_overflow`] checks that
    /// box. Cell text moves down by its row's shift when the shifted part
    /// still fits the band. A cell part that would pass the band bottom keeps its own origin,
    /// so the shift never clips it silently.
    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        &self,
        bitmap: &mut Bitmap,
        index: usize,
        text: &str,
        style: &TextStyle,
        mode: TextMode,
        x: u16,
        y: u16,
        width: u16,
        height: u16,
        profile: &Profile,
        band_shift: u16,
        placement: Option<&ShapedPlacement<'_>>,
    ) -> Result<(), RasterError> {
        let original = text;
        let missing = self.painter.missing_glyphs(original, style, profile);
        let text = normalized_text(self.painter, original, style, profile);
        let text = text.as_ref();
        if let Some(character) = missing.iter().find(|character| !character.is_whitespace()) {
            return Err(RasterError::Content {
                part: index,
                reason: format!(
                    "no loaded font has a glyph for '{character}'; register a font \
                     with Painter::with_font_data or add_font_data"
                ),
            });
        }
        match mode {
            TextMode::Cell => {
                let offset = fitted_shift(bitmap.height(), y, height, band_shift);
                self.painter.draw_cell_text(
                    bitmap,
                    text,
                    style,
                    profile,
                    point(x, y.saturating_add(offset)),
                );
            }
            TextMode::Shaped => {
                let Some(placement) = placement else {
                    return Err(RasterError::Render(String::from(
                        "the shaped text part has no measured placement",
                    )));
                };
                let wrapped =
                    self.painter
                        .measure_shaped(text, style, profile, TextFit::Width(width));
                if wrapped.lines.len() != 1 {
                    return Err(RasterError::Content {
                        part: index,
                        reason: format!(
                            "shaped text wraps to {} lines but its part is one line",
                            wrapped.lines.len()
                        ),
                    });
                }
                let measured =
                    self.painter
                        .measure_shaped_text_at(text, style, profile, placement.size);
                if measured.width > u32::from(width) {
                    return Err(RasterError::Content {
                        part: index,
                        reason: format!(
                            "shaped text is {} dots wide but its box is {width} dots",
                            measured.width
                        ),
                    });
                }
                let indent = match style.align {
                    TextAlign::Left => 0,
                    TextAlign::Center => (u32::from(width) - measured.width) / 2,
                    TextAlign::Right => u32::from(width) - measured.width,
                };
                let baseline = placement.baseline.saturating_add(band_shift);
                if let Some(overflow) = ink_overflow(
                    placement.ink,
                    baseline,
                    height,
                    indent,
                    measured.width,
                    width,
                    style.underline && !style.invert,
                ) {
                    let reason = match overflow {
                        Overflow::Above { needed, available } => format!(
                            "shaped text line '{original}' needs {needed} dots above the \
                             baseline but its box has {available}"
                        ),
                        Overflow::Below { needed, available } => format!(
                            "shaped text line '{original}' needs {needed} dots below the \
                             baseline but its box has {available}"
                        ),
                        Overflow::Left { past } => format!(
                            "shaped text line '{original}' needs {past} dots past the left \
                             edge of its box"
                        ),
                        Overflow::Right { past } => format!(
                            "shaped text line '{original}' needs {past} dots past the right \
                             edge of its box"
                        ),
                    };
                    return Err(RasterError::Content {
                        part: index,
                        reason,
                    });
                }
                let at = Point {
                    x: i32::from(x) + i32::try_from(indent).unwrap_or(i32::MAX),
                    y: i32::from(y),
                };
                let clip = Rect {
                    x: i32::from(x),
                    y: i32::from(y),
                    width: u32::from(width),
                    height: u32::from(height),
                };
                let options = TextOptions {
                    clip: Some(clip),
                    line_height: Some(height),
                };
                self.painter.draw_shaped_text_at_baseline(
                    bitmap,
                    text,
                    style,
                    profile,
                    at,
                    options,
                    baseline,
                    placement.size,
                );
            }
            _ => {
                return Err(RasterError::Render(String::from(
                    "the band has a part this rasterizer does not draw",
                )));
            }
        }
        Ok(())
    }
}

/// The pixel size and ink of one shaped text part.
struct ShapedPlacement<'a> {
    /// The text the ink and draw measure.
    text: Cow<'a, str>,
    /// The text style.
    style: TextStyle,
    /// Top of the part box relative to the band.
    y: u16,
    /// The height of the part box in dots.
    height: u16,
    /// The cell baseline inside the box, before the band shift.
    baseline: u16,
    /// The height-factor pixel size, the smallest size this selection uses.
    floor: f32,
    /// The chosen pixel size.
    size: f32,
    /// The ink at the chosen size.
    ink: ShapedInk,
    /// Whether the text has a glyph no loaded face covers.
    missing: bool,
}

/// The dots each text row moves down so its shaped ink fits above the cell baseline.
fn row_shifts(placements: &[Option<ShapedPlacement<'_>>]) -> Vec<(u16, u32)> {
    let mut shifts: Vec<(u16, u32)> = Vec::new();
    for placement in placements.iter().flatten() {
        if placement.missing {
            continue;
        }
        let rise = u32::from(placement.ink.above).saturating_sub(u32::from(placement.baseline));
        match shifts.iter_mut().find(|(y, _)| *y == placement.y) {
            Some((_, shift)) => *shift = (*shift).max(rise),
            None => shifts.push((placement.y, rise)),
        }
    }
    shifts
}

/// The shift of the text row at `y`, or zero when it has no shaped parts.
fn row_shift(shifts: &[(u16, u32)], y: u16) -> u16 {
    shifts
        .iter()
        .find(|(row, _)| *row == y)
        .map_or(0, |(_, shift)| u16::try_from(*shift).unwrap_or(u16::MAX))
}

/// Whether the ink fits the part box on the shifted baseline.
fn shaped_fits(ink: ShapedInk, baseline: u16, height: u16, underline: bool) -> bool {
    if baseline > height {
        return false;
    }
    let below = height - baseline;
    let needed = if underline {
        ink.below.max(3)
    } else {
        ink.below
    };
    ink.above <= baseline && needed <= below
}

/// A point from band coordinates.
fn point(x: u16, y: u16) -> Point {
    Point {
        x: i32::from(x),
        y: i32::from(y),
    }
}

/// The band shift that keeps a part inside the band, or zero.
///
/// A part whose shifted bottom passes the band height keeps its own origin, so
/// shifting it never clips it silently.
fn fitted_shift(band_height: u16, y: u16, height: u16, shift: u16) -> u16 {
    let bottom = u32::from(y) + u32::from(shift) + u32::from(height);
    if bottom <= u32::from(band_height) {
        shift
    } else {
        0
    }
}

/// One side of a shaped line's box that its ink crosses.
#[derive(Debug, PartialEq, Eq)]
enum Overflow {
    /// Ink above the baseline.
    Above {
        /// The dots of ink above the baseline.
        needed: u16,
        /// The dots above the baseline in the box.
        available: u16,
    },
    /// Ink below the baseline.
    Below {
        /// The dots of ink below the baseline, including the underline row.
        needed: u16,
        /// The dots below the baseline in the box.
        available: u16,
    },
    /// Ink past the left edge of the box.
    Left {
        /// The dots of ink past the left edge.
        past: u16,
    },
    /// Ink past the right edge of the box.
    Right {
        /// The dots of ink past the right edge.
        past: u16,
    },
}

/// The first side of a shaped line's box that its ink crosses.
///
/// The check is asymmetric on every side: the ink above the baseline is
/// compared with the baseline, the ink below with the rest of the box, the ink
/// left of the origin with the shift, and the ink past the advance with the
/// room right of the line. An underline is drawn two dots below the baseline,
/// so it needs three dots of room below when `underline` is set. Inverted text
/// has no underline row.
fn ink_overflow(
    ink: ShapedInk,
    baseline: u16,
    height: u16,
    shift: u32,
    advance: u32,
    width: u16,
    underline: bool,
) -> Option<Overflow> {
    if ink.above > baseline {
        return Some(Overflow::Above {
            needed: ink.above,
            available: baseline,
        });
    }
    let below = height.saturating_sub(baseline);
    let needed = if underline {
        ink.below.max(3)
    } else {
        ink.below
    };
    if needed > below {
        return Some(Overflow::Below {
            needed,
            available: below,
        });
    }
    if u32::from(ink.left) > shift {
        return Some(Overflow::Left {
            past: u16::try_from(u32::from(ink.left) - shift).unwrap_or(u16::MAX),
        });
    }
    let end = shift
        .saturating_add(advance)
        .saturating_add(u32::from(ink.right));
    if end > u32::from(width) {
        return Some(Overflow::Right {
            past: u16::try_from(end - u32::from(width)).unwrap_or(u16::MAX),
        });
    }
    None
}

/// Maps a drawing error to a content error for one part.
fn content(part: usize, error: Error) -> RasterError {
    match error {
        Error::Image(reason) | Error::Symbol(reason) => RasterError::Content { part, reason },
        other => RasterError::Render(other.to_string()),
    }
}

/// Maps a failure while measuring ink to a render error.
fn render(error: Error) -> RasterError {
    match error {
        Error::Font(reason) => RasterError::Render(reason),
        other => RasterError::Render(other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::{Overflow, ShapedInk, content, ink_overflow, render};
    use crate::Error;
    use crate::Painter;
    use slipkit_core::raster::RasterError;

    #[test]
    fn ink_overflow_checks_each_side_alone() {
        let (baseline, height, shift, advance, width) = (10, 20, 5, 40, 60);
        let over = |ink| ink_overflow(ink, baseline, height, shift, advance, width, false);

        assert_eq!(
            over(ShapedInk {
                above: 11,
                ..ShapedInk::default()
            }),
            Some(Overflow::Above {
                needed: 11,
                available: 10,
            })
        );
        assert_eq!(
            over(ShapedInk {
                below: 11,
                ..ShapedInk::default()
            }),
            Some(Overflow::Below {
                needed: 11,
                available: 10,
            })
        );
        assert_eq!(
            over(ShapedInk {
                left: 6,
                ..ShapedInk::default()
            }),
            Some(Overflow::Left { past: 1 })
        );
        // The line ends at column 5 + 40 + 16 = 61, one past the 60-dot box.
        assert_eq!(
            over(ShapedInk {
                right: 16,
                ..ShapedInk::default()
            }),
            Some(Overflow::Right { past: 1 })
        );
        assert_eq!(
            over(ShapedInk {
                above: 10,
                below: 10,
                left: 5,
                right: 15,
            }),
            None,
            "ink exactly at every edge fits"
        );
        assert_eq!(over(ShapedInk::default()), None);

        // The underline needs rows two and three below the baseline.
        let underlined = |ink| ink_overflow(ink, 18, 20, shift, advance, width, true);
        assert_eq!(
            underlined(ShapedInk {
                below: 1,
                ..ShapedInk::default()
            }),
            Some(Overflow::Below {
                needed: 3,
                available: 2,
            })
        );
        assert_eq!(
            over(ShapedInk {
                below: 1,
                ..ShapedInk::default()
            }),
            None
        );
        assert_eq!(
            ink_overflow(
                ShapedInk {
                    below: 1,
                    ..ShapedInk::default()
                },
                17,
                20,
                shift,
                advance,
                width,
                true,
            ),
            None,
            "three dots of room hold the underline"
        );
    }

    #[test]
    fn only_image_and_symbol_errors_blame_a_part() {
        for (error, reason) in [
            (Error::Image(String::from("bad png")), "bad png"),
            (Error::Symbol(String::from("no module")), "no module"),
        ] {
            match content(3, error) {
                RasterError::Content { part, reason: got } => {
                    assert_eq!(part, 3);
                    assert_eq!(got, reason);
                }
                other => panic!("expected a content error on part 3, got {other:?}"),
            }
        }
        // The painter's draws return only image and symbol errors, so no part
        // blames a render error through `draw`. The mapping must still keep
        // such an error a render error.
        match content(1, Error::Font(String::from("no face"))) {
            RasterError::Render(reason) => assert_eq!(reason, "font: no face"),
            other => panic!("expected a render error, got {other:?}"),
        }
        match render(Error::Font(String::from("no face"))) {
            RasterError::Render(reason) => assert_eq!(reason, "no face"),
            other => panic!("expected a render error, got {other:?}"),
        }
        match render(Error::PageTooLarge) {
            RasterError::Render(reason) => {
                assert_eq!(reason, "the page is taller than 65535 dots");
            }
            other => panic!("expected a render error, got {other:?}"),
        }
    }
    #[test]
    fn a_missing_space_takes_one_cell_per_display_column() {
        assert_eq!(
            Painter::substitute_missing_spaces("A\u{3000}B", &['\u{3000}']),
            "A  B"
        );
        assert_eq!(
            Painter::substitute_missing_spaces("A\u{1680}B", &['\u{1680}']),
            "A B"
        );
        assert_eq!(Painter::substitute_missing_spaces("AB", &[]), "AB");
    }
}

#[cfg(all(test, feature = "bundled-font"))]
mod placement_tests {
    use slipkit_core::layout::TextStyle;
    use slipkit_core::profile::by_id;
    use slipkit_core::raster::{BandImage, BandPart, Rasterize, TextMode};

    use std::borrow::Cow;

    use super::{ShapedInk, ShapedPlacement, row_shift, row_shifts, shaped_fits};
    use crate::{Painter, Rasterizer};

    /// The chosen placements for a single shaped part.
    fn place(text: &str, height: u16) -> (f32, ShapedInk, u16) {
        let painter = Painter::new().unwrap();
        let profile = by_id("TM-T88V").unwrap();
        let style = TextStyle::default();
        let width =
            u16::try_from(painter.measure_shaped_text(text, &style, &profile).width).unwrap() + 8;
        let parts = [BandPart::Text {
            text,
            style,
            mode: TextMode::Shaped,
            x: 0,
            y: 0,
            width,
            height,
        }];
        let band = BandImage::new(width.next_multiple_of(8), height, &parts);
        let rasterizer = Rasterizer::new(&painter);
        let placements = rasterizer.shaped_placements(&profile, &band).unwrap();
        let placement = placements[0].as_ref().unwrap();
        let shifts = row_shifts(&placements);
        (placement.size, placement.ink, row_shift(&shifts, 0))
    }

    #[test]
    fn a_tall_shaped_part_steps_down_to_the_largest_size_that_fits() {
        let (size, ink, shift) = place("A\u{30A}\u{301}", 23);
        assert_eq!(size, 19.0, "the 23-dot box holds the ink at 19 px");
        let baseline = 20u16.saturating_add(shift);
        assert!(
            ink.above <= baseline && ink.below <= 23 - baseline,
            "the chosen ink fits the box on the shifted baseline"
        );
    }

    #[test]
    fn a_below_heavy_part_steps_to_the_size_whose_baseline_fits() {
        let painter =
            Painter::with_font_data(include_bytes!("../testdata/noto-sans-thai.ttf").to_vec())
                .unwrap();
        let profile = by_id("TM-T88V").unwrap();
        let style = TextStyle::default();
        // "ฎุ" has a deep below mark. At 20 px its 9 dots of descent need 10
        // rows below the 20-dot baseline. A 27-dot box has 7. At 19 px the
        // baseline is 19, so 8 dots of descent fit the remaining 8 rows.
        let text = "ฎุ";
        let width =
            u16::try_from(painter.measure_shaped_text(text, &style, &profile).width).unwrap() + 8;
        let parts = [BandPart::Text {
            text,
            style,
            mode: TextMode::Shaped,
            x: 0,
            y: 0,
            width,
            height: 27,
        }];
        let band = BandImage::new(width.next_multiple_of(8), 27, &parts);
        let rasterizer = Rasterizer::new(&painter);
        let placements = rasterizer.shaped_placements(&profile, &band).unwrap();
        let placement = placements[0].as_ref().unwrap();
        assert_eq!(placement.size, 19.0, "the box needs the 19 px baseline");
        assert_eq!(
            placement.baseline, 19,
            "the baseline follows the chosen size"
        );
        assert!(
            placement.ink.below <= 27 - placement.baseline,
            "the descent fits below the chosen baseline"
        );
        rasterizer
            .draw(&profile, &band)
            .expect("the stepped part prints");
    }

    #[test]
    fn a_shaped_part_keeps_the_cell_size_when_its_ink_fits() {
        let (size, _, _) = place("A", 30);
        assert_eq!(size, 20.0, "a fitting part keeps the cell pixel size");
    }

    #[test]
    fn the_row_shift_uses_the_rise_above_the_baseline() {
        let placement = ShapedPlacement {
            text: Cow::Borrowed(""),
            style: TextStyle::default(),
            y: 0,
            height: 30,
            baseline: 20,
            floor: 18.0,
            size: 20.0,
            ink: ShapedInk {
                above: 21,
                below: 1,
                ..ShapedInk::default()
            },
            missing: false,
        };
        let shifts = row_shifts(&[Some(placement)]);
        assert_eq!(
            row_shift(&shifts, 0),
            1,
            "the shift is the ink above the baseline, not the ink below it"
        );
    }

    #[test]
    fn the_shaped_box_check_holds_at_its_edges() {
        let ink = |above, below| ShapedInk {
            above,
            below,
            ..ShapedInk::default()
        };
        assert!(shaped_fits(ink(10, 10), 10, 20, false));
        assert!(!shaped_fits(ink(11, 10), 10, 20, false));
        assert!(!shaped_fits(ink(10, 11), 10, 20, false));
        assert!(
            shaped_fits(ink(10, 1), 17, 20, true),
            "three rows below hold the underline"
        );
        assert!(
            !shaped_fits(ink(10, 1), 18, 20, true),
            "the underline row needs three dots"
        );
        assert!(
            !shaped_fits(ink(0, 0), 21, 20, false),
            "a baseline past the box is not a fit"
        );
    }

    #[test]
    fn a_shaped_part_stops_at_the_height_factor_size() {
        let (size, _, _) = place("A", 3);
        assert_eq!(size, 18.0, "the search never goes below 18 px on this cell");
    }
}
