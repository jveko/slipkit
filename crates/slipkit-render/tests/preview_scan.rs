//! Preview scan tests.
#![cfg(feature = "bundled-font")]

mod common;

use rxing::BarcodeFormat;
use slipkit_core::profile::{Profile, by_id};
use slipkit_core::protocol::Op;
use slipkit_core::protocol::escpos::decode;
use slipkit_core::{Document, Options, RenderMode, encode, to_ops_with};
use slipkit_render::{Painter, Rasterizer, render_png};

fn profile() -> Profile {
    by_id("TM-T88V").unwrap()
}

/// Lowers a document for a Star profile with the render rasterizer, then
/// renders the assembled operations to a page PNG.
///
/// The fallback bands print as raster chunks of at most 48 rows, so the page
/// joins them back into one symbol. The Star profile renders directly because
/// the preview facade asks for an ESC/POS profile.
fn star_page(profile: &Profile, json: &str) -> Vec<u8> {
    let document = Document::from_json(json).expect("test document is valid");
    let painter = Painter::new().expect("the bundled font loads");
    let ops = to_ops_with(
        &document,
        profile,
        &Options::default().mode(RenderMode::Auto),
        &Rasterizer::new(&painter),
    )
    .expect("the fallback draws");
    assert!(
        !ops.iter()
            .any(|op| matches!(op, Op::Qr { .. } | Op::Barcode { .. })),
        "the code must fall back to raster, not print natively"
    );
    render_png(&ops, profile).expect("the page renders")
}

/// Encodes a document, decodes it back to operations, renders the preview PNG
/// and scans the PNG for the given format.
fn scan(json: &str, format: BarcodeFormat) -> String {
    let document = Document::from_json(json).expect("test document is valid");
    let profile = profile();
    let bytes = encode(
        &document,
        &profile,
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    let ops = decode(&bytes, &profile);
    let png = render_png(&ops, &profile).unwrap();
    common::scan_png(&png, &[format]).unwrap()
}

#[test]
fn qr_in_the_preview_scans_back() {
    let data = "https://example.com/r/123";
    for ecc in ["l", "m", "q", "h"] {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"column","children":[
                {{"type":"qr","data":"{data}","module":6,"ecc":"{ecc}","style":{{"align_self":"center"}}}},
                {{"type":"feed","lines":2}}
            ]}}}}"#
        );
        assert_eq!(scan(&json, BarcodeFormat::QR_CODE), data, "ecc {ecc}");
    }
}

#[test]
fn barcodes_in_the_preview_scan_back() {
    let cases = [
        ("code128", "ABC-123", BarcodeFormat::CODE_128),
        ("code128", "12345678", BarcodeFormat::CODE_128),
        ("ean13", "5901234123457", BarcodeFormat::EAN_13),
        ("ean8", "96385074", BarcodeFormat::EAN_8),
        ("upca", "123456789012", BarcodeFormat::UPC_A),
        ("code39", "ABC-123", BarcodeFormat::CODE_39),
        ("itf", "123456", BarcodeFormat::ITF),
    ];
    for (kind, data, format) in cases {
        let json = format!(
            r#"{{"schema":1,"root":{{"type":"column","children":[
                {{"type":"barcode","kind":"{kind}","data":"{data}","hri":"below","style":{{"align_self":"center"}}}},
                {{"type":"feed","lines":2}}
            ]}}}}"#
        );
        assert_eq!(scan(&json, format), data, "{kind} {data}");
    }
}

#[test]
fn star_auto_fallback_codes_scan_back() {
    let barcode = String::from("ABC-123");
    let qr = String::from("https://example.com/r/123");
    let long = "A".repeat(300);
    // One code per page: the raster fallback splits a band into 48-row
    // chunks, and the page joins them back into one symbol.
    let cases = [
        (
            "TSP100IV",
            r#"{"schema":1,"root":{"type":"barcode","kind":"code128","data":"ABC-123","hri":"above","style":{"align_self":"center"}}}"#.to_string(),
            BarcodeFormat::CODE_128,
            barcode,
        ),
        (
            "TSP100IV",
            r#"{"schema":1,"root":{"type":"qr","data":"https://example.com/r/123","module":9,"style":{"align_self":"center"}}}"#.to_string(),
            BarcodeFormat::QR_CODE,
            qr,
        ),
        (
            "SM-L200",
            format!(r#"{{"schema":1,"root":{{"type":"qr","data":"{long}","ecc":"l","module":5}}}}"#),
            BarcodeFormat::QR_CODE,
            long,
        ),
    ];
    for (id, json, format, payload) in cases {
        let png = star_page(&by_id(id).unwrap(), &json);
        assert_eq!(
            common::scan_png(&png, &[format]).unwrap(),
            payload,
            "{id} fallback"
        );
    }
}
