//! Image drawing tests.
#![cfg(feature = "bundled-font")]

mod common;

use std::io::Cursor;

use image::{DynamicImage, GrayImage, ImageFormat, Luma, RgbImage};
use slipkit_core::model::Dither;
use slipkit_core::protocol::Bitmap;
use slipkit_render::{Error, Painter, Point, Size};

use crate::common::art;

fn painter() -> Painter {
    Painter::new().unwrap()
}

/// A vertical gray ramp from 0 at the top to 255 at the bottom.
fn gradient(width: u32, height: u32) -> GrayImage {
    GrayImage::from_fn(width, height, |_x, y| {
        let value = if height > 1 {
            y * 255 / (height - 1)
        } else {
            0
        };
        Luma([value as u8])
    })
}

/// A gray ramp that rises with the square of the position along the chosen
/// axis, from 40 at the leading edge to 216 at the trailing edge.
///
/// The ramp is quadratic, not linear, because cubic interpolation reproduces a
/// linear ramp exactly: Triangle and CatmullRom resample a linear ramp to the
/// same pixels, so their dither patterns would not differ. It spans 40 to 216,
/// the range the levels clip stretches across the full scale, so the curvature
/// survives the clip instead of being spent on values that map to black or
/// white.
fn quadratic_gradient(width: u32, height: u32, vertical: bool) -> GrayImage {
    let span = if vertical {
        height.saturating_sub(1)
    } else {
        width.saturating_sub(1)
    };
    GrayImage::from_fn(width, height, |x, y| {
        let position = if vertical { y } else { x };
        let value = if span > 0 {
            40 + position * position * 176 / (span * span)
        } else {
            0
        };
        Luma([value as u8])
    })
}

fn png_bytes(image: &GrayImage) -> Vec<u8> {
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

fn jpeg_bytes(image: &RgbImage) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 80);
    encoder.encode_image(image).unwrap();
    out
}

/// The number of black dots in a bitmap.
fn ink(bitmap: &Bitmap) -> usize {
    (0..bitmap.height())
        .flat_map(|y| (0..bitmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| bitmap.get(x, y))
        .count()
}

#[test]
fn png_and_jpeg_decode_into_the_given_size() {
    let painter = painter();
    let size = Size {
        width: 64,
        height: 64,
    };

    let gray = gradient(48, 40);
    let mut bitmap = Bitmap::new(64, 64).unwrap();
    let drawn = painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gray),
            size,
            Dither::Threshold,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    assert_eq!(drawn, size);
    assert!(ink(&bitmap) > 0);

    let rgb = DynamicImage::ImageLuma8(gray).to_rgb8();
    let mut bitmap = Bitmap::new(64, 64).unwrap();
    let drawn = painter
        .draw_image(
            &mut bitmap,
            &jpeg_bytes(&rgb),
            size,
            Dither::Threshold,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    assert_eq!(drawn, size);
    assert!(ink(&bitmap) > 0);
}

#[test]
fn threshold_gradient_snapshot() {
    let painter = painter();
    let size = Size {
        width: 32,
        height: 32,
    };
    let mut bitmap = Bitmap::new(32, 32).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gradient(32, 32)),
            size,
            Dither::Threshold,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    insta::assert_snapshot!("threshold_gradient", art(&bitmap));
}

#[test]
fn floyd_steinberg_gradient_snapshot() {
    let painter = painter();
    let size = Size {
        width: 32,
        height: 32,
    };
    let mut bitmap = Bitmap::new(32, 32).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gradient(32, 32)),
            size,
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    insta::assert_snapshot!("floyd_steinberg_gradient", art(&bitmap));
}

#[test]
fn atkinson_gradient_snapshot() {
    let painter = painter();
    let size = Size {
        width: 32,
        height: 32,
    };
    let mut bitmap = Bitmap::new(32, 32).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gradient(32, 32)),
            size,
            Dither::Atkinson,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    insta::assert_snapshot!("atkinson_gradient", art(&bitmap));
}

/// Draws a uniform image of the given luma and returns the number of black
/// dots.
fn uniform_ink(value: u8, dither: Dither) -> usize {
    let painter = painter();
    let size = Size {
        width: 2,
        height: 2,
    };
    let gray = GrayImage::from_pixel(2, 2, Luma([value]));
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gray),
            size,
            dither,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    ink(&bitmap)
}

#[test]
fn a_near_black_image_prints_solid() {
    assert_eq!(uniform_ink(20, Dither::FloydSteinberg), 4);
}

#[test]
fn a_near_white_image_prints_nothing() {
    assert_eq!(uniform_ink(230, Dither::FloydSteinberg), 0);
}

#[test]
fn a_mid_gray_crosses_the_threshold_after_levels() {
    assert_eq!(uniform_ink(128, Dither::Threshold), 4);
}

#[test]
fn transparency_composites_on_white() {
    let painter = painter();
    let rgba = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 0]));
    let mut png = Vec::new();
    DynamicImage::ImageRgba8(rgba)
        .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
        .unwrap();
    let mut bitmap = Bitmap::new(16, 16).unwrap();
    let drawn = painter
        .draw_image(
            &mut bitmap,
            &png,
            Size {
                width: 8,
                height: 8,
            },
            Dither::Threshold,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    assert_eq!(drawn.width, 8);
    assert_eq!(ink(&bitmap), 0);
}

#[test]
fn bad_bytes_are_an_image_error() {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    let result = painter.draw_image(
        &mut bitmap,
        b"nope",
        Size {
            width: 8,
            height: 8,
        },
        Dither::Threshold,
        Point { x: 0, y: 0 },
    );
    assert!(matches!(result, Err(Error::Image(_))));
}

#[test]
fn zero_size_draws_nothing() {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    let drawn = painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&gradient(8, 8)),
            Size::default(),
            Dither::Threshold,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    assert_eq!(drawn, Size::default());
    assert_eq!(ink(&bitmap), 0);
}

#[test]
fn oversized_images_are_rejected() {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    let result = painter.draw_image(
        &mut bitmap,
        &png_bytes(&gradient(9000, 16)),
        Size {
            width: 8,
            height: 8,
        },
        Dither::Threshold,
        Point { x: 0, y: 0 },
    );
    assert!(matches!(result, Err(Error::Image(_))));

    let mut bitmap = Bitmap::new(8, 8).unwrap();
    let result = painter.draw_image(
        &mut bitmap,
        &png_bytes(&gradient(8, 8)),
        Size {
            width: 9000,
            height: 16,
        },
        Dither::Threshold,
        Point { x: 0, y: 0 },
    );
    assert!(matches!(result, Err(Error::Image(_))));
}

#[test]
fn an_oversized_resize_is_an_image_error() {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    let result = painter.draw_image(
        &mut bitmap,
        &png_bytes(&gradient(5000, 16)),
        Size {
            width: 5000,
            height: 5000,
        },
        Dither::Threshold,
        Point { x: 0, y: 0 },
    );
    assert!(matches!(result, Err(Error::Image(_))));
}

/// Dithers a picture through the painter at its own size and returns its dots
/// as text, so no resize filter is applied.
fn dither_art(image: &GrayImage) -> String {
    let painter = painter();
    let mut bitmap = Bitmap::new(image.width() as u16, image.height() as u16).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(image),
            Size {
                width: image.width(),
                height: image.height(),
            },
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    art(&bitmap)
}

/// Draws an 8x8 horizontal gradient enlarged to 16x8 and returns its dots as
/// text.
fn enlarged_dots() -> String {
    let painter = painter();
    let mut bitmap = Bitmap::new(16, 8).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&quadratic_gradient(8, 8, false)),
            Size {
                width: 16,
                height: 8,
            },
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    art(&bitmap)
}

#[test]
fn upscaling_uses_catmull_rom() {
    let source = quadratic_gradient(8, 8, false);
    let catmull = image::imageops::resize(&source, 16, 8, image::imageops::FilterType::CatmullRom);
    let triangle = image::imageops::resize(&source, 16, 8, image::imageops::FilterType::Triangle);
    let catmull_art = dither_art(&catmull);
    let triangle_art = dither_art(&triangle);
    assert_ne!(
        catmull_art, triangle_art,
        "the two reference filters must differ"
    );
    assert_eq!(enlarged_dots(), catmull_art);
}

/// Draws a 16x8 horizontal gradient shrunk to 8x8 and returns its dots as
/// text.
fn shrunk_dots() -> String {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 8).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&quadratic_gradient(16, 8, false)),
            Size {
                width: 8,
                height: 8,
            },
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    art(&bitmap)
}

#[test]
fn shrinking_keeps_triangle() {
    let source = quadratic_gradient(16, 8, false);
    let triangle = image::imageops::resize(&source, 8, 8, image::imageops::FilterType::Triangle);
    let catmull = image::imageops::resize(&source, 8, 8, image::imageops::FilterType::CatmullRom);
    assert_ne!(
        dither_art(&triangle),
        dither_art(&catmull),
        "the two reference filters must differ"
    );
    assert_eq!(shrunk_dots(), dither_art(&triangle));
}

/// Draws an 8x8 vertical quadratic ramp enlarged to 8x16 and returns its dots
/// as text.
fn enlarged_height_dots() -> String {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 16).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&quadratic_gradient(8, 8, true)),
            Size {
                width: 8,
                height: 16,
            },
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    art(&bitmap)
}

#[test]
fn upscaling_height_uses_catmull_rom() {
    let source = quadratic_gradient(8, 8, true);
    let catmull = image::imageops::resize(&source, 8, 16, image::imageops::FilterType::CatmullRom);
    let triangle = image::imageops::resize(&source, 8, 16, image::imageops::FilterType::Triangle);
    let catmull_art = dither_art(&catmull);
    let triangle_art = dither_art(&triangle);
    assert_ne!(
        catmull_art, triangle_art,
        "the two reference filters must differ"
    );
    assert_eq!(enlarged_height_dots(), catmull_art);
}

/// Draws an 8x8 vertical quadratic ramp shrunk to 8x4 and returns its dots as
/// text.
fn shrunk_height_dots() -> String {
    let painter = painter();
    let mut bitmap = Bitmap::new(8, 4).unwrap();
    painter
        .draw_image(
            &mut bitmap,
            &png_bytes(&quadratic_gradient(8, 8, true)),
            Size {
                width: 8,
                height: 4,
            },
            Dither::FloydSteinberg,
            Point { x: 0, y: 0 },
        )
        .unwrap();
    art(&bitmap)
}

#[test]
fn shrinking_with_equal_width_keeps_triangle() {
    let source = quadratic_gradient(8, 8, true);
    let triangle = image::imageops::resize(&source, 8, 4, image::imageops::FilterType::Triangle);
    let catmull = image::imageops::resize(&source, 8, 4, image::imageops::FilterType::CatmullRom);
    assert_ne!(
        dither_art(&triangle),
        dither_art(&catmull),
        "the two reference filters must differ"
    );
    assert_eq!(shrunk_height_dots(), dither_art(&triangle));
}
