//! Facade StarPRNT tests.
//!
//! Every band is encoded through the profile's protocol, and a band the native
//! command set cannot print falls back to a raster image the Star encoder can
//! send.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

use slipkit::{Document, Encoder, RenderMode, profile};

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn cjk_falls_back_to_raster_on_a_star_profile() {
    let profile = profile::by_id("TSP100IV").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#);
    let bytes = Encoder::new(&profile)
        .painter(&common::fallback_painter())
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
    assert!(
        contains(&bytes, &[0x1B, 0x1D, 0x53, 0x01]),
        "the CJK band prints through the Star raster command"
    );
}

#[test]
fn sm_l200_prints_compressed_raster() {
    let profile = profile::by_id("SM-L200").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#);
    let bytes = Encoder::new(&profile)
        .painter(&common::fallback_painter())
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
    assert!(
        contains(&bytes, &[0x1B, 0x1D, 0x58]),
        "the band uses ESC GS X"
    );
}

#[test]
fn a_star_document_with_native_codes_encodes() {
    let profile = profile::by_id("TSP100IV").unwrap();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"qr","data":"AB","module":6,"ecc":"m"},
            {"type":"barcode","kind":"code128","data":"A%1","height":80}
        ]}}"#,
    );
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    assert!(
        bytes.starts_with(b"\x1B@\x1Bz\x01"),
        "the output starts with the Star initialization"
    );
    assert!(contains(&bytes, b"Hello"), "the text prints natively");
    assert!(
        contains(
            &bytes,
            &[
                0x1B, 0x1D, 0x79, 0x53, 0x30, 0x02, 0x1B, 0x1D, 0x79, 0x53, 0x31, 0x01, 0x1B, 0x1D,
                0x79, 0x53, 0x32, 0x06, 0x1B, 0x1D, 0x79, 0x44, 0x32, 0x01, 0x03, 0x02, 0x00, 0x41,
                0x42, 0x1B, 0x1D, 0x79, 0x50,
            ]
        ),
        "the QR symbol prints through the Star QR commands"
    );
    assert!(
        contains(
            &bytes,
            &[
                0x1B, 0x62, 0x06, 0x02, 0x02, 0x50, 0x25, 0x37, 0x41, 0x25, 0x30, 0x31, 0x1E,
            ]
        ),
        "the Code 128 symbol prints through the Star barcode command"
    );
}
