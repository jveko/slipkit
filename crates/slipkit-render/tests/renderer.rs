//! Page renderer tests.
#![cfg(feature = "bundled-font")]

mod common;

use slipkit_core::layout::{MeasuredText, TextFit, TextMeasure, TextStyle};
use slipkit_core::model::{BarcodeKind, CutMode, Ecc, Hri, TextAlign};
use slipkit_core::profile::{Capabilities, Media, MediaKind, PrinterFont, Profile, Protocol};
use slipkit_core::protocol::escpos;
use slipkit_core::protocol::{Bitmap, Op};
use slipkit_core::raster::{BandImage, RasterError, Rasterize};
use slipkit_core::{Document, Options, RenderMode, encode, profile, to_ops_with};
use slipkit_render::{
    BarcodeSpec, Error, Painter, Point, Rasterizer, render, render_png, render_png_with,
    render_with,
};

use crate::common::art;

fn profile_by_id(id: &str) -> Profile {
    profile::by_id(id).unwrap()
}

fn bitmap_from(ops: &[Op], id: &str) -> Bitmap {
    render(ops, &profile_by_id(id)).unwrap()
}

/// Every row that holds ink.
fn rows(bitmap: &Bitmap) -> Vec<u16> {
    (0..bitmap.height())
        .filter(|&y| (0..bitmap.width()).any(|x| bitmap.get(x, y)))
        .collect()
}

/// Every black dot, as (x, y).
fn ink(bitmap: &Bitmap) -> Vec<(u16, u16)> {
    (0..bitmap.height())
        .flat_map(|y| (0..bitmap.width()).map(move |x| (x, y)))
        .filter(|&(x, y)| bitmap.get(x, y))
        .collect()
}

/// The first column that holds ink.
fn first_ink_column(bitmap: &Bitmap) -> u16 {
    (0..bitmap.width())
        .find(|&x| (0..bitmap.height()).any(|y| bitmap.get(x, y)))
        .expect("the bitmap has ink")
}

/// A fully black bitmap with the given size.
fn black(width: u16, height: u16) -> Bitmap {
    Bitmap::from_data(
        width,
        height,
        vec![0xff; usize::from(width / 8) * usize::from(height)],
    )
    .unwrap()
}

fn profile_with(width_dots: Option<u16>, columns: Option<u16>) -> Profile {
    let fonts = columns
        .map(|columns| {
            vec![PrinterFont {
                index: 0,
                name: String::from("Font A"),
                columns,
                cell_width: None,
                cell_height: None,
            }]
        })
        .unwrap_or_default();
    Profile {
        id: String::from("test"),
        name: String::from("test"),
        vendor: String::from("test"),
        notes: String::new(),
        aliases: Vec::new(),
        protocol: Protocol::EscPos,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: None,
            width_dots,
        },
        fonts,
        code_pages: Vec::new(),
        caps: Capabilities::default(),
    }
}

fn qr(data: &str, module: u8) -> Op {
    Op::Qr {
        data: String::from(data),
        module,
        ecc: Ecc::M,
    }
}

fn barcode(kind: BarcodeKind, data: &str, height: u8, hri: Hri) -> Op {
    barcode_module(kind, data, height, hri, 3)
}

fn barcode_module(kind: BarcodeKind, data: &str, height: u8, hri: Hri, module: u8) -> Op {
    Op::Barcode {
        kind,
        data: String::from(data),
        height,
        hri,
        module,
    }
}

#[test]
fn codes_align() {
    let profile = profile_by_id("generic-80mm");
    let painter = Painter::new().unwrap();
    let paper = 576u16;

    let mut probe = Bitmap::new(640, 400).unwrap();
    let qr_size = painter
        .draw_qr(&mut probe, "ABC", 3, Ecc::M, Point::default())
        .unwrap();
    let left = bitmap_from(
        &[Op::Init, Op::Align(TextAlign::Left), qr("ABC", 3)],
        "generic-80mm",
    );
    let center = bitmap_from(
        &[Op::Init, Op::Align(TextAlign::Center), qr("ABC", 3)],
        "generic-80mm",
    );
    let right = bitmap_from(
        &[Op::Init, Op::Align(TextAlign::Right), qr("ABC", 3)],
        "generic-80mm",
    );
    let offset = first_ink_column(&left);
    assert_eq!(
        first_ink_column(&center),
        offset + (paper - u16::try_from(qr_size.width).unwrap()) / 2
    );
    assert_eq!(
        first_ink_column(&right),
        offset + paper - u16::try_from(qr_size.width).unwrap()
    );

    let spec = BarcodeSpec {
        kind: BarcodeKind::Code128,
        data: "ABC-123",
        height: 80,
        hri: Hri::None,
        module: 3,
    };
    let mut probe = Bitmap::new(640, 128).unwrap();
    let bars = painter
        .draw_barcode(&mut probe, &spec, &profile, Point::default())
        .unwrap();
    let left = bitmap_from(
        &[
            Op::Init,
            Op::Align(TextAlign::Left),
            barcode(BarcodeKind::Code128, "ABC-123", 80, Hri::None),
        ],
        "generic-80mm",
    );
    let center = bitmap_from(
        &[
            Op::Init,
            Op::Align(TextAlign::Center),
            barcode(BarcodeKind::Code128, "ABC-123", 80, Hri::None),
        ],
        "generic-80mm",
    );
    let right = bitmap_from(
        &[
            Op::Init,
            Op::Align(TextAlign::Right),
            barcode(BarcodeKind::Code128, "ABC-123", 80, Hri::None),
        ],
        "generic-80mm",
    );
    let offset = first_ink_column(&left);
    assert_eq!(
        first_ink_column(&center),
        offset + (paper - u16::try_from(bars.width).unwrap()) / 2
    );
    assert_eq!(
        first_ink_column(&right),
        offset + paper - u16::try_from(bars.width).unwrap()
    );
}

#[test]
fn text_alignment_moves_the_line() {
    let line = |align| {
        bitmap_from(
            &[
                Op::Init,
                Op::Align(align),
                Op::Text(String::from("X")),
                Op::LineFeed,
            ],
            "generic-80mm",
        )
    };
    assert!(first_ink_column(&line(TextAlign::Left)) < 24);
    assert!(first_ink_column(&line(TextAlign::Center)) > 200);
    assert!(first_ink_column(&line(TextAlign::Right)) > 400);

    let right = bitmap_from(
        &[
            Op::Init,
            Op::Align(TextAlign::Right),
            Op::Text(String::from("X")),
            Op::LineFeed,
        ],
        "TM-T88V",
    );
    assert!(first_ink_column(&right) > 498);
}

#[test]
fn line_spacing_and_feeds_move_the_cursor() {
    let bitmap = bitmap_from(
        &[Op::Init, Op::FeedLines(2), Op::Raster(black(8, 1))],
        "generic-80mm",
    );
    assert_eq!(rows(&bitmap), vec![68]);

    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::LineSpacing(10),
            Op::LineFeed,
            Op::Raster(black(8, 1)),
        ],
        "generic-80mm",
    );
    assert_eq!(rows(&bitmap), vec![10]);
}

#[test]
fn motion_units_scale_dots() {
    let one = bitmap_from(
        &[Op::Init, Op::FeedDots(255), Op::Raster(black(8, 1))],
        "generic-80mm",
    );
    assert_eq!(rows(&one), vec![255]);

    let scaled = bitmap_from(
        &[
            Op::Init,
            Op::MotionUnits {
                horizontal: 203,
                vertical: 101,
            },
            Op::FeedDots(255),
            Op::Raster(black(8, 1)),
        ],
        "generic-80mm",
    );
    assert_eq!(rows(&scaled), vec![513]);

    let zero = bitmap_from(
        &[
            Op::Init,
            Op::MotionUnits {
                horizontal: 0,
                vertical: 0,
            },
            Op::FeedDots(255),
            Op::Raster(black(8, 1)),
        ],
        "generic-80mm",
    );
    assert_eq!(rows(&zero), vec![255]);
}

#[test]
fn init_resets_state_and_keeps_the_position() {
    let kept = bitmap_from(
        &[
            Op::Init,
            Op::FeedDots(50),
            Op::Init,
            Op::Raster(black(8, 1)),
        ],
        "generic-80mm",
    );
    assert_eq!(rows(&kept), vec![50]);

    let second = bitmap_from(
        &[
            Op::Init,
            Op::Size {
                width: 8,
                height: 8,
            },
            Op::Text(String::from("M")),
            Op::LineFeed,
            Op::FeedDots(200),
            Op::Init,
            Op::Text(String::from("M")),
            Op::LineFeed,
        ],
        "generic-80mm",
    );
    assert_eq!(second.height(), 426);
    let second_ink: Vec<(u16, u16)> = ink(&second)
        .into_iter()
        .filter(|(_, y)| *y >= 392)
        .collect();
    assert!(!second_ink.is_empty());
    assert!(
        second_ink.iter().all(|(x, _)| *x < 24),
        "reset must restore the normal character size"
    );
    assert!(second_ink.iter().all(|(_, y)| *y < 426));
}

#[test]
fn tall_text_feeds_its_height() {
    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::Size {
                width: 2,
                height: 2,
            },
            Op::Text(String::from("X")),
            Op::LineFeed,
        ],
        "TM-T88V",
    );
    assert_eq!(bitmap.height(), 48);
}

#[test]
fn mixed_sizes_share_one_baseline() {
    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::Text(String::from("A")),
            Op::Size {
                width: 2,
                height: 2,
            },
            Op::Text(String::from("B")),
            Op::LineFeed,
        ],
        "TM-T88V",
    );
    assert_eq!(bitmap.height(), 48);
    let dots = ink(&bitmap);
    assert!(!dots.is_empty());
    assert!(dots.iter().all(|&(_, y)| y < 48), "ink is clipped");
    let small: Vec<u16> = dots
        .iter()
        .filter(|&&(x, _)| x < 12)
        .map(|&(_, y)| y)
        .collect();
    let large: Vec<u16> = dots
        .iter()
        .filter(|&&(x, _)| x >= 12)
        .map(|&(_, y)| y)
        .collect();
    assert!(!small.is_empty(), "the size 1 A drew no ink");
    assert!(!large.is_empty(), "the size 2 B drew no ink");
    assert!(
        large.iter().min() < small.iter().min(),
        "the size 2 B must start above the size 1 A"
    );
}

#[test]
fn feed_lines_zero_after_tall_text_feeds_its_height() {
    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::Size {
                width: 2,
                height: 2,
            },
            Op::Text(String::from("X")),
            Op::FeedLines(0),
            Op::Size {
                width: 1,
                height: 1,
            },
            Op::Text(String::from("Y")),
            Op::LineFeed,
        ],
        "TM-T88V",
    );
    assert_eq!(bitmap.height(), 48 + 30);
}

#[test]
fn a_graphic_after_text_starts_on_the_next_line() {
    let bitmap = bitmap_from(
        &[Op::Init, Op::Text(String::from("X")), qr("ABC", 3)],
        "generic-80mm",
    );
    let ink_rows = rows(&bitmap);
    assert!(ink_rows.iter().any(|&row| row >= 34));
    assert!(
        ink_rows.iter().all(|&row| !(24..34).contains(&row)),
        "the graphic must not overlap the text line"
    );
}

#[test]
fn consecutive_rasters_abut() {
    let bitmap = bitmap_from(
        &[Op::Init, Op::Raster(black(8, 8)), Op::Raster(black(8, 8))],
        "generic-80mm",
    );
    assert_eq!(rows(&bitmap), (0..16).collect::<Vec<_>>());
}

#[test]
fn raster_honors_alignment() {
    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::Align(TextAlign::Center),
            Op::Raster(black(8, 1)),
        ],
        "generic-80mm",
    );
    assert_eq!(first_ink_column(&bitmap), (576 - 8) / 2);
}

#[test]
fn out_of_range_codes_are_clamped() {
    let ok = render(
        &[
            Op::Init,
            qr("ABC", 0),
            barcode(BarcodeKind::Code128, "ABC-123", 0, Hri::None),
        ],
        &profile_by_id("generic-80mm"),
    );
    assert!(ok.is_ok());
}

#[test]
fn an_invalid_qr_draws_a_placeholder() {
    let bitmap = bitmap_from(&[Op::Init, qr("", 3)], "generic-80mm");
    assert_eq!(bitmap.height(), 63);
    let dots = ink(&bitmap);
    assert!(!dots.is_empty());
    assert!(dots.len() < 63 * 63, "the placeholder is a solid square");
    assert!(
        dots.iter()
            .all(|&(x, y)| x == 0 || y == 0 || x == 62 || y == 62),
        "every placeholder dot must lie on the outline"
    );
    for edge in [0u16, 62] {
        assert!(dots.iter().any(|&(x, _)| x == edge), "column {edge}");
        assert!(dots.iter().any(|&(_, y)| y == edge), "row {edge}");
    }
}

#[test]
fn an_invalid_barcode_draws_a_placeholder() {
    let ops = [
        Op::Init,
        barcode(BarcodeKind::Ean13, "5901234123450", 80, Hri::None),
        Op::Raster(black(8, 1)),
    ];
    let bitmap = bitmap_from(&ops, "generic-80mm");
    assert_eq!(rows(&bitmap).last(), Some(&80));
    assert!(!ink(&bitmap).is_empty());

    let with_text = [
        Op::Init,
        barcode(BarcodeKind::Ean13, "5901234123450", 80, Hri::Below),
        Op::Raster(black(8, 1)),
    ];
    let bitmap = bitmap_from(&with_text, "generic-80mm");
    assert_eq!(rows(&bitmap).last(), Some(&104));
}

#[test]
fn page_draws_the_barcode_module() {
    let width = |module: u8| {
        let bitmap = bitmap_from(
            &[
                Op::Init,
                barcode_module(BarcodeKind::Code128, "ABC-123", 80, Hri::None, module),
            ],
            "generic-80mm",
        );
        let first = first_ink_column(&bitmap);
        let last = (0..bitmap.width())
            .rev()
            .find(|&x| (0..bitmap.height()).any(|y| bitmap.get(x, y)))
            .unwrap();
        u32::from(last - first + 1)
    };
    let three = width(3);
    let two = width(2);
    assert_eq!((three, two), (336, 224));
    assert_eq!(two * 3, three * 2);
}

#[test]
fn a_foreign_barcode_module_draws_a_placeholder() {
    let profile = profile_by_id("generic-80mm");
    let bytes = [
        0x1D, 0x77, 7, 0x1D, 0x68, 80, 0x1D, 0x48, 0, 0x1D, 0x6B, 68, 7, b'9', b'6', b'3', b'8',
        b'5', b'0', b'7',
    ];
    let ops = escpos::decode(&bytes, &profile);
    let bitmap = bitmap_from(&ops, "generic-80mm");
    let dots = ink(&bitmap);
    assert!(!dots.is_empty());
    assert!(
        dots.iter()
            .all(|&(x, y)| x == 0 || y == 0 || x == 299 || y == 79),
        "every placeholder dot must lie on the outline"
    );
}

#[test]
fn drawer_and_unknown_change_nothing() {
    let bitmap = bitmap_from(
        &[
            Op::Init,
            Op::Drawer {
                pin: 2,
                on_ms: 100,
                off_ms: 500,
            },
            Op::Unknown(b"zz".to_vec()),
        ],
        "generic-80mm",
    );
    assert!(ink(&bitmap).is_empty());
    assert_eq!(bitmap.height(), 1);
}

#[test]
fn cut_draws_a_marker() {
    let cut = bitmap_from(&[Op::Init, Op::Cut(CutMode::Partial)], "generic-80mm");
    assert_eq!(cut.height(), 8);
    let ink_rows = rows(&cut);
    assert!(!ink_rows.is_empty());
    assert!(ink_rows.iter().all(|&row| row < 8));

    let after_text = bitmap_from(
        &[
            Op::Init,
            Op::Text(String::from("X")),
            Op::Cut(CutMode::Partial),
        ],
        "generic-80mm",
    );
    assert_eq!(after_text.height(), 42);
    assert!(rows(&after_text).contains(&34));
}

#[test]
fn tear_off_draws_the_cut_marker() {
    let tear = bitmap_from(&[Op::Init, Op::TearOff], "generic-80mm");
    let cut = bitmap_from(&[Op::Init, Op::Cut(CutMode::Partial)], "generic-80mm");
    assert_eq!(tear.height(), cut.height());
    assert_eq!(rows(&tear), rows(&cut));
}

#[test]
fn page_width_falls_back() {
    let set = bitmap_from(&[Op::Init], "generic-80mm");
    assert_eq!(set.width(), 576);

    let columns = render(&[Op::Init], &profile_with(None, Some(48))).unwrap();
    assert_eq!(columns.width(), 576);

    let fallback = render(&[Op::Init], &profile_with(None, None)).unwrap();
    assert_eq!(fallback.width(), 384);
}

#[test]
fn an_oversized_page_is_an_error() {
    let mut ops = vec![Op::Init];
    ops.extend(std::iter::repeat_n(Op::FeedDots(255), 300));
    let error = render(&ops, &profile_by_id("generic-80mm")).unwrap_err();
    assert!(matches!(error, Error::PageTooLarge));
}

const FULL_FIXTURE: &str = r#"{"schema":1,"root":{"type":"column","style":{"gap":8},"children":[
  {"type":"text","content":"KOPI SENJA","style":{"size":[2,2],"bold":true,"align":"center"}},
  {"type":"divider","char":"="},
  {"type":"row","style":{"justify":"space-between"},"children":[
    {"type":"text","content":"Latte x2","style":{"width":"70%"}},
    {"type":"text","content":"56.000","style":{"width":"12ch","align":"right"}}]},
  {"type":"qr","data":"https://example.com/r/123","module":6,"ecc":"m"},
  {"type":"barcode","kind":"code128","data":"ABC-123","height":80,"hri":"below"},
  {"type":"feed","lines":2},
  {"type":"cut","mode":"partial"}]}}"#;

const CODE_FREE_FIXTURE: &str = r#"{"schema":1,"root":{"type":"column","style":{"gap":8},"children":[
  {"type":"text","content":"KOPI SENJA","style":{"size":[2,2],"bold":true,"align":"center"}},
  {"type":"divider","char":"="},
  {"type":"row","style":{"justify":"space-between"},"children":[
    {"type":"text","content":"Latte x2","style":{"width":"70%"}},
    {"type":"text","content":"56.000","style":{"width":"12ch","align":"right"}}]},
  {"type":"feed","lines":2},
  {"type":"cut","mode":"partial"}]}}"#;

fn preview_ops(json: &str, id: &str) -> Vec<Op> {
    let profile = profile_by_id(id);
    let document = Document::from_json(json).unwrap();
    let bytes = encode(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    escpos::decode(&bytes, &profile)
}

#[test]
fn preview_dot_grid_snapshots() {
    let tm_t88v = bitmap_from(&preview_ops(FULL_FIXTURE, "TM-T88V"), "TM-T88V");
    insta::assert_snapshot!("tm_t88v", art(&tm_t88v));

    let generic_80mm = bitmap_from(
        &preview_ops(CODE_FREE_FIXTURE, "generic-80mm"),
        "generic-80mm",
    );
    insta::assert_snapshot!("generic_80mm", art(&generic_80mm));

    let generic_58mm = bitmap_from(
        &preview_ops(CODE_FREE_FIXTURE, "generic-58mm"),
        "generic-58mm",
    );
    insta::assert_snapshot!("generic_58mm", art(&generic_58mm));
}

#[test]
fn render_with_uses_the_supplied_painter() {
    let profile = profile_by_id("TM-T88V");
    let ops = preview_ops(FULL_FIXTURE, "TM-T88V");
    let painter = Painter::new().unwrap();
    assert_eq!(
        render_with(&painter, &ops, &profile).unwrap(),
        render(&ops, &profile).unwrap()
    );
}

#[test]
fn png_pixels_match_the_bitmap() {
    let profile = profile_by_id("generic-80mm");
    let ops = [
        Op::Init,
        Op::Text(String::from("PNG")),
        Op::LineFeed,
        Op::Cut(CutMode::Partial),
    ];
    let bitmap = render(&ops, &profile).unwrap();
    let png = render_png(&ops, &profile).unwrap();
    let painter = Painter::new().unwrap();
    assert_eq!(render_png_with(&painter, &ops, &profile).unwrap(), png);

    let image = image::load_from_memory(&png).unwrap().to_luma8();
    assert_eq!(image.width(), u32::from(bitmap.width()));
    assert_eq!(image.height(), u32::from(bitmap.height()));
    for y in 0..bitmap.height() {
        for x in 0..bitmap.width() {
            let expected = if bitmap.get(x, y) { 0 } else { 255 };
            assert_eq!(
                image.get_pixel(u32::from(x), u32::from(y)).0[0],
                expected,
                "pixel ({x}, {y})"
            );
        }
    }
}

#[test]
fn text_mode_setup_ops_decode_and_do_not_change_the_picture() {
    let profile = profile_by_id("TM-T88V");
    let plain = [
        Op::Init,
        Op::Text(String::from("A")),
        Op::LineFeed,
        Op::Text(String::from("B")),
    ];
    let setup = [
        Op::Init,
        Op::KanjiMode(true),
        Op::InternationalCharacterSet(15),
        Op::Text(String::from("A")),
        Op::LineFeed,
        Op::Text(String::from("B")),
    ];
    let bytes = escpos::encode(&setup, &profile).unwrap();
    assert_eq!(escpos::decode(&bytes, &profile), setup);
    assert_eq!(
        render(&plain, &profile).unwrap().data(),
        render(&setup, &profile).unwrap().data()
    );
}

#[test]
fn a_qr_and_code_row_emits_raster() {
    use core::cell::Cell;

    struct Counting<'a> {
        inner: Rasterizer<'a>,
        draws: Cell<usize>,
    }

    impl TextMeasure for Counting<'_> {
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

    impl Rasterize for Counting<'_> {
        fn draw(&self, profile: &Profile, band: &BandImage<'_>) -> Result<Bitmap, RasterError> {
            self.draws.set(self.draws.get() + 1);
            self.inner.draw(profile, band)
        }
    }

    let painter = Painter::new().unwrap();
    let counting = Counting {
        inner: Rasterizer::new(&painter),
        draws: Cell::new(0),
    };
    let json = r#"{"schema":1,"root":{"type":"row","style":{"gap":8},"children":[
        {"type":"qr","data":"hi","module":6},
        {"type":"barcode","kind":"code128","data":"ABC-123"}]}}"#;
    let document = Document::from_json(json).unwrap();
    let ops = to_ops_with(
        &document,
        &profile_by_id("POS-5890"),
        &Options::default().mode(RenderMode::Auto),
        &counting,
    )
    .unwrap();
    assert!(!ops.iter().any(|op| matches!(op, Op::Barcode { .. })));
    assert!(ops.iter().any(|op| matches!(op, Op::Raster(_))));
    assert_eq!(counting.draws.get(), 1);
}

#[test]
fn the_default_advance_comes_from_the_profile() {
    let star = profile_by_id("TSP100IV");
    let page = render(
        &[Op::Init, Op::Text(String::from("A")), Op::LineFeed],
        &star,
    )
    .unwrap();
    assert_eq!(page.height(), 32);
    let epson = profile_by_id("TM-T20III");
    let page = render(
        &[Op::Init, Op::Text(String::from("A")), Op::LineFeed],
        &epson,
    )
    .unwrap();
    assert_eq!(page.height(), 34);
}

#[test]
fn a_feed_line_uses_the_profiles_line_advance() {
    let star = profile_by_id("TSP100IV");
    let page = render(&[Op::Init, Op::FeedLines(2)], &star).unwrap();
    assert_eq!(page.height(), 64);
    let epson = profile_by_id("TM-T20III");
    let page = render(&[Op::Init, Op::FeedLines(2)], &epson).unwrap();
    assert_eq!(page.height(), 68);
}

#[test]
fn a_restored_line_advance_uses_the_profile() {
    let star = profile_by_id("TSP100IV");
    let page = render(
        &[
            Op::Init,
            Op::LineSpacing(48),
            Op::LineSpacingDefault,
            Op::Text(String::from("A")),
            Op::LineFeed,
        ],
        &star,
    )
    .unwrap();
    assert_eq!(page.height(), 32);
}

#[test]
fn a_three_millimeter_line_feeds_24_dots() {
    let star = profile_by_id("TSP100IV");
    let page = render(
        &[
            Op::Init,
            Op::LineSpacing(24),
            Op::Text(String::from("A")),
            Op::LineFeed,
        ],
        &star,
    )
    .unwrap();
    assert_eq!(page.height(), 24);
}
