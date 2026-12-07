//! Symbol drawing tests.
#![cfg(feature = "bundled-font")]

mod common;

use rxing::BarcodeFormat;
use slipkit_core::barcode::barcode_width;
use slipkit_core::layout::layout;
use slipkit_core::model::{Barcode, BarcodeKind, Container, Document, Ecc, Hri, Node, Qr, Style};
use slipkit_core::profile::{Profile, by_id};
use slipkit_core::protocol::{Bitmap, Op};
use slipkit_core::{Options, RenderMode, to_ops_with};
use slipkit_render::{BarcodeSpec, Error, Painter, Point, Rasterizer, Size};

use crate::common::{art, scan_bitmap};

fn painter() -> Painter {
    Painter::new().unwrap()
}

fn profile() -> Profile {
    by_id("generic-80mm").unwrap()
}

fn qr_bitmap(painter: &Painter, data: &str, module: u8, ecc: Ecc) -> (Bitmap, Size) {
    let mut bitmap = Bitmap::new(400, 400).unwrap();
    let size = painter
        .draw_qr(&mut bitmap, data, module, ecc, Point { x: 32, y: 32 })
        .unwrap();
    (bitmap, size)
}

fn barcode_bitmap(
    painter: &Painter,
    profile: &Profile,
    kind: BarcodeKind,
    data: &str,
    hri: Hri,
) -> Result<(Bitmap, Size), Error> {
    barcode_bitmap_at(painter, profile, kind, data, hri, 3)
}

fn barcode_bitmap_at(
    painter: &Painter,
    profile: &Profile,
    kind: BarcodeKind,
    data: &str,
    hri: Hri,
    module: u8,
) -> Result<(Bitmap, Size), Error> {
    let spec = BarcodeSpec {
        kind,
        data,
        height: 80,
        hri,
        module,
    };
    let mut bitmap = Bitmap::new(640, 260).unwrap();
    let size = painter.draw_barcode(&mut bitmap, &spec, profile, Point { x: 32, y: 32 })?;
    Ok((bitmap, size))
}

fn barcode_format(kind: BarcodeKind) -> BarcodeFormat {
    match kind {
        BarcodeKind::Code128 => BarcodeFormat::CODE_128,
        BarcodeKind::Ean13 => BarcodeFormat::EAN_13,
        BarcodeKind::Ean8 => BarcodeFormat::EAN_8,
        BarcodeKind::Upca => BarcodeFormat::UPC_A,
        BarcodeKind::Code39 => BarcodeFormat::CODE_39,
        BarcodeKind::Itf => BarcodeFormat::ITF,
        _ => unreachable!("every symbology is listed"),
    }
}

/// The width that layout gives a barcode node.
fn layout_width(profile: &Profile, kind: BarcodeKind, data: &str) -> u32 {
    let document = Document::new(Node::Column(Container {
        style: Style::default(),
        children: vec![Node::Barcode(Barcode {
            kind,
            data: data.to_string(),
            height: Some(80),
            hri: Some(Hri::None),
            style: Style::default(),
        })],
    }));
    u32::from(layout(&document, profile).leaves[0].width)
}

/// The ink width of the raster bitmaps in an op list.
fn raster_ink_width(ops: &[Op]) -> u16 {
    let mut first = u16::MAX;
    let mut last = 0u16;
    for op in ops {
        let Op::Raster(bitmap) = op else { continue };
        for x in 0..bitmap.width() {
            if (0..bitmap.height()).any(|y| bitmap.get(x, y)) {
                first = first.min(x);
                last = last.max(x);
            }
        }
    }
    assert_ne!(first, u16::MAX, "the raster holds ink");
    last + 1 - first
}

/// The side that layout gives a QR node.
fn qr_layout_side(data: &str, module: u8, ecc: Ecc) -> u32 {
    let document = Document::new(Node::Column(Container {
        style: Style::default(),
        children: vec![Node::Qr(Qr {
            data: data.to_string(),
            module: Some(module),
            ecc: Some(ecc),
            style: Style::default(),
        })],
    }));
    u32::from(layout(&document, &profile()).leaves[0].width)
}

#[test]
fn qr_decodes_at_every_ecc_level() {
    let painter = painter();
    for ecc in [Ecc::L, Ecc::M, Ecc::Q, Ecc::H] {
        let (bitmap, size) = qr_bitmap(&painter, "https://example.com/r/123", 6, ecc);
        assert_eq!(size.width, size.height);
        assert_eq!(
            scan_bitmap(&bitmap, &[BarcodeFormat::QR_CODE]).unwrap(),
            "https://example.com/r/123"
        );
    }
}

#[test]
fn qr_uses_the_printer_bytes_without_eci() {
    let painter = painter();
    let long = format!("{}é", "a".repeat(16));
    for (data, side) in [("https://ex.com/é", 21), (&long, 25)] {
        let (bitmap, size) = qr_bitmap(&painter, data, 6, Ecc::L);
        assert_eq!(size.width, side * 6);
        assert_eq!(size.width, qr_layout_side(data, 6, Ecc::L));
        assert_eq!(
            scan_bitmap(&bitmap, &[BarcodeFormat::QR_CODE]).unwrap(),
            data
        );
    }
}

#[test]
fn qr_rejects_bad_parameters() {
    let painter = painter();
    let mut bitmap = Bitmap::new(400, 400).unwrap();
    for (data, module) in [("ABC", 0), ("ABC", 17), ("", 6)] {
        assert!(matches!(
            painter.draw_qr(&mut bitmap, data, module, Ecc::M, Point { x: 0, y: 0 }),
            Err(Error::Symbol(_))
        ));
    }
}

#[test]
fn qr_numeric_payload_is_not_wider_than_the_estimate() {
    let painter = painter();
    let data = "12345678901234567890";
    let (_, size) = qr_bitmap(&painter, data, 6, Ecc::L);
    assert!(size.width <= qr_layout_side(data, 6, Ecc::L));
}

#[test]
fn every_symbology_scans_back() {
    let painter = painter();
    let cases = [
        (BarcodeKind::Code128, "ABC-123"),
        (BarcodeKind::Code128, "12345678"),
        (BarcodeKind::Ean13, "5901234123457"),
        (BarcodeKind::Ean8, "96385074"),
        (BarcodeKind::Upca, "123456789012"),
        (BarcodeKind::Code39, "ABC-123"),
        (BarcodeKind::Itf, "123456"),
    ];
    for (kind, data) in cases {
        let (bitmap, size) = barcode_bitmap(&painter, &profile(), kind, data, Hri::None).unwrap();
        assert_eq!(size.height, 80);
        if data == "12345678" {
            assert_eq!(size.width, 237);
        }
        assert_eq!(
            scan_bitmap(&bitmap, &[barcode_format(kind)]).unwrap(),
            data,
            "{kind:?} {data}"
        );
    }
}

#[test]
fn drawn_width_equals_the_layout_box() {
    let painter = painter();
    let cases = [
        (BarcodeKind::Code128, "ABC-123"),
        (BarcodeKind::Code128, "12345678"),
        (BarcodeKind::Ean13, "5901234123457"),
        (BarcodeKind::Ean8, "96385074"),
        (BarcodeKind::Upca, "123456789012"),
        (BarcodeKind::Code39, "ABC-123"),
        (BarcodeKind::Itf, "123456"),
    ];
    for (kind, data) in cases {
        let (_, size) = barcode_bitmap(&painter, &profile(), kind, data, Hri::None).unwrap();
        assert_eq!(
            size.width,
            layout_width(&profile(), kind, data),
            "{kind:?} {data}"
        );
        if data == "12345678" {
            assert_eq!(size.width / 3, 79);
        }
    }
}

#[test]
fn module_two_scales_every_symbol() {
    let painter = painter();
    let profile = profile();
    let cases = [
        (BarcodeKind::Code128, "ABC-123"),
        (BarcodeKind::Code128, "12345678"),
        (BarcodeKind::Ean13, "5901234123457"),
        (BarcodeKind::Ean8, "96385074"),
        (BarcodeKind::Upca, "123456789012"),
        (BarcodeKind::Code39, "ABC-123"),
        (BarcodeKind::Itf, "123456"),
    ];
    for (kind, data) in cases {
        let (bitmap, size) =
            barcode_bitmap_at(&painter, &profile, kind, data, Hri::None, 2).unwrap();
        assert_eq!(
            size.width,
            u32::from(barcode_width(kind, data, 2, &profile)),
            "{kind:?} {data}"
        );
        assert_eq!(
            scan_bitmap(&bitmap, &[barcode_format(kind)]).unwrap(),
            data,
            "{kind:?} {data}"
        );
    }
}

#[test]
fn ean13_at_module_five_is_475_dots() {
    let painter = painter();
    let (_, size) = barcode_bitmap_at(
        &painter,
        &profile(),
        BarcodeKind::Ean13,
        "910000000000",
        Hri::None,
        5,
    )
    .unwrap();
    assert_eq!(size.width, 475);
}

#[test]
fn modules_outside_the_protocol_range_are_errors() {
    let painter = painter();
    let starprnt = by_id("TSP100IV").unwrap();
    assert!(matches!(
        barcode_bitmap_at(&painter, &starprnt, BarcodeKind::Code39, "AB", Hri::None, 5),
        Err(Error::Symbol(_))
    ));
    assert!(matches!(
        barcode_bitmap_at(
            &painter,
            &starprnt,
            BarcodeKind::Ean13,
            "590123412345",
            Hri::None,
            5
        ),
        Err(Error::Symbol(_))
    ));
    for module in [1u8, 7] {
        assert!(matches!(
            barcode_bitmap_at(
                &painter,
                &profile(),
                BarcodeKind::Ean13,
                "590123412345",
                Hri::None,
                module
            ),
            Err(Error::Symbol(_))
        ));
    }
}

#[test]
fn starprnt_module_two_uses_its_wide_element() {
    let painter = painter();
    let starprnt = by_id("TSP100IV").unwrap();
    let (_, code39) =
        barcode_bitmap_at(&painter, &starprnt, BarcodeKind::Code39, "AB", Hri::None, 2).unwrap();
    assert_eq!(code39.width, 126);
    let (_, itf) =
        barcode_bitmap_at(&painter, &starprnt, BarcodeKind::Itf, "1234", Hri::None, 2).unwrap();
    assert_eq!(itf.width, 90);
}

#[test]
fn code39_and_itf_draw_the_protocol_wide_element() {
    let painter = painter();
    let cases = [
        ("TM-T20III", 177u32, 126u32, 176u32),
        ("TSP600", 189, 135, 189),
        ("TSP100IV", 189, 135, 189),
    ];
    for (id, code39_width, itf_width, long_itf_width) in cases {
        let profile = by_id(id).unwrap();
        for (kind, data, width) in [
            (BarcodeKind::Code39, "AB", code39_width),
            (BarcodeKind::Itf, "1234", itf_width),
        ] {
            let (_, size) = barcode_bitmap(&painter, &profile, kind, data, Hri::None).unwrap();
            assert_eq!(size.width, width, "{id} {kind:?} drawn width");
            assert_eq!(
                size.width,
                layout_width(&profile, kind, data),
                "{id} {kind:?} layout width"
            );
        }

        let (code39, code39_size) =
            barcode_bitmap(&painter, &profile, BarcodeKind::Code39, "AB", Hri::None).unwrap();
        assert_eq!(
            scan_bitmap(&code39, &[BarcodeFormat::CODE_39]).unwrap(),
            "AB",
            "{id} Code39"
        );
        assert_eq!(code39_size.width, code39_width, "{id} Code39");

        // The ITF reader accepts six digits by default, so this case scans.
        let (itf, itf_size) =
            barcode_bitmap(&painter, &profile, BarcodeKind::Itf, "123456", Hri::None).unwrap();
        assert_eq!(
            scan_bitmap(&itf, &[BarcodeFormat::ITF]).unwrap(),
            "123456",
            "{id} Itf"
        );
        assert_eq!(itf_size.width, long_itf_width, "{id} Itf");
    }
}

#[test]
fn star_raster_uses_the_epson_wide_element() {
    let painter = painter();
    let profile = by_id("TSP600").unwrap();
    let cases = [
        ("code39", "AB", BarcodeKind::Code39, 177u16, 189u32),
        ("itf", "1234", BarcodeKind::Itf, 126, 135),
    ];
    for (name, data, kind, raster_width, native_width) in cases {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"barcode","kind":"{name}","data":"{data}","hri":"none"}}}}"#
        );
        let document = Document::from_json(&json).unwrap();
        let ops = to_ops_with(
            &document,
            &profile,
            &Options::default().mode(RenderMode::Raster),
            &Rasterizer::new(&painter),
        )
        .unwrap();
        assert_eq!(raster_ink_width(&ops), raster_width, "{kind:?} raster");
        assert_eq!(
            layout_width(&profile, kind, data),
            native_width,
            "{kind:?} native"
        );
    }
}

#[test]
fn a_centered_code39_page_uses_its_printed_width() {
    use slipkit_core::model::TextAlign;
    use slipkit_render::render;

    let profile = by_id("TM-T20III").unwrap();
    let ops = [
        Op::Init,
        Op::Align(TextAlign::Center),
        Op::Barcode {
            kind: BarcodeKind::Code39,
            data: String::from("AB"),
            height: 80,
            hri: Hri::None,
            module: 3,
        },
        Op::LineFeed,
    ];
    let page = render(&ops, &profile).unwrap();
    let first = (0..page.width())
        .find(|&x| (0..page.height()).any(|y| page.get(x, y)))
        .unwrap();
    assert_eq!(first, (576 - 177) / 2);
}

#[test]
fn code39_rejects_outside_its_alphabet() {
    let painter = painter();
    for data in ["abc", "a{b}", "*", "*ABC", "", "**"] {
        assert!(
            matches!(
                barcode_bitmap(&painter, &profile(), BarcodeKind::Code39, data, Hri::None),
                Err(Error::Symbol(_))
            ),
            "{data:?}"
        );
    }

    let (delimited, delimited_size) = barcode_bitmap(
        &painter,
        &profile(),
        BarcodeKind::Code39,
        "*ABC*",
        Hri::None,
    )
    .unwrap();
    let (plain, plain_size) =
        barcode_bitmap(&painter, &profile(), BarcodeKind::Code39, "ABC", Hri::None).unwrap();
    assert_eq!(delimited_size, plain_size);
    assert_eq!(art(&delimited), art(&plain));
}

#[test]
fn hri_rows_add_height() {
    let painter = painter();
    let heights = [Hri::None, Hri::Below, Hri::Both].map(|hri| {
        barcode_bitmap(&painter, &profile(), BarcodeKind::Code128, "ABC-123", hri)
            .unwrap()
            .1
            .height
    });
    assert_eq!(heights, [80, 104, 128]);
}

#[test]
fn bad_payloads_and_heights_are_errors() {
    let painter = painter();
    let profile = profile();
    let mut bitmap = Bitmap::new(640, 260).unwrap();

    for (kind, data) in [
        (BarcodeKind::Ean13, "5901234123450"),
        (BarcodeKind::Itf, "12345"),
        (BarcodeKind::Itf, "12x4"),
        (BarcodeKind::Itf, ""),
        (BarcodeKind::Code128, "é"),
    ] {
        let spec = BarcodeSpec {
            kind,
            data,
            height: 80,
            hri: Hri::None,
            module: 3,
        };
        assert!(
            matches!(
                painter.draw_barcode(&mut bitmap, &spec, &profile, Point { x: 0, y: 0 }),
                Err(Error::Symbol(_))
            ),
            "{kind:?} {data}"
        );
    }

    let spec = BarcodeSpec {
        kind: BarcodeKind::Code128,
        data: "ABC",
        height: 0,
        hri: Hri::None,
        module: 3,
    };
    assert!(matches!(
        painter.draw_barcode(&mut bitmap, &spec, &profile, Point { x: 0, y: 0 }),
        Err(Error::Symbol(_))
    ));
}
