//! Image decoding and dithering.

use std::io::Cursor;

use image::imageops::FilterType;
use image::{DynamicImage, GrayImage, ImageReader, Limits, Luma};
use slipkit_core::model::Dither;
use slipkit_core::protocol::Bitmap;

use crate::Error;
use crate::geometry::{Point, Size};

use super::{Bounds, Painter, plot};

/// The largest width or height a source or target image may have, in dots.
const MAX_SIDE: u32 = 8192;

/// The most memory the decoder may allocate, in bytes.
const MAX_ALLOC: u64 = 64 << 20;

/// The most source-by-target dots a resize may work on.
const MAX_RESIZE_DOTS: u64 = 4_000_000;

/// The luma cut-off of the threshold dither, from 0 to 255.
const THRESHOLD: i32 = 128;

/// The luma at and below which the levels clip prints black.
const LOW: i32 = 40;

/// The luma at and above which the levels clip prints white.
const HIGH: i32 = 216;

impl Painter {
    /// Draws a PNG or JPEG image, dithered to black and white.
    ///
    /// The image is resized to `size` with Catmull-Rom interpolation when
    /// either side grows and a triangle filter otherwise. Transparent pixels
    /// print as white paper. Luma at or below 40 prints black, luma at or above
    /// 216 prints white, and the range between is stretched across the full
    /// scale before dithering. Dots outside `target` are clipped, so a negative
    /// `at` draws the visible part. The returned size is the requested `size`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Image`] when the bytes are not a PNG or JPEG, when the
    /// image or `size` is wider or taller than 8192 dots, when decoding needs
    /// more than 64 MiB, or when resizing would need more than 4 million
    /// source-by-target dots (64 MiB of work memory).
    ///
    /// # Examples
    ///
    /// ```
    /// use slipkit_core::model::Dither;
    /// use slipkit_core::protocol::Bitmap;
    /// use slipkit_render::{Painter, Point, Size};
    ///
    /// let mut png = Vec::new();
    /// {
    ///     let mut encoder = png::Encoder::new(&mut png, 2, 2);
    ///     encoder.set_color(png::ColorType::Grayscale);
    ///     encoder.set_depth(png::BitDepth::Eight);
    ///     let mut writer = encoder.write_header().unwrap();
    ///     writer.write_image_data(&[0, 64, 192, 255]).unwrap();
    /// }
    ///
    /// # let Ok(painter) = Painter::new() else { return };
    /// let mut bitmap = Bitmap::new(16, 16).unwrap();
    /// let size = painter
    ///     .draw_image(
    ///         &mut bitmap,
    ///         &png,
    ///         Size { width: 2, height: 2 },
    ///         Dither::Threshold,
    ///         Point { x: 0, y: 0 },
    ///     )
    ///     .unwrap();
    /// assert_eq!(size, Size { width: 2, height: 2 });
    /// assert!(bitmap.get(0, 0));
    /// assert!(bitmap.get(1, 0));
    /// assert!(!bitmap.get(0, 1));
    /// ```
    pub fn draw_image(
        &self,
        target: &mut Bitmap,
        data: &[u8],
        size: Size,
        dither: Dither,
        at: Point,
    ) -> Result<Size, Error> {
        if size.width == 0 || size.height == 0 {
            return Ok(Size::default());
        }
        if size.width > MAX_SIDE || size.height > MAX_SIDE {
            return Err(Error::Image(format!(
                "image size must be at most {MAX_SIDE} dots per side"
            )));
        }
        let gray = decode(data)?;
        if u64::from(gray.width()) * u64::from(size.height) > MAX_RESIZE_DOTS {
            return Err(Error::Image(String::from("image is too large to resize")));
        }
        let gray = if gray.width() == size.width && gray.height() == size.height {
            gray
        } else {
            let filter = if size.width > gray.width() || size.height > gray.height() {
                FilterType::CatmullRom
            } else {
                FilterType::Triangle
            };
            image::imageops::resize(&gray, size.width, size.height, filter)
        };
        let gray = levels(&gray);
        let bounds = Bounds::of_bitmap(target);
        match dither {
            Dither::Threshold => threshold(target, bounds, at, &gray),
            Dither::Atkinson => atkinson(target, bounds, at, &gray),
            _ => floyd_steinberg(target, bounds, at, &gray),
        }
        Ok(size)
    }
}

/// Decodes image bytes into 8-bit luma, composited on white.
fn decode(data: &[u8]) -> Result<GrayImage, Error> {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_ALLOC);
    let mut reader = ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|error| Error::Image(error.to_string()))?;
    reader.limits(limits);
    let image = reader
        .decode()
        .map_err(|error| Error::Image(error.to_string()))?;
    Ok(luma_on_white(image))
}

/// Converts an image to luma, compositing every pixel on white.
fn luma_on_white(image: DynamicImage) -> GrayImage {
    let luma = image.into_luma_alpha8();
    GrayImage::from_fn(luma.width(), luma.height(), |x, y| {
        let [value, alpha] = luma.get_pixel(x, y).0;
        let alpha = u32::from(alpha);
        let mix = (u32::from(value) * alpha + 255 * (255 - alpha)) / 255;
        Luma([mix as u8])
    })
}

/// Stretches luma so the dither works on the full contrast range.
///
/// Luma at or below `LOW` becomes 0, luma at or above `HIGH` becomes 255,
/// and the range between maps linearly across the full 0 to 255 scale.
fn levels(gray: &GrayImage) -> GrayImage {
    let range = HIGH - LOW;
    GrayImage::from_fn(gray.width(), gray.height(), |x, y| {
        let value = i32::from(gray.get_pixel(x, y).0[0]);
        let mapped = ((value - LOW) * 255 / range).clamp(0, 255);
        Luma([mapped as u8])
    })
}

/// Draws dots that are below the luma threshold.
fn threshold(target: &mut Bitmap, bounds: Bounds, at: Point, gray: &GrayImage) {
    let (origin_x, origin_y) = (i64::from(at.x), i64::from(at.y));
    for (x, y, pixel) in gray.enumerate_pixels() {
        if i32::from(pixel.0[0]) < THRESHOLD {
            let x = origin_x + i64::from(x);
            let y = origin_y + i64::from(y);
            plot(target, bounds, x, y, true);
        }
    }
}

/// Draws dots with Floyd-Steinberg error diffusion.
///
/// Each rounding error goes 7/16 to the right, 3/16 down-left, 5/16 down and
/// 1/16 down-right.
fn floyd_steinberg(target: &mut Bitmap, bounds: Bounds, at: Point, gray: &GrayImage) {
    let width = gray.width() as usize;
    let (origin_x, origin_y) = (i64::from(at.x), i64::from(at.y));
    let mut current = vec![0i32; width];
    let mut next = vec![0i32; width];
    for y in 0..gray.height() {
        for x in 0..width {
            let value = (i32::from(gray.get_pixel(x as u32, y).0[0]) + current[x]).clamp(0, 255);
            let black = value < THRESHOLD;
            let error = value - if black { 0 } else { 255 };
            if let Some(slot) = current.get_mut(x + 1) {
                *slot += error * 7 / 16;
            }
            if x > 0 {
                next[x - 1] += error * 3 / 16;
            }
            next[x] += error * 5 / 16;
            if let Some(slot) = next.get_mut(x + 1) {
                *slot += error / 16;
            }
            if black {
                plot(
                    target,
                    bounds,
                    origin_x + x as i64,
                    origin_y + i64::from(y),
                    true,
                );
            }
        }
        std::mem::swap(&mut current, &mut next);
        next.fill(0);
    }
}

/// Draws dots with Atkinson error diffusion.
///
/// Each rounding error goes 1/8 to the two pixels right, the pixel below-left,
/// the two pixels below and the pixel below-right. The remaining two eighths
/// are discarded, which keeps contrast in light areas.
fn atkinson(target: &mut Bitmap, bounds: Bounds, at: Point, gray: &GrayImage) {
    let width = gray.width() as usize;
    let (origin_x, origin_y) = (i64::from(at.x), i64::from(at.y));
    let mut current = vec![0i32; width];
    let mut next = vec![0i32; width];
    let mut after = vec![0i32; width];
    for y in 0..gray.height() {
        for x in 0..width {
            let value = (i32::from(gray.get_pixel(x as u32, y).0[0]) + current[x]).clamp(0, 255);
            let black = value < THRESHOLD;
            let error = value - if black { 0 } else { 255 };
            let share = error / 8;
            if let Some(slot) = current.get_mut(x + 1) {
                *slot += share;
            }
            if let Some(slot) = current.get_mut(x + 2) {
                *slot += share;
            }
            if x > 0 {
                next[x - 1] += share;
            }
            next[x] += share;
            if let Some(slot) = next.get_mut(x + 1) {
                *slot += share;
            }
            after[x] += share;
            if black {
                plot(
                    target,
                    bounds,
                    origin_x + x as i64,
                    origin_y + i64::from(y),
                    true,
                );
            }
        }
        std::mem::swap(&mut current, &mut next);
        std::mem::swap(&mut next, &mut after);
        after.fill(0);
    }
}

#[cfg(test)]
mod tests {
    use image::{GrayImage, Luma};

    /// The luma the levels clip maps to the given dot value.
    fn mapped(value: u8) -> u8 {
        super::levels(&GrayImage::from_pixel(1, 1, Luma([value])))
            .get_pixel(0, 0)
            .0[0]
    }

    #[test]
    fn the_levels_mapping_is_pinned() {
        assert_eq!(mapped(40), 0);
        assert_eq!(mapped(216), 255);
        assert_eq!(mapped(128), 127);
        assert_eq!(mapped(129), 128);
    }
}
