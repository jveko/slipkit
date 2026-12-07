//! Facade tests without the `raster` feature.
//!
//! Without a rasterizer the facade exposes no painter and no preview, and
//! `Encoder` rejects raster output.

#![cfg(not(feature = "raster"))]

use slipkit::profile::{Capabilities, Media, MediaKind, Protocol};
use slipkit::{Document, Encoder, Error, Profile, RenderMode};

fn profile() -> Profile {
    Profile {
        id: String::from("example"),
        name: String::from("Example"),
        vendor: String::from("Example"),
        notes: String::new(),
        aliases: Vec::new(),
        protocol: Protocol::EscPos,
        media: Media {
            kind: MediaKind::Roll,
            dpi: Some(203),
            width_mm: None,
            width_dots: Some(576),
        },
        fonts: Vec::new(),
        code_pages: Vec::new(),
        caps: Capabilities {
            bit_image_raster: true,
            ..Capabilities::default()
        },
    }
}

fn document() -> Document {
    Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#)
        .expect("test document is valid")
}

#[test]
fn a_native_document_encodes() {
    let output = Encoder::new(&profile()).encode(&document()).unwrap();
    assert!(output.bytes.starts_with(b"\x1B@"));
}

#[test]
fn raster_mode_needs_a_rasterizer() {
    match Encoder::new(&profile())
        .mode(RenderMode::Raster)
        .encode(&document())
    {
        Err(Error::Unsupported {
            reason: message, ..
        }) => {
            assert_eq!(message, "raster output needs a rasterizer")
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}

#[test]
fn a_drawn_band_needs_a_rasterizer_and_names_the_node() {
    let document = Document::from_json(r#"{"schema":1,"root":{"type":"image","data":"AAAA"}}"#)
        .expect("test document is valid");
    match Encoder::new(&profile()).encode(&document) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path.as_deref(), Some("root"));
            assert_eq!(reason, "an image needs raster output");
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}
