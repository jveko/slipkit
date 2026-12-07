//! Facade tests without the `raster` feature.
//!
//! Without a rasterizer the facade exposes no painter, no preview function and
//! only the core `encode`, which rejects raster output.

#![cfg(not(feature = "raster"))]

use slipkit::profile::{Capabilities, Media, MediaKind, Protocol};
use slipkit::{Document, Error, Options, Profile, RenderMode, encode};

fn profile() -> Profile {
    Profile {
        id: String::from("example"),
        name: String::from("Example"),
        vendor: String::from("Example"),
        notes: String::new(),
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
    let bytes = encode(
        &document(),
        &profile(),
        &Options::default().mode(RenderMode::Auto),
    )
    .unwrap();
    assert!(bytes.starts_with(b"\x1B@"));
}

#[test]
fn raster_mode_needs_a_rasterizer() {
    match encode(
        &document(),
        &profile(),
        &Options::default().mode(RenderMode::Raster),
    ) {
        Err(Error::Unsupported {
            reason: message, ..
        }) => {
            assert_eq!(message, "raster output needs a rasterizer")
        }
        other => panic!("expected Unsupported, got {other:?}"),
    }
}
