//! Facade tests for a painter that cannot load its face.
//!
//! These build only with `raster` and `builtin-profiles`, and without
//! `bundled-font`, so the default painter fails to load.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    not(feature = "bundled-font")
))]

use slipkit::{Document, Encoder, Error, RenderMode, profile};

#[test]
fn a_missing_bundled_font_is_a_render_error() {
    let profile = profile::by_id("TM-T88V").unwrap();
    // Without a painter the measurement could be zero wide, and a zero-width
    // band would be skipped, so the fallback measures one dot wide to make the
    // draw report the load error.
    let document = Document::from_json(
        r#"{"schema":1,"root":{"type":"row","children":[
            {"type":"text","content":"في"}
        ]}}"#,
    )
    .expect("the test document is valid");
    match Encoder::new(&profile).encode(&document) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert!(
                reason.contains("no bundled font"),
                "the reason names the missing font: {reason}"
            );
        }
        other => panic!("the shaped band needs a font, got {other:?}"),
    }
}

#[test]
fn raster_mode_without_a_font_fails_before_encoding() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#)
        .expect("the test document is valid");
    match Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document)
    {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert!(
                reason.contains("no bundled font"),
                "the reason names the missing font: {reason}"
            );
        }
        other => panic!("raster mode needs the painter, got {other:?}"),
    }
}

#[test]
fn an_encoder_raster_mode_fails_before_lowering_without_a_font() {
    let profile = profile::by_id("TM-T88V").unwrap();
    // An empty payload fails validation, so this document reaches a render
    // error only when the painter is created before lowering.
    let document = slipkit::Document::new(slipkit::Node::Qr(slipkit::model::Qr {
        data: String::new(),
        module: None,
        ecc: None,
        style: slipkit::model::Style::default(),
    }));
    match slipkit::Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document)
    {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert!(
                reason.contains("no bundled font"),
                "the reason names the missing font: {reason}"
            );
        }
        other => panic!("raster mode needs the painter, got {other:?}"),
    }
}

#[cfg(feature = "preview")]
#[test]
fn an_encoder_preview_without_a_font_is_a_render_error() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#)
        .expect("the test document is valid");
    // The text prints natively, so encoding never touches the painter. The
    // preview then needs it to draw, and the mapping reports the load error.
    match slipkit::Encoder::new(&profile).preview(&document) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert!(
                reason.contains("no bundled font"),
                "the reason names the missing font: {reason}"
            );
        }
        other => panic!("the preview needs the painter, got {other:?}"),
    }
}

#[cfg(feature = "preview")]
#[test]
fn a_render_without_a_font_is_a_render_error() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = Document::from_json(r#"{"schema":1,"root":{"type":"text","content":"Hi"}}"#)
        .expect("the test document is valid");
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    match Encoder::new(&profile).render(&bytes) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert!(
                reason.contains("no bundled font"),
                "the reason names the missing font: {reason}"
            );
        }
        other => panic!("render needs the painter, got {other:?}"),
    }
}
