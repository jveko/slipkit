//! Symbol drawing tests.
#![cfg(feature = "bundled-font")]

mod common;

use rxing::BarcodeFormat;
use slipkit_core::layout::layout;
use slipkit_core::model::{Barcode, BarcodeKind, Container, Document, Ecc, Hri, Node, Qr, Style};
use slipkit_core::profile::{Profile, by_id};
use slipkit_core::protocol::Bitmap;
use slipkit_render::{BarcodeSpec, Error, Painter, Point, Size};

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
    kind: BarcodeKind,
    data: &str,
    hri: Hri,
) -> Result<(Bitmap, Size), Error> {
    let spec = BarcodeSpec {
        kind,
        data,
        height: 80,
        hri,
    };
    let mut bitmap = Bitmap::new(640, 260).unwrap();
    let size = painter.draw_barcode(&mut bitmap, &spec, &profile(), Point { x: 32, y: 32 })?;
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
fn layout_width(kind: BarcodeKind, data: &str) -> u32 {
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
    u32::from(layout(&document, &profile()).leaves[0].width)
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
        let (bitmap, size) = barcode_bitmap(&painter, kind, data, Hri::None).unwrap();
        assert_eq!(size.height, 80);
        if data == "12345678" {
            assert_eq!(size.width, 369);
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
        let (_, size) = barcode_bitmap(&painter, kind, data, Hri::None).unwrap();
        assert_eq!(size.width, layout_width(kind, data), "{kind:?} {data}");
        if data == "12345678" {
            assert_eq!(size.width / 3, 123);
        }
    }
}

#[test]
fn code39_rejects_outside_its_alphabet() {
    let painter = painter();
    for data in ["abc", "a{b}", "*", "*ABC", "", "**"] {
        assert!(
            matches!(
                barcode_bitmap(&painter, BarcodeKind::Code39, data, Hri::None),
                Err(Error::Symbol(_))
            ),
            "{data:?}"
        );
    }

    let (delimited, delimited_size) =
        barcode_bitmap(&painter, BarcodeKind::Code39, "*ABC*", Hri::None).unwrap();
    let (plain, plain_size) =
        barcode_bitmap(&painter, BarcodeKind::Code39, "ABC", Hri::None).unwrap();
    assert_eq!(delimited_size, plain_size);
    assert_eq!(art(&delimited), art(&plain));
}

#[test]
fn hri_rows_add_height() {
    let painter = painter();
    let heights = [Hri::None, Hri::Below, Hri::Both].map(|hri| {
        barcode_bitmap(&painter, BarcodeKind::Code128, "ABC-123", hri)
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
        (BarcodeKind::Code128, "é"),
    ] {
        let spec = BarcodeSpec {
            kind,
            data,
            height: 80,
            hri: Hri::None,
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
    };
    assert!(matches!(
        painter.draw_barcode(&mut bitmap, &spec, &profile, Point { x: 0, y: 0 }),
        Err(Error::Symbol(_))
    ));
}
