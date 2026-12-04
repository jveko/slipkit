//! Preview scan tests.
#![cfg(feature = "bundled-font")]

mod common;

use rxing::BarcodeFormat;
use slipkit_core::profile::{Profile, by_id};
use slipkit_core::protocol::escpos::decode;
use slipkit_core::{Document, RenderMode, encode};
use slipkit_render::render_png;

fn profile() -> Profile {
    by_id("TM-T88V").unwrap()
}

/// Encodes a document, decodes it back to operations, renders the preview PNG
/// and scans the PNG for the given format.
fn scan(json: &str, format: BarcodeFormat) -> String {
    let document = Document::from_json(json).expect("test document is valid");
    let profile = profile();
    let bytes = encode(&document, &profile, RenderMode::Auto).unwrap();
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
