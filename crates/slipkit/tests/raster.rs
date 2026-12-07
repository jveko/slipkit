//! Facade raster tests.
//!
//! These build only with the `preview`, `raster`, `builtin-profiles` and
//! `bundled-font` features.

#![cfg(all(
    feature = "preview",
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

use slipkit_core::protocol::Op;

use slipkit::{Document, Encoder, Error, Painter, RenderMode, profile};

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

/// A painter with the checked-in CJK subset as a fallback face.
fn cjk_painter() -> Painter {
    let data = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../slipkit-render/testdata/mplus1code-cjk-subset.otf"
    ))
    .expect("the CJK subset is checked in");
    Painter::with_font_data(data).expect("the subset parses")
}

#[test]
fn plain_encode_names_the_character_the_bundled_font_lacks() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#);
    let error = Encoder::new(&profile).encode(&document).unwrap_err();
    match error {
        Error::Invalid { path, reason } => {
            assert!(
                reason.contains('漢'),
                "the reason names the missing character: {reason}"
            );
            assert!(
                path.contains("content"),
                "the path names the text content: {path}"
            );
        }
        other => panic!("expected Invalid, got {other:?}"),
    }
}

#[test]
fn a_caller_painter_draws_the_band_the_native_path_cannot_print() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let painter = cjk_painter();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"text","content":"漢字"}
        ]}}"#,
    );
    let bytes = Encoder::new(&profile)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let rasters = ops.iter().filter(|op| matches!(op, Op::Raster(_))).count();
    assert_eq!(rasters, 1, "only the CJK band prints as a raster image");
    assert!(
        !ops.iter()
            .any(|op| matches!(op, Op::Text(text) if text.contains('漢'))),
        "the CJK band never prints as native text"
    );
    let hello = ops
        .iter()
        .position(|op| matches!(op, Op::Text(text) if text == "Hello"))
        .expect("the Latin band keeps native text");
    let raster = ops
        .iter()
        .position(|op| matches!(op, Op::Raster(_)))
        .expect("the CJK band prints as a raster image");
    assert!(hello < raster, "the raster band comes after the text band");
}

#[test]
fn raster_mode_draws_every_band() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let painter = cjk_painter();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"text","content":"漢字"}
        ]}}"#,
    );
    let bytes = Encoder::new(&profile)
        .painter(&painter)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let rasters = ops.iter().filter(|op| matches!(op, Op::Raster(_))).count();
    assert_eq!(rasters, 2, "both bands print as raster images");
    assert!(
        !ops.iter().any(|op| matches!(op, Op::Text(_))),
        "no band prints as native text"
    );
}

#[test]
fn a_caller_painter_preview_returns_a_png_of_the_paper() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let painter = cjk_painter();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"漢字"}}"#);
    let png = Encoder::new(&profile)
        .painter(&painter)
        .preview(&document)
        .unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    let page = image::load_from_memory(&png).unwrap();
    assert_eq!(page.width(), 512);
    assert!(page.height() > 0);
}

#[test]
fn a_caller_painter_preview_matches_the_render_of_its_auto_output() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let painter = cjk_painter();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"text","content":"漢字"}
        ]}}"#,
    );
    let bytes = Encoder::new(&profile)
        .painter(&painter)
        .mode(RenderMode::Auto)
        .encode(&document)
        .unwrap()
        .bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let expected = slipkit_render::render_png_with(&painter, &ops, &profile).unwrap();
    let png = Encoder::new(&profile)
        .painter(&painter)
        .preview(&document)
        .unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert_eq!(png, expected, "the preview draws the auto output");
}

#[test]
fn preview_is_the_render_of_the_auto_output() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#);
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let painter = Painter::new().unwrap();
    let expected = slipkit_render::render_png_with(&painter, &ops, &profile).unwrap();
    let png = Encoder::new(&profile).preview(&document).unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
    assert_eq!(png, expected);
}
