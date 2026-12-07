//! Band rasterizer tests.
#![cfg(feature = "bundled-font")]

mod common;

use std::cell::Cell;
use std::io::Cursor;

use image::{GrayImage, ImageFormat, Luma};
use rxing::BarcodeFormat;
use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle, layout_with};
use slipkit_core::model::{
    BarcodeKind, Container, Dither, Ecc, Font, Hri, Length, Text, TextAlign,
};
use slipkit_core::profile::{Profile, by_id};
use slipkit_core::protocol::{Bitmap, Op, escpos};
use slipkit_core::raster::{BandImage, BandPart, RasterError, Rasterize, TextMode};
use slipkit_core::{Document, Node, Options, RenderMode, to_ops_with};
use slipkit_render::{
    BarcodeSpec, Painter, Point, Rasterizer, Rect, Size, TextOptions, render_with,
};

use crate::common::scan_bitmap;

const IN_WORD: &str = "في";
const CJK: &str = "漢字あいうえおアイウエオ";
const QR_DATA: &str = "https://example.com/r/1";
const BARCODE_DATA: &str = "A";

fn profile() -> Profile {
    by_id("TM-T88V").unwrap()
}

fn painter() -> Painter {
    Painter::new().unwrap()
}

fn naskh_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/noto-naskh-arabic-subset.ttf"
    ))
    .expect("the Naskh fixture exists")
}

fn cjk_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/mplus1code-cjk-subset.otf"
    ))
    .expect("the CJK fixture exists")
}

fn thai_data() -> Vec<u8> {
    std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/testdata/noto-sans-thai.ttf"
    ))
    .expect("the Thai fixture exists")
}

/// A painter with the checked-in Naskh subset as an Arabic fallback.
fn naskh() -> Painter {
    Painter::with_font_data(naskh_data()).unwrap()
}

/// A painter with the checked-in CJK subset as a Han and kana fallback.
fn cjk() -> Painter {
    Painter::with_font_data(cjk_data()).unwrap()
}

/// A painter with both fixtures loaded, so Arabic shapes and CJK draws.
fn both() -> Painter {
    let mut painter = naskh();
    painter.add_font_data(cjk_data()).unwrap();
    painter
}

fn style() -> TextStyle {
    TextStyle::default()
}

fn shaped_style(align: TextAlign) -> TextStyle {
    TextStyle {
        align,
        overflow: None,
        ..TextStyle::default()
    }
}

/// The number of black dots in a bitmap.
fn ink(bitmap: &Bitmap) -> usize {
    (0..bitmap.height())
        .flat_map(|y| (0..bitmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| bitmap.get(x, y))
        .count()
}

/// The number of black dots inside a rectangle.
fn rect_ink(bitmap: &Bitmap, x: u16, y: u16, width: u16, height: u16) -> usize {
    (y..y + height)
        .flat_map(|row| (x..x + width).map(move |column| (column, row)))
        .filter(|&(column, row)| bitmap.get(column, row))
        .count()
}

/// Rounds a dot width up to a whole byte, the bitmap row width.
fn bytes(width: u16) -> u16 {
    width.div_ceil(8) * 8
}

/// The dots of a rectangle, as a bitmap padded to whole bytes.
fn crop(bitmap: &Bitmap, x: u16, y: u16, width: u16, height: u16) -> Bitmap {
    let mut out = Bitmap::new(bytes(width), height).expect("the crop size is drawable");
    for row in 0..height {
        for column in 0..width {
            if bitmap.get(x + column, y + row) {
                out.set(column, row, true);
            }
        }
    }
    out
}

/// The first column that holds ink, or `None` when the bitmap is blank.
fn first_ink_column(bitmap: &Bitmap) -> Option<u16> {
    (0..bitmap.width()).find(|&x| (0..bitmap.height()).any(|y| bitmap.get(x, y)))
}

/// The first row that holds ink in a column range, or `None`.
fn first_ink_row(bitmap: &Bitmap, x: u16, width: u16) -> Option<u16> {
    (0..bitmap.height()).find(|&y| (x..x + width).any(|column| bitmap.get(column, y)))
}

/// Asserts that two bitmaps agree over a rectangle.
fn assert_rect_equal(actual: &Bitmap, expected: &Bitmap, x: u16, y: u16, width: u16, height: u16) {
    for row in 0..height {
        for column in 0..width {
            assert_eq!(
                actual.get(x + column, y + row),
                expected.get(x + column, y + row),
                "dot ({}, {})",
                x + column,
                y + row
            );
        }
    }
}

fn measure(painter: &Painter, text: &str, style: &TextStyle) -> MeasuredText {
    painter.measure_shaped(text, style, &profile(), TextFit::MaxContent)
}

/// A shaped text part whose box holds the measured width.
fn shaped_part<'a>(
    text: &'a str,
    style: TextStyle,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> BandPart<'a> {
    BandPart::Text {
        text,
        style,
        mode: TextMode::Shaped,
        x,
        y,
        width,
        height,
    }
}

/// A cell text part.
fn cell_part<'a>(
    text: &'a str,
    style: TextStyle,
    x: u16,
    y: u16,
    width: u16,
    height: u16,
) -> BandPart<'a> {
    BandPart::Text {
        text,
        style,
        mode: TextMode::Cell,
        x,
        y,
        width,
        height,
    }
}

#[test]
fn a_cell_part_equals_a_direct_draw_at_its_origin() {
    let painter = painter();
    let profile = profile();
    let parts = [cell_part("AB", style(), 9, 7, 24, 24)];
    let band = BandImage::new(48, 40, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(48, 40).unwrap();
    painter.draw_cell_text(&mut direct, "AB", &style(), &profile, Point { x: 9, y: 7 });
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "the cell part draws at its own (x, y)"
    );
}

#[test]
fn a_shaped_part_equals_a_direct_draw_at_its_origin() {
    let painter = naskh();
    let profile = profile();
    let style = shaped_style(TextAlign::Center);
    let measured = measure(&painter, IN_WORD, &style);
    let width = measured.width + 24;
    let height = 30;
    let (x, y) = (8u16, 6u16);
    let parts = [shaped_part(IN_WORD, style, x, y, width, height)];
    let band = BandImage::new(bytes(x + width), y + height, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let shift = u32::from(width - measured.width) / 2;
    let mut direct = Bitmap::new(bytes(x + width), y + height).unwrap();
    painter.draw_shaped_text(
        &mut direct,
        IN_WORD,
        &style,
        &profile,
        Point {
            x: i32::from(x) + i32::try_from(shift).unwrap(),
            y: i32::from(y),
        },
        TextOptions {
            clip: Some(Rect {
                x: i32::from(x),
                y: i32::from(y),
                width: u32::from(width),
                height: u32::from(height),
            }),
            line_height: Some(height),
        },
    );
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "the shaped part draws at its own (x, y), aligned inside its box"
    );
}

#[test]
fn a_horizontally_magnified_shaped_part_equals_a_direct_draw() {
    let painter = naskh();
    let profile = profile();
    let style = TextStyle {
        size: [3, 1],
        overflow: None,
        ..shaped_style(TextAlign::Left)
    };
    let measured = measure(&painter, IN_WORD, &style);
    let width = measured.width;
    let document = Document::new(Node::Text(Text {
        content: IN_WORD.into(),
        style: slipkit_core::model::Style {
            size: Some([3, 1]),
            ..Default::default()
        },
    }));
    let laid = layout_with(&document, &profile, &painter);
    let height = laid.leaves[0].line_box;
    let (x, y) = (4u16, 3u16);
    let parts = [shaped_part(IN_WORD, style, x, y, width, height)];
    let band = BandImage::new(bytes(x + width), y + height, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(bytes(x + width), y + height).unwrap();
    painter.draw_shaped_text(
        &mut direct,
        IN_WORD,
        &style,
        &profile,
        Point {
            x: i32::from(x),
            y: i32::from(y),
        },
        TextOptions {
            clip: Some(Rect {
                x: i32::from(x),
                y: i32::from(y),
                width: u32::from(width),
                height: u32::from(height),
            }),
            line_height: Some(height),
        },
    );
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "a magnified shaped part draws like a direct draw at the same origin"
    );
}

#[test]
fn an_inverted_bold_character_in_a_tight_box_draws() {
    let painter = painter();
    let profile = profile();
    let text = "#";
    let style = TextStyle {
        bold: true,
        invert: true,
        overflow: None,
        ..style()
    };
    let width = measure(&painter, text, &style).width;
    let height = 30;
    let parts = [shaped_part(text, style, 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    Rasterizer::new(&painter)
        .draw(&profile, &band)
        .expect("an inverted bold character fills its box");
}

#[test]
fn a_right_aligned_bold_arabic_line_draws() {
    let text = "بِسْمِ اللَّهِ";
    for id in ["TM-T88V", "TM-T20III"] {
        let profile = by_id(id).unwrap();
        let painter = naskh();
        let style = TextStyle {
            bold: true,
            align: TextAlign::Right,
            overflow: None,
            ..style()
        };
        let width = painter
            .measure_shaped(text, &style, &profile, TextFit::MaxContent)
            .width;
        let document = Document::new(Node::Text(Text {
            content: text.into(),
            style: slipkit_core::model::Style {
                width: Some(Length::Dots(width)),
                bold: Some(true),
                align: Some(TextAlign::Right),
                ..Default::default()
            },
        }));
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Raster),
            &Rasterizer::new(&painter),
        )
        .unwrap_or_else(|error| panic!("{id} must draw the bold line: {error}"));
    }
}

#[test]
fn a_bold_arabic_word_in_a_row_draws() {
    let text = "جِبَال";
    for id in ["TM-T88V", "TM-T20III"] {
        let profile = by_id(id).unwrap();
        let painter = naskh();
        let document = Document::new(Node::Row(Container {
            style: Default::default(),
            children: vec![
                Node::Text(Text {
                    content: text.into(),
                    style: slipkit_core::model::Style {
                        bold: Some(true),
                        ..Default::default()
                    },
                }),
                Node::Text(Text {
                    content: "TOTAL".into(),
                    style: Default::default(),
                }),
            ],
        }));
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Raster),
            &Rasterizer::new(&painter),
        )
        .unwrap_or_else(|error| panic!("{id} must draw the bold word: {error}"));
    }
}

#[test]
fn a_missing_glyph_names_the_character() {
    let painter = painter();
    let parts = [cell_part("漢", style(), 0, 0, 24, 24)];
    let band = BandImage::new(32, 24, &parts);
    let error = Rasterizer::new(&painter)
        .draw(&profile(), &band)
        .unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                "no loaded font has a glyph for '漢'; register a font with \
                 Painter::with_font_data or add_font_data"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn the_checked_in_subset_draws_every_covered_character() {
    let painter = cjk();
    let profile = profile();
    for character in CJK.chars() {
        let text = character.to_string();
        assert!(
            painter.missing_glyphs(&text, &style(), &profile).is_empty(),
            "{character:?} must resolve through the subset"
        );
        let parts = [cell_part(&text, style(), 0, 0, 24, 24)];
        let band = BandImage::new(24, 24, &parts);
        let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
        assert!(
            ink(&bitmap) > 0,
            "{character:?} must draw ink through the subset"
        );
    }
}

#[test]
fn a_shaped_line_wider_than_its_box_is_a_content_error() {
    let painter = naskh();
    let profile = profile();
    let measured = measure(&painter, IN_WORD, &style());
    let box_width = measured.width - 1;
    let parts = [shaped_part(
        IN_WORD,
        style(),
        0,
        0,
        box_width,
        profile.line_advance(slipkit_core::model::Font::A, 1),
    )];
    let band = BandImage::new(bytes(box_width), 30, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                format!(
                    "shaped text is {} dots wide but its box is {box_width} dots",
                    measured.width
                )
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn a_shaped_part_that_wraps_on_remeasure_is_a_content_error() {
    let painter = naskh();
    let profile = profile();
    let text = "في جِبَال";
    let unwrapped = measure(&painter, text, &style());
    let box_width = unwrapped.width - 1;
    let wrapped = painter.measure_shaped(text, &style(), &profile, TextFit::Width(box_width));
    assert_eq!(
        wrapped.lines.len(),
        2,
        "the box is one dot narrower than the line, so it wraps at the space"
    );
    assert!(
        wrapped.width <= box_width,
        "every wrapped line fits the box, so the width check alone passes"
    );

    let parts = [shaped_part(
        text,
        style(),
        0,
        0,
        box_width,
        profile.line_advance(slipkit_core::model::Font::A, 1),
    )];
    let band = BandImage::new(bytes(box_width), 30, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                "shaped text wraps to 2 lines but its part is one line"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

/// A height whose box leaves room above but not below the baseline.
fn height_with_short_descent(painter: &Painter, text: &str) -> (u16, u16) {
    let profile = profile();
    let ink = painter.shaped_ink(text, &style(), &profile).unwrap();
    (1..=80)
        .find_map(|height| {
            let baseline = painter.shaped_baseline(&style(), &profile, height);
            (ink.above <= baseline && ink.below > height.saturating_sub(baseline))
                .then_some((height, baseline))
        })
        .expect("a height too shallow for the descent exists")
}

#[test]
fn a_short_shaped_box_reports_the_below_side_after_the_shift() {
    let painter = naskh();
    let profile = profile();
    // The line's ink rises above the cell baseline, so the band moves the
    // shaped baseline down. This box is too short for the shifted ink, so the
    // ink leaves the bottom of the box rather than the top it started over.
    let text = IN_WORD;
    let height = 8;
    let width = measure(&painter, text, &style()).width;
    let parts = [shaped_part(text, style(), 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert!(
                reason.starts_with(&format!("shaped text line '{text}' needs ")),
                "{reason}"
            );
            assert!(
                reason.ends_with("dots below the baseline but its box has 0"),
                "{reason}"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn ink_below_the_box_is_reported_on_its_own() {
    let painter = naskh();
    let profile = profile();
    let (height, baseline) = height_with_short_descent(&painter, IN_WORD);
    let width = measure(&painter, IN_WORD, &style()).width;
    let parts = [shaped_part(IN_WORD, style(), 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            let needed: u16 = reason
                .split("needs ")
                .nth(1)
                .and_then(|rest| rest.split(' ').next())
                .and_then(|dots| dots.parse().ok())
                .unwrap_or_else(|| panic!("no dot count in {reason}"));
            let available = height - baseline;
            assert!(
                needed > available,
                "the report names ink past the box: {reason}"
            );
            assert!(
                reason.starts_with(&format!("shaped text line '{IN_WORD}' needs ")),
                "{reason}"
            );
            assert!(
                reason.ends_with(&format!(
                    "dots below the baseline but its box has {available}"
                )),
                "{reason}"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn ink_past_the_line_advance_is_a_content_error() {
    let painter = naskh();
    let profile = profile();
    // The lone fatha reaches past its advance, so a box its own width cannot
    // hold it.
    let text = "\u{64E}";
    let style = shaped_style(TextAlign::Right);
    let ink = painter.shaped_ink(text, &style, &profile).unwrap();
    let width = measure(&painter, text, &style).width;
    let height = 30;
    let x = 8;
    let parts = [shaped_part(text, style, x, 0, width, height)];
    let band = BandImage::new(bytes(x + width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                format!(
                    "shaped text line '{text}' needs {} dots past the right edge of its box",
                    ink.right
                )
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn a_left_overhang_crossing_the_box_edge_is_a_content_error() {
    let painter = painter();
    let profile = profile();
    // The bundled face's `ƒ` reaches one dot left of its start, so at width
    // magnification 3 it needs three dots left of its box.
    let text = "ƒ";
    let style = TextStyle {
        size: [3, 1],
        overflow: None,
        ..shaped_style(TextAlign::Left)
    };
    let width = measure(&painter, text, &style).width;
    let height = 30;
    let parts = [shaped_part(text, style, 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                "shaped text line 'ƒ' needs 3 dots past the left edge of its box"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn a_right_aligned_line_reports_the_dots_past_its_edge() {
    let painter = naskh();
    let profile = profile();
    // The fatha's ink reaches past its advance at every size, so right
    // alignment pushes it past the box edge.
    let text = "\u{64E}";
    let style = shaped_style(TextAlign::Right);
    let ink = painter.shaped_ink(text, &style, &profile).unwrap();
    let width = measure(&painter, text, &style).width;
    let box_width = width + 24;
    let height = 30;
    let parts = [shaped_part(text, style, 0, 0, box_width, height)];
    let band = BandImage::new(bytes(box_width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                format!(
                    "shaped text line '{text}' needs {} dots past the right edge of its box",
                    ink.right
                )
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn an_underline_without_room_is_a_content_error() {
    let painter = naskh();
    let profile = profile();
    // Even at the height-factor size the baseline leaves two rows, one short
    // of the three an underline needs.
    let text = "اَ";
    let style = TextStyle {
        underline: true,
        overflow: None,
        ..style()
    };
    let width = measure(&painter, text, &style).width;
    let height = 21;
    let parts = [shaped_part(text, style, 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                "shaped text line 'اَ' needs 3 dots below the baseline \
                 but its box has 2"
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn the_clip_keeps_a_neighbour_part_ink() {
    let painter = naskh();
    let profile = profile();
    // The inverted underline row is the shaped part's box edge, which is the
    // first row of the cell part that follows it.
    let text = "اَ";
    let shaped_style = TextStyle {
        underline: true,
        invert: true,
        overflow: None,
        ..style()
    };
    let advance = measure(&painter, text, &shaped_style).width;
    let height = 22;
    assert_eq!(
        painter.shaped_baseline(&shaped_style, &profile, height) + 2,
        height,
        "the underline row is the box edge"
    );
    let cell_style = TextStyle {
        invert: true,
        overflow: None,
        ..style()
    };
    let parts = [
        cell_part("AB", cell_style, 0, height, 24, 24),
        shaped_part(text, shaped_style, 0, 0, advance, height),
    ];
    let band = BandImage::new(bytes(24), height + 24, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
    assert_eq!(
        rect_ink(&bitmap, 0, height, advance, 1),
        usize::from(advance),
        "the clip keeps the neighbour part's row"
    );
}

#[test]
fn shaped_text_shares_the_cell_baseline_in_a_band() {
    let painter = painter();
    let profile = by_id("TM-T20III").unwrap();
    let style = style();
    let cell_width = profile.cell(Font::A).width;
    let line_box = profile.line_advance(Font::A, 1);
    let width = painter
        .measure_shaped("A", &style, &profile, TextFit::MaxContent)
        .width;
    let parts = [
        cell_part("A", style, 0, 0, cell_width, 24),
        shaped_part("A", style, cell_width, 0, width, line_box),
    ];
    let band = BandImage::new(bytes(cell_width + width), line_box, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
    let cell_top = first_ink_row(&bitmap, 0, cell_width);
    let shaped_top = first_ink_row(&bitmap, cell_width, width);
    assert_eq!(
        cell_top, shaped_top,
        "cell and shaped text in one band share a baseline"
    );
}

/// A Thai line whose ink rises above the cell baseline.
const THAI: &str = "ที่นี่ น้ำปั่น ปี่ สวัสดีครับ";

/// Records the band height and shaped part height that lowering produces.
struct Recording<'a> {
    inner: Rasterizer<'a>,
    height: Cell<Option<u16>>,
    shaped_height: Cell<Option<u16>>,
    shaped_rect: Cell<Option<(u16, u16)>>,
    shaped_top: Cell<Option<u16>>,
}

impl<'a> Recording<'a> {
    fn new(painter: &'a Painter) -> Self {
        Self {
            inner: Rasterizer::new(painter),
            height: Cell::new(None),
            shaped_height: Cell::new(None),
            shaped_rect: Cell::new(None),
            shaped_top: Cell::new(None),
        }
    }
}

impl TextMeasure for Recording<'_> {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        self.inner.measure_shaped(text, style, profile, fit)
    }
}

impl Rasterize for Recording<'_> {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        self.height.set(Some(band.height));
        for part in band.parts {
            if let BandPart::Text {
                mode: TextMode::Shaped,
                height,
                x,
                width,
                ..
            } = part
            {
                self.shaped_height.set(Some(*height));
                self.shaped_rect.set(Some((*x, *width)));
            }
        }
        let bitmap = self.inner.draw(profile, band)?;
        if let Some((x, width)) = self.shaped_rect.get() {
            let top =
                (0..bitmap.height()).find(|&y| (x..x + width).any(|column| bitmap.get(column, y)));
            self.shaped_top.set(top);
        }
        Ok(bitmap)
    }
}

#[test]
fn a_thai_row_with_a_cell_sibling_prints_at_the_band_height_lowering_gives() {
    let mut painter = Painter::new().unwrap();
    painter.add_font_data(thai_data()).unwrap();
    let profile = profile();
    let document = Document::new(Node::Row(Container {
        style: Default::default(),
        children: vec![
            Node::Text(Text {
                content: THAI.into(),
                style: Default::default(),
            }),
            Node::Text(Text {
                content: "KOPI".into(),
                style: Default::default(),
            }),
        ],
    }));
    let recording = Recording::new(&painter);
    let ops = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &recording,
    )
    .expect("the Thai row with a cell sibling prints");
    let stride = profile.line_advance(Font::A, 1);
    assert_eq!(
        recording.height.get(),
        Some(stride),
        "lowering sizes the band from the line box, not the shifted ink"
    );
    assert_eq!(
        recording.shaped_height.get(),
        Some(stride),
        "the shaped part's box is the line box lowering gives it"
    );
    assert_eq!(
        recording.shaped_top.get(),
        Some(1),
        "the tall shaped ink moves down into the top rows of the line box"
    );
    assert!(
        ops.iter().any(|op| matches!(op, Op::Raster(_))),
        "the row prints as a raster image"
    );
}

#[test]
fn valid_thai_and_arabic_documents_keep_printing() {
    let mut thai = Painter::new().unwrap();
    thai.add_font_data(thai_data()).unwrap();
    let arabic = naskh();
    let text = |content: &str, style: slipkit_core::model::Style| {
        Node::Text(Text {
            content: content.into(),
            style,
        })
    };
    let row = |name: &str, name_style: slipkit_core::model::Style| {
        Node::Row(Container {
            style: Default::default(),
            children: vec![
                text(name, name_style),
                text(
                    "120.00",
                    slipkit_core::model::Style {
                        align: Some(TextAlign::Right),
                        width: Some(Length::Chars(10)),
                        ..Default::default()
                    },
                ),
            ],
        })
    };
    let bold = || slipkit_core::model::Style {
        bold: Some(true),
        ..Default::default()
    };
    let font_b = || slipkit_core::model::Style {
        font: Some(Font::B),
        ..Default::default()
    };
    let documents = [
        ("thai", Document::new(text(THAI, Default::default())), &thai),
        ("thai-bold", Document::new(text(THAI, bold())), &thai),
        ("thai-font-b", Document::new(text(THAI, font_b())), &thai),
        (
            "thai-below",
            Document::new(text("ฎุ ฏุ ปุ่ กุ้ น้ำ", Default::default())),
            &thai,
        ),
        (
            "thai-price",
            Document::new(row(THAI, Default::default())),
            &thai,
        ),
        (
            "arabic",
            Document::new(text("مرحبا", Default::default())),
            &arabic,
        ),
        (
            "arabic-below",
            Document::new(text("فِي", Default::default())),
            &arabic,
        ),
        (
            "basmala-bold",
            Document::new(text("بِسْمِ اللَّهِ", bold())),
            &arabic,
        ),
        (
            "arabic-font-b",
            Document::new(text("مرحبا", font_b())),
            &arabic,
        ),
        (
            "arabic-price",
            Document::new(row("مرحبا", Default::default())),
            &arabic,
        ),
    ];
    let ids = [
        "TM-T88V",
        "TM-T20III",
        "generic-58mm",
        "generic-80mm",
        "TSP100IV",
        "TSP600",
        "TM-P80",
        "SM-L200",
    ];
    let strides: std::collections::BTreeSet<u16> = ids
        .iter()
        .map(|id| by_id(id).unwrap().line_advance(Font::A, 1))
        .collect();
    assert_eq!(
        strides,
        [30u16, 32, 34].into_iter().collect(),
        "the sweep covers line heights 30, 32 and 34"
    );
    for id in ids {
        let profile = by_id(id).unwrap();
        for (name, document, painter) in &documents {
            for mode in [RenderMode::Raster, RenderMode::Auto] {
                to_ops_with(
                    document,
                    &profile,
                    &Options::default().mode(mode),
                    &Rasterizer::new(painter),
                )
                .unwrap_or_else(|error| panic!("{name} on {id} in {mode:?} must print: {error}"));
            }
        }
    }
}

#[test]
fn a_cell_only_band_has_zero_shift() {
    let painter = painter();
    let profile = profile();
    // The last cluster reaches above the cell baseline when shaped, but cell
    // text never raises the band.
    let parts = [
        cell_part("AB", style(), 3, 2, 24, 24),
        cell_part("CD", style(), 31, 2, 24, 24),
        cell_part("EF", style(), 3, 26, 24, 24),
        cell_part("A\u{30A}\u{301}", style(), 31, 26, 24, 24),
    ];
    let band = BandImage::new(64, 50, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(64, 50).unwrap();
    let cell_parts = [
        ("AB", 3u16, 2u16),
        ("CD", 31, 2),
        ("EF", 3, 26),
        ("A\u{30A}\u{301}", 31, 26),
    ];
    for (text, x, y) in cell_parts {
        painter.draw_cell_text(
            &mut direct,
            text,
            &style(),
            &profile,
            Point {
                x: i32::from(x),
                y: i32::from(y),
            },
        );
    }
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "a band without shaped text draws every cell part at its own origin"
    );
}

#[test]
fn a_shaped_only_band_keeps_its_ink_inside_the_box() {
    let painter = painter();
    let profile = profile();
    let style = style();
    let line_box = profile.line_advance(Font::A, 1);
    let width = painter
        .measure_shaped("A", &style, &profile, TextFit::MaxContent)
        .width;
    let (x, y) = (4u16, 3u16);
    let parts = [shaped_part("A", style, x, y, width, line_box)];
    let band = BandImage::new(bytes(x + width), y + line_box, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
    assert!(ink(&bitmap) > 0, "the shaped line leaves ink");
    for row in 0..bitmap.height() {
        for column in 0..bitmap.width() {
            if bitmap.get(column, row) {
                assert!(
                    (x..x + width).contains(&column) && (y..y + line_box).contains(&row),
                    "dot ({column}, {row}) leaves the shaped part's box"
                );
            }
        }
    }
}

#[test]
fn a_mixed_size_band_does_not_clip() {
    let painter = painter();
    let profile = profile();
    let tall = "A\u{30A}\u{301}";
    let style = style();
    let tall_ink = painter.shaped_ink(tall, &style, &profile).unwrap();
    let baseline = painter.shaped_baseline(&style, &profile, 30);
    let shift = tall_ink.above - baseline;
    assert_eq!(shift, 4, "the hand-built part raises the band four dots");
    let cell_style = TextStyle {
        size: [1, 2],
        overflow: None,
        ..style
    };
    let cell_width = profile.cell(Font::A).width * 2;
    let cell_height = 24 * 2;
    assert!(
        u32::from(shift) + u32::from(cell_height) > 48,
        "the 2x part cannot follow the band shift inside the band"
    );
    let shaped_width = painter
        .measure_shaped(tall, &style, &profile, TextFit::MaxContent)
        .width;
    let parts = [
        cell_part("A", cell_style, 0, 0, cell_width, cell_height),
        shaped_part(tall, style, cell_width, 0, shaped_width, 30),
    ];
    let band = BandImage::new(bytes(cell_width + shaped_width), 48, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(band.width, 48).unwrap();
    painter.draw_cell_text(&mut direct, "A", &cell_style, &profile, Point::default());
    assert_rect_equal(&bitmap, &direct, 0, 0, cell_width, 48);
}

#[test]
fn a_missing_shaped_glyph_names_the_second_part() {
    let painter = painter();
    let profile = profile();
    let parts = [
        cell_part("A", style(), 0, 0, 12, 24),
        shaped_part("漢", style(), 12, 0, 24, 30),
    ];
    let band = BandImage::new(40, 30, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, .. } => assert_eq!(part, 1),
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn a_bold_basmala_on_tm_t88v_keeps_printing() {
    let painter = naskh();
    let profile = by_id("TM-T88V").unwrap();
    let document = Document::new(Node::Text(Text {
        content: "بِسْمِ اللَّهِ".into(),
        style: slipkit_core::model::Style {
            bold: Some(true),
            ..Default::default()
        },
    }));
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Rasterizer::new(&painter),
    )
    .expect("the bold basmala prints on the TM-T88V");
}

#[test]
fn a_rising_line_and_a_deep_line_settle_their_own_shifts() {
    let painter = naskh();
    let profile = profile();
    let document = Document::new(Node::Text(Text {
        content: "A\u{30A}\u{301}\nفي".into(),
        style: Default::default(),
    }));
    for mode in [RenderMode::Raster, RenderMode::Auto] {
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(mode),
            &Rasterizer::new(&painter),
        )
        .unwrap_or_else(|error| panic!("the two-row document must print in {mode:?}: {error}"));
    }
}

#[test]
fn a_multi_line_arabic_document_prints() {
    let painter = naskh();
    let profile = profile();
    let document = Document::new(Node::Text(Text {
        content: "مرحبا\nبِسْمِ\nفي".into(),
        style: Default::default(),
    }));
    for mode in [RenderMode::Raster, RenderMode::Auto] {
        to_ops_with(
            &document,
            &profile,
            &Options::default().mode(mode),
            &Rasterizer::new(&painter),
        )
        .unwrap_or_else(|error| panic!("the Arabic document must print in {mode:?}: {error}"));
    }
}

#[test]
fn a_shaped_row_on_tm_t20iii_keeps_printing() {
    let painter = naskh();
    let profile = by_id("TM-T20III").unwrap();
    let document = Document::new(Node::Row(Container {
        style: Default::default(),
        children: vec![
            Node::Text(Text {
                content: "مرحبا".into(),
                style: Default::default(),
            }),
            Node::Text(Text {
                content: "KOPI".into(),
                style: Default::default(),
            }),
        ],
    }));
    to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Rasterizer::new(&painter),
    )
    .expect("the shaped row prints on the TM-T20III");
}

#[test]
fn shaped_text_aligns_inside_its_box() {
    let painter = painter();
    let profile = profile();
    let measured = measure(&painter, "A", &style());
    let box_width = measured.width + 48;
    let mut columns = Vec::new();
    for align in [TextAlign::Left, TextAlign::Center, TextAlign::Right] {
        let style = shaped_style(align);
        let parts = [shaped_part("A", style, 0, 0, box_width, 30)];
        let band = BandImage::new(bytes(box_width), 30, &parts);
        let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
        columns.push(first_ink_column(&bitmap).expect("the line draws ink"));
    }
    assert_eq!(columns[1], columns[0] + 24);
    assert_eq!(columns[2], columns[0] + 48);
}

#[test]
fn a_magnified_shaped_part_fills_its_scaled_box() {
    let painter = naskh();
    let profile = profile();
    // TM-T88V is 180 dpi, so the size-one stride is 30 dots.
    for (size, expected) in [(2u8, 60u32), (3, 90)] {
        let style = TextStyle {
            invert: true,
            size: [1, size],
            overflow: None,
            ..style()
        };
        let measured = measure(&painter, IN_WORD, &style);
        let document = Document::new(Node::Text(slipkit_core::model::Text {
            content: IN_WORD.into(),
            style: slipkit_core::model::Style {
                size: Some([1, size]),
                ..Default::default()
            },
        }));
        let laid = layout_with(&document, &profile, &painter);
        let leaf = &laid.leaves[0];
        assert_eq!(
            (u32::from(leaf.line_box), leaf.height),
            (expected, expected),
            "size {size} uses the size-one stride times its height"
        );
        let parts = [shaped_part(
            IN_WORD,
            style,
            0,
            0,
            measured.width,
            leaf.line_box,
        )];
        let band = BandImage::new(bytes(measured.width), leaf.line_box + 1, &parts);
        let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

        for y in 0..leaf.line_box {
            assert!(
                (0..measured.width).any(|x| bitmap.get(x, y)),
                "the {size}x line box covers row {y}"
            );
        }
        assert!(
            !(0..measured.width).any(|x| bitmap.get(x, leaf.line_box)),
            "the line box stops at the part height"
        );
    }
}

/// A vertical gray ramp, encoded as a PNG.
fn png_bytes(width: u32, height: u32) -> Vec<u8> {
    let image = GrayImage::from_fn(width, height, |_x, y| {
        Luma([(y * 255 / height.max(1)) as u8])
    });
    let mut out = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .unwrap();
    out
}

/// Standard padded base64.
fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let first = chunk[0];
        let second = *chunk.get(1).unwrap_or(&0);
        let third = *chunk.get(2).unwrap_or(&0);
        out.push(ALPHABET[usize::from(first >> 2)] as char);
        out.push(ALPHABET[usize::from((first & 0b11) << 4 | second >> 4)] as char);
        out.push(if chunk.len() > 1 {
            ALPHABET[usize::from((second & 0b1111) << 2 | third >> 6)] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            ALPHABET[usize::from(third & 0b111111)] as char
        } else {
            '='
        });
    }
    out
}

#[test]
fn an_image_part_equals_a_direct_draw_at_its_rect() {
    let painter = painter();
    let profile = profile();
    let data = png_bytes(16, 12);
    let parts = [BandPart::Image {
        data: &data,
        dither: Dither::Threshold,
        x: 8,
        y: 4,
        width: 32,
        height: 24,
    }];
    let band = BandImage::new(48, 32, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(48, 32).unwrap();
    painter
        .draw_image(
            &mut direct,
            &data,
            Size {
                width: 32,
                height: 24,
            },
            Dither::Threshold,
            Point { x: 8, y: 4 },
        )
        .unwrap();
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "the image part draws at its own rect and size"
    );
}

#[test]
fn a_qr_part_scans_back() {
    let painter = painter();
    let data = QR_DATA;
    let module = 6;
    let mut probe = Bitmap::new(400, 400).unwrap();
    let side = u16::try_from(
        painter
            .draw_qr(&mut probe, data, module, Ecc::M, Point::default())
            .unwrap()
            .width,
    )
    .unwrap();
    let parts = [BandPart::Qr {
        data,
        module,
        ecc: Ecc::M,
        x: 8,
        y: 8,
        width: side,
        height: side,
    }];
    let band = BandImage::new(bytes(8 + side), 8 + side, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile(), &band).unwrap();
    let symbol = crop(&bitmap, 8, 8, side, side);

    assert_eq!(
        scan_bitmap(&symbol, &[BarcodeFormat::QR_CODE]).unwrap(),
        data
    );
}

#[test]
fn every_barcode_symbology_scans_back() {
    let painter = painter();
    let cases = [
        (BarcodeKind::Code128, "ABC-123", BarcodeFormat::CODE_128),
        (BarcodeKind::Ean13, "5901234123457", BarcodeFormat::EAN_13),
        (BarcodeKind::Ean8, "96385074", BarcodeFormat::EAN_8),
        (BarcodeKind::Upca, "123456789012", BarcodeFormat::UPC_A),
        (BarcodeKind::Code39, "ABC-123", BarcodeFormat::CODE_39),
        (BarcodeKind::Itf, "123456", BarcodeFormat::ITF),
    ];
    for (kind, data, format) in cases {
        let parts = [BandPart::Barcode {
            kind,
            data,
            bar_height: 80,
            hri: Hri::None,
            module: 3,
            x: 8,
            y: 8,
            width: 600,
            height: 80,
        }];
        let band = BandImage::new(640, 96, &parts);
        let bitmap = Rasterizer::new(&painter).draw(&profile(), &band).unwrap();
        let symbol = crop(&bitmap, 8, 8, 600, 80);
        assert_eq!(
            scan_bitmap(&symbol, &[format]).unwrap(),
            data,
            "{kind:?} {data}"
        );
    }
}

#[test]
fn a_code39_part_is_177_dots_wide() {
    let painter = painter();
    let profile = profile();
    let parts = [BandPart::Barcode {
        kind: BarcodeKind::Code39,
        data: "AB",
        bar_height: 80,
        hri: Hri::None,
        module: 3,
        x: 8,
        y: 8,
        width: 177,
        height: 80,
    }];
    let band = BandImage::new(256, 96, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
    let first = first_ink_column(&bitmap).unwrap();
    let last = (0..bitmap.width())
        .rev()
        .find(|&x| (0..bitmap.height()).any(|y| bitmap.get(x, y)))
        .unwrap();
    assert_eq!((first, last), (8, 8 + 177 - 1));
    let symbol = crop(&bitmap, 8, 8, 177, 80);
    assert_eq!(
        scan_bitmap(&symbol, &[BarcodeFormat::CODE_39]).unwrap(),
        "AB"
    );
}

#[test]
fn a_barcode_part_draws_at_its_module() {
    let painter = painter();
    let profile = profile();
    let parts = [BandPart::Barcode {
        kind: BarcodeKind::Code39,
        data: "AB",
        bar_height: 80,
        hri: Hri::None,
        module: 2,
        x: 8,
        y: 8,
        width: 114,
        height: 80,
    }];
    let band = BandImage::new(256, 96, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();
    let first = first_ink_column(&bitmap).unwrap();
    let last = (0..bitmap.width())
        .rev()
        .find(|&x| (0..bitmap.height()).any(|y| bitmap.get(x, y)))
        .unwrap();
    assert_eq!((first, last), (8, 8 + 114 - 1));
    let symbol = crop(&bitmap, 8, 8, 114, 80);
    assert_eq!(
        scan_bitmap(&symbol, &[BarcodeFormat::CODE_39]).unwrap(),
        "AB"
    );
}

#[test]
fn a_barcode_part_equals_a_direct_draw_at_its_origin() {
    let painter = painter();
    let profile = profile();
    let spec = BarcodeSpec {
        kind: BarcodeKind::Code128,
        data: BARCODE_DATA,
        height: 80,
        hri: Hri::Below,
        module: 3,
    };
    let mut probe = Bitmap::new(800, 160).unwrap();
    let size = painter
        .draw_barcode(&mut probe, &spec, &profile, Point::default())
        .unwrap();
    let (width, height) = (
        u16::try_from(size.width).unwrap(),
        u16::try_from(size.height).unwrap(),
    );
    let (x, y) = (8u16, 8u16);
    let parts = [BandPart::Barcode {
        kind: BarcodeKind::Code128,
        data: BARCODE_DATA,
        bar_height: 80,
        hri: Hri::Below,
        module: 3,
        x,
        y,
        width,
        height,
    }];
    let band = BandImage::new(bytes(x + width), y + height, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    let mut direct = Bitmap::new(bytes(x + width), y + height).unwrap();
    painter
        .draw_barcode(
            &mut direct,
            &spec,
            &profile,
            Point {
                x: i32::from(x),
                y: i32::from(y),
            },
        )
        .unwrap();
    assert_eq!(
        bitmap.data(),
        direct.data(),
        "the barcode and its HRI text draw at the part origin"
    );
}

#[test]
fn a_band_with_every_part_kind_draws_its_exact_size() {
    let painter = painter();
    let profile = profile();
    let image = png_bytes(16, 12);
    let mut probe = Bitmap::new(1024, 256).unwrap();

    let text = painter.draw_cell_text(&mut probe, "TOTAL", &style(), &profile, Point::default());
    let divider =
        painter.draw_cell_text(&mut probe, "------", &style(), &profile, Point::default());
    let qr = painter
        .draw_qr(&mut probe, QR_DATA, 3, Ecc::M, Point::default())
        .unwrap();
    let spec = BarcodeSpec {
        kind: BarcodeKind::Code128,
        data: BARCODE_DATA,
        height: 60,
        hri: Hri::None,
        module: 3,
    };
    let barcode = painter
        .draw_barcode(&mut probe, &spec, &profile, Point::default())
        .unwrap();
    let size = |size: Size| {
        (
            u16::try_from(size.width).unwrap(),
            u16::try_from(size.height).unwrap(),
        )
    };
    let (text_width, text_height) = size(text);
    let (divider_width, divider_height) = size(divider);
    let (qr_width, qr_height) = size(qr);
    let (barcode_width, barcode_height) = size(barcode);
    let (image_width, image_height) = (24u16, 18u16);

    let text_x = 0;
    let divider_x = text_x + text_width;
    let image_x = divider_x + divider_width;
    let qr_x = image_x + image_width;
    let barcode_x = qr_x + qr_width;
    let parts = [
        cell_part("TOTAL", style(), text_x, 0, text_width, text_height),
        cell_part(
            "------",
            style(),
            divider_x,
            0,
            divider_width,
            divider_height,
        ),
        BandPart::Image {
            data: &image,
            dither: Dither::Threshold,
            x: image_x,
            y: 0,
            width: image_width,
            height: image_height,
        },
        BandPart::Qr {
            data: QR_DATA,
            module: 3,
            ecc: Ecc::M,
            x: qr_x,
            y: 0,
            width: qr_width,
            height: qr_height,
        },
        BandPart::Barcode {
            kind: BarcodeKind::Code128,
            data: BARCODE_DATA,
            bar_height: 60,
            hri: Hri::None,
            module: 3,
            x: barcode_x,
            y: 0,
            width: barcode_width,
            height: barcode_height,
        },
    ];
    let height = [
        text_height,
        divider_height,
        image_height,
        qr_height,
        barcode_height,
    ]
    .into_iter()
    .max()
    .unwrap();
    let band = BandImage::new(bytes(barcode_x + barcode_width), height, &parts);
    let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

    assert_eq!((bitmap.width(), bitmap.height()), (band.width, band.height));
    for (part, name) in parts
        .iter()
        .zip(["text", "divider", "image", "QR code", "barcode"])
    {
        let (x, y, width, height) = match part {
            BandPart::Text {
                x,
                y,
                width,
                height,
                ..
            }
            | BandPart::Image {
                x,
                y,
                width,
                height,
                ..
            }
            | BandPart::Qr {
                x,
                y,
                width,
                height,
                ..
            }
            | BandPart::Barcode {
                x,
                y,
                width,
                height,
                ..
            } => (*x, *y, *width, *height),
            other => panic!("unexpected part {other:?}"),
        };
        assert!(
            rect_ink(&bitmap, x, y, width, height) > 0,
            "the {name} part leaves ink"
        );
    }
}

/// The unclipped size of a cell text line.
fn cell_size(painter: &Painter, text: &str, profile: &Profile) -> (u16, u16) {
    let mut probe = Bitmap::new(1024, 64).unwrap();
    let size = painter.draw_cell_text(&mut probe, text, &style(), profile, Point::default());
    (
        u16::try_from(size.width).unwrap(),
        u16::try_from(size.height).unwrap(),
    )
}

#[test]
fn two_painters_draw_equal_bitmaps() {
    let first = both();
    let second = both();
    let profile = by_id("TM-T20III").unwrap();
    let shaped = measure(&first, IN_WORD, &shaped_style(TextAlign::Center));
    let document = Document::new(Node::Text(Text {
        content: IN_WORD.into(),
        style: Default::default(),
    }));
    let laid = layout_with(&document, &profile, &first);
    let stride = laid.leaves[0].line_box;
    let image = png_bytes(16, 12);
    let cell = cell_size(&first, "TOTAL", &profile);
    let cjk = cell_size(&first, "漢字", &profile);
    let parts = [
        cell_part("TOTAL", style(), 0, 0, cell.0, cell.1),
        shaped_part(
            IN_WORD,
            shaped_style(TextAlign::Center),
            cell.0,
            0,
            shaped.width,
            stride,
        ),
        cell_part("漢字", style(), cell.0 + shaped.width, 0, cjk.0, cjk.1),
        BandPart::Image {
            data: &image,
            dither: Dither::Threshold,
            x: cell.0 + shaped.width + cjk.0,
            y: 0,
            width: 24,
            height: 18,
        },
    ];
    let width = 24u16;
    let total = u32::from(cell.0) + u32::from(shaped.width) + u32::from(cjk.0) + u32::from(width);
    let band = BandImage::new(bytes(u16::try_from(total).unwrap()), stride, &parts);
    let one = Rasterizer::new(&first).draw(&profile, &band).unwrap();
    let two = Rasterizer::new(&second).draw(&profile, &band).unwrap();
    assert_eq!(one.data(), two.data());
    let again = Rasterizer::new(&first).draw(&profile, &band).unwrap();
    assert_eq!(one.data(), again.data());
}

#[test]
fn bad_parts_become_content_errors() {
    let painter = painter();
    let profile = profile();
    let bad_image = [0u8; 4];
    let image = [BandPart::Image {
        data: &bad_image,
        dither: Dither::Threshold,
        x: 0,
        y: 0,
        width: 8,
        height: 8,
    }];
    assert!(matches!(
        Rasterizer::new(&painter)
            .draw(&profile, &BandImage::new(8, 8, &image))
            .unwrap_err(),
        RasterError::Content { part: 0, .. }
    ));

    let qr = [BandPart::Qr {
        data: "ABC",
        module: 0,
        ecc: Ecc::M,
        x: 0,
        y: 0,
        width: 21,
        height: 21,
    }];
    assert!(matches!(
        Rasterizer::new(&painter)
            .draw(&profile, &BandImage::new(24, 24, &qr))
            .unwrap_err(),
        RasterError::Content { part: 0, .. }
    ));

    let barcode = [BandPart::Barcode {
        kind: BarcodeKind::Code39,
        data: "abc",
        bar_height: 80,
        hri: Hri::None,
        module: 3,
        x: 0,
        y: 0,
        width: 120,
        height: 80,
    }];
    assert!(matches!(
        Rasterizer::new(&painter)
            .draw(&profile, &BandImage::new(120, 80, &barcode))
            .unwrap_err(),
        RasterError::Content { part: 0, .. }
    ));
}

#[test]
fn a_bad_part_after_a_text_part_reports_its_index() {
    let painter = painter();
    let profile = profile();
    let parts = [
        cell_part("OK", style(), 0, 0, 24, 24),
        BandPart::Qr {
            data: "ABC",
            module: 0,
            ecc: Ecc::M,
            x: 0,
            y: 24,
            width: 21,
            height: 21,
        },
    ];
    let band = BandImage::new(24, 48, &parts);
    match Rasterizer::new(&painter).draw(&profile, &band) {
        Err(RasterError::Content { part, reason }) => {
            assert_eq!(part, 1, "the error names the second part");
            assert_eq!(reason, "qr module must be from 1 to 16");
        }
        other => panic!("expected a content error for the second part, got {other:?}"),
    }
}

#[test]
fn a_band_width_without_whole_bytes_is_a_render_error() {
    let painter = painter();
    let band = BandImage::new(10, 8, &[]);
    assert!(matches!(
        Rasterizer::new(&painter)
            .draw(&profile(), &band)
            .unwrap_err(),
        RasterError::Render(_)
    ));
}

/// The kind bits a band can hold.
const TEXT_KIND: u8 = 1;
const DIVIDER_KIND: u8 = 2;
const IMAGE_KIND: u8 = 4;
const QR_KIND: u8 = 8;
const BARCODE_KIND: u8 = 16;
const ALL_KINDS: u8 = TEXT_KIND | DIVIDER_KIND | IMAGE_KIND | QR_KIND | BARCODE_KIND;

/// Checks every part rectangle for ink and records the part kinds and scripts
/// that passed through the adapter.
struct Checking<'a> {
    inner: Rasterizer<'a>,
    kinds: Cell<u8>,
    shaped: Cell<bool>,
    cjk: Cell<bool>,
}

impl<'a> Checking<'a> {
    fn new(painter: &'a Painter) -> Self {
        Self {
            inner: Rasterizer::new(painter),
            kinds: Cell::new(0),
            shaped: Cell::new(false),
            cjk: Cell::new(false),
        }
    }
}

impl TextMeasure for Checking<'_> {
    fn measure_shaped(
        &self,
        text: &str,
        style: &TextStyle,
        profile: &Profile,
        fit: TextFit,
    ) -> MeasuredText {
        self.inner.measure_shaped(text, style, profile, fit)
    }
}

impl Rasterize for Checking<'_> {
    fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
        let bitmap = self.inner.draw(profile, band)?;
        assert_eq!(
            (bitmap.width(), bitmap.height()),
            (band.width, band.height),
            "the band draws at its exact size"
        );
        for part in band.parts {
            let (kind, x, y, width, height) = match part {
                BandPart::Text {
                    text,
                    mode,
                    x,
                    y,
                    width,
                    height,
                    ..
                } => {
                    if *mode == TextMode::Shaped {
                        self.shaped.set(true);
                    }
                    if text.contains('漢') {
                        self.cjk.set(true);
                    }
                    let kind = if text.chars().all(|character| character == '-') {
                        DIVIDER_KIND
                    } else {
                        TEXT_KIND
                    };
                    (kind, *x, *y, *width, *height)
                }
                BandPart::Image {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => (IMAGE_KIND, *x, *y, *width, *height),
                BandPart::Qr {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => (QR_KIND, *x, *y, *width, *height),
                BandPart::Barcode {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => (BARCODE_KIND, *x, *y, *width, *height),
                _ => continue,
            };
            assert!(
                rect_ink(&bitmap, x, y, width, height) > 0,
                "a part of kind {kind} leaves ink"
            );
            self.kinds.set(self.kinds.get() | kind);
        }
        Ok(bitmap)
    }
}

/// A Raster-mode document with every part kind and both script fixtures in one
/// row, spaced so the QR code and the barcode keep their quiet zones.
fn e2e_document() -> Document {
    let data = base64(&png_bytes(16, 12));
    let json = format!(
        r#"{{"schema":1,"root":{{"type":"row","style":{{"gap":30}},"children":[
        {{"type":"text","content":"TOT"}},
        {{"type":"divider","char":"-","style":{{"width":36}}}},
        {{"type":"image","data":"{data}","style":{{"width":18}}}},
        {{"type":"qr","data":"{QR_DATA}","module":3}},
        {{"type":"barcode","kind":"code128","data":"{BARCODE_DATA}","hri":"below"}},
        {{"type":"text","content":"في"}},
        {{"type":"text","content":"漢字"}}
    ]}}}}"#
    );
    Document::from_json(&json).expect("the end-to-end document is valid")
}

#[test]
fn a_raster_document_draws_and_scans_every_part_kind() {
    let profile = by_id("TM-T20III").unwrap();
    let document = e2e_document();
    let first = both();
    let checking = Checking::new(&first);
    let ops = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &checking,
    )
    .unwrap();

    assert_eq!(
        checking.kinds.get(),
        ALL_KINDS,
        "one band holds text, a divider, an image, a QR code and a barcode, \
         and every part leaves ink"
    );
    assert!(checking.shaped.get(), "the fixture holds shaped Arabic");
    assert!(checking.cjk.get(), "the fixture holds CJK text");

    let page = render_with(&first, &ops, &profile).unwrap();
    assert_eq!(
        scan_bitmap(&page, &[BarcodeFormat::QR_CODE]).unwrap(),
        QR_DATA
    );
    assert_eq!(
        scan_bitmap(&page, &[BarcodeFormat::CODE_128]).unwrap(),
        BARCODE_DATA
    );

    let bytes = escpos::encode(&ops, &profile).unwrap();
    let second = both();
    let again = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Rasterizer::new(&second),
    )
    .unwrap();
    assert_eq!(again, ops, "two painters draw equal operations");
    assert_eq!(
        escpos::encode(&again, &profile).unwrap(),
        bytes,
        "two painters give equal bytes"
    );
    assert!(
        ops.iter().any(|op| matches!(op, Op::Raster(_))),
        "Raster mode prints the band as a raster image"
    );
}

#[test]
fn a_space_without_a_glyph_draws_as_a_blank_cell() {
    let painter = painter();
    let profile = profile();
    assert_eq!(
        painter.missing_glyphs("A\u{1680}B", &style(), &profile),
        ['\u{1680}']
    );
    let member = [cell_part("A\u{1680}B", style(), 0, 0, 72, 24)];
    let space = [cell_part("A B", style(), 0, 0, 72, 24)];
    let drawn = Rasterizer::new(&painter)
        .draw(&profile, &BandImage::new(bytes(72), 24, &member))
        .unwrap();
    let blank = Rasterizer::new(&painter)
        .draw(&profile, &BandImage::new(bytes(72), 24, &space))
        .unwrap();
    assert_eq!(drawn.data(), blank.data());
    assert!(ink(&drawn) > 0);
}

#[test]
fn a_two_cell_space_without_a_glyph_draws_as_two_blank_cells() {
    let painter = painter();
    let profile = profile();
    let member = [cell_part("A\u{3000}B", style(), 0, 0, 72, 24)];
    let space = [cell_part("A  B", style(), 0, 0, 72, 24)];
    let drawn = Rasterizer::new(&painter)
        .draw(&profile, &BandImage::new(bytes(72), 24, &member))
        .unwrap();
    let blank = Rasterizer::new(&painter)
        .draw(&profile, &BandImage::new(bytes(72), 24, &space))
        .unwrap();
    assert_eq!(drawn.data(), blank.data());
    assert!(ink(&drawn) > 0);
}

#[test]
fn an_overflow_message_names_the_text_the_caller_wrote() {
    let painter = painter();
    let profile = profile();
    let text = "p\u{1680}q";
    let substituted = "p q";
    let ink = painter.shaped_ink(substituted, &style(), &profile).unwrap();
    let (height, baseline) = height_with_short_descent(&painter, substituted);
    let width = measure(&painter, substituted, &style()).width;
    let parts = [shaped_part(text, style(), 0, 0, width, height)];
    let band = BandImage::new(bytes(width), height, &parts);
    let error = Rasterizer::new(&painter).draw(&profile, &band).unwrap_err();
    match error {
        RasterError::Content { part, reason } => {
            assert_eq!(part, 0);
            assert_eq!(
                reason,
                format!(
                    "shaped text line '{text}' needs {} dots below the baseline \
                     but its box has {}",
                    ink.below,
                    height - baseline
                )
            );
        }
        other => panic!("expected a content error, got {other:?}"),
    }
}

#[test]
fn the_quiet_margin_columns_are_blank() {
    let painter = painter();
    let profile = by_id("POS-5890").unwrap();
    let document = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"Pay"},
            {"type":"qr","data":"hi","module":6}]}}"#,
    )
    .unwrap();

    struct Quiet<'a> {
        inner: Rasterizer<'a>,
    }

    impl TextMeasure for Quiet<'_> {
        fn measure_shaped(
            &self,
            text: &str,
            style: &TextStyle,
            profile: &Profile,
            fit: TextFit,
        ) -> MeasuredText {
            self.inner.measure_shaped(text, style, profile, fit)
        }
    }

    impl Rasterize for Quiet<'_> {
        fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            let bitmap = self.inner.draw(profile, band)?;
            for x in 36..60 {
                for y in 0..bitmap.height() {
                    assert!(!bitmap.get(x, y), "column {x} holds ink at row {y}");
                }
            }
            Ok(bitmap)
        }
    }

    let ops = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Raster),
        &Quiet {
            inner: Rasterizer::new(&painter),
        },
    )
    .unwrap();
    assert!(ops.iter().any(|op| matches!(op, Op::Raster(_))));
}

#[test]
fn a_shaped_row_is_remeasured() {
    let mut painter = Painter::new().unwrap();
    painter.add_font_data(thai_data()).unwrap();
    let profile = by_id("POS-5890").unwrap();
    let document = Document::from_json(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"ร้าน"},
            {"type":"row","children":[
                {"type":"barcode","kind":"code128","data":"ABC-123"},
                {"type":"text","content":"AB"}]}]}}"#,
    )
    .unwrap();

    struct Counting<'a> {
        inner: Rasterizer<'a>,
        measures: Cell<usize>,
    }

    impl TextMeasure for Counting<'_> {
        fn measure_shaped(
            &self,
            text: &str,
            style: &TextStyle,
            profile: &Profile,
            fit: TextFit,
        ) -> MeasuredText {
            self.measures.set(self.measures.get() + 1);
            self.inner.measure_shaped(text, style, profile, fit)
        }
    }

    impl Rasterize for Counting<'_> {
        fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            self.inner.draw(profile, band)
        }
    }

    let n = {
        let counting = Counting {
            inner: Rasterizer::new(&painter),
            measures: Cell::new(0),
        };
        let _ = layout_with(&document, &profile, &counting);
        counting.measures.get()
    };
    let counting = Counting {
        inner: Rasterizer::new(&painter),
        measures: Cell::new(0),
    };
    let ops = to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &counting,
    )
    .expect("the shaped row prints via pass 2");
    assert!(ops.iter().any(|op| matches!(op, Op::Raster(_))));
    assert_eq!(counting.measures.get(), 2 * n);
}

#[test]
fn a_shaped_row_that_fails_keeps_the_last_error() {
    let mut painter = Painter::new().unwrap();
    painter.add_font_data(thai_data()).unwrap();
    let profile = by_id("POS-5890").unwrap();
    let document = Document::from_json(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"ร้าน"},
            {"type":"row","children":[
                {"type":"barcode","kind":"code128","data":"ABC-123"},
                {"type":"text","content":"ABCD","style":{"wrap":false}}]},
            {"type":"text","content":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
             "style":{"wrap":false}}]}}"#,
    )
    .unwrap();

    struct Counting<'a> {
        inner: Rasterizer<'a>,
        measures: Cell<usize>,
    }

    impl TextMeasure for Counting<'_> {
        fn measure_shaped(
            &self,
            text: &str,
            style: &TextStyle,
            profile: &Profile,
            fit: TextFit,
        ) -> MeasuredText {
            self.measures.set(self.measures.get() + 1);
            self.inner.measure_shaped(text, style, profile, fit)
        }
    }

    impl Rasterize for Counting<'_> {
        fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            self.inner.draw(profile, band)
        }
    }

    let n = {
        let counting = Counting {
            inner: Rasterizer::new(&painter),
            measures: Cell::new(0),
        };
        let _ = layout_with(&document, &profile, &counting);
        counting.measures.get()
    };
    let counting = Counting {
        inner: Rasterizer::new(&painter),
        measures: Cell::new(0),
    };
    match to_ops_with(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
        &counting,
    ) {
        Err(slipkit_core::Error::Unsupported {
            reason: message, ..
        }) => {
            assert_eq!(message, "a text line is wider than its box");
        }
        other => panic!("expected an unsupported error, got {other:?}"),
    }
    assert_eq!(counting.measures.get(), 2 * n);
}

#[test]
fn a_short_shaped_line_keeps_its_center_and_right_alignment() {
    let painter = naskh();
    let profile = profile();
    let height = 30u16;
    for align in [TextAlign::Center, TextAlign::Right] {
        let style = shaped_style(align);
        let measured = measure(&painter, IN_WORD, &style);
        let width = measured.width + 24;
        let parts = [shaped_part(IN_WORD, style, 0, 0, width, height)];
        let band = BandImage::new(bytes(width), height, &parts);
        let bitmap = Rasterizer::new(&painter).draw(&profile, &band).unwrap();

        let shift = match align {
            TextAlign::Center => u32::from(width - measured.width) / 2,
            TextAlign::Right => u32::from(width - measured.width),
            TextAlign::Left => 0,
        };
        assert!(shift > 0, "the line is shorter than its box");

        let mut direct = Bitmap::new(bytes(width), height).unwrap();
        painter.draw_shaped_text(
            &mut direct,
            IN_WORD,
            &style,
            &profile,
            Point {
                x: i32::try_from(shift).unwrap(),
                y: 0,
            },
            TextOptions {
                clip: Some(Rect {
                    x: 0,
                    y: 0,
                    width: u32::from(width),
                    height: u32::from(height),
                }),
                line_height: Some(height),
            },
        );
        assert_eq!(
            bitmap.data(),
            direct.data(),
            "{align:?} draws at its indent, not at the left edge"
        );
        let leftmost = (0..width)
            .find(|&x| (0..height).any(|y| bitmap.get(x, y)))
            .expect("the line inks");
        assert!(leftmost > 0, "{align:?} leaves the left edge blank");
    }
}
