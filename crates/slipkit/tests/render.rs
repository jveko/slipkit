//! Drawing printer bytes through the facade.
#![cfg(all(
    feature = "preview",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

use slipkit::{Document, Encoder, Error, RenderMode, UnknownSpan, profile};

fn document() -> Document {
    Document::from_json(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"qr","data":"hi"},
            {"type":"feed","lines":2}
        ]}}"#,
    )
    .unwrap()
}

#[test]
fn render_matches_preview_for_the_same_bytes() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document();
    let encoder = Encoder::new(&profile);
    let bytes = encoder.encode(&document).unwrap().bytes;
    let rendered = encoder.render(&bytes).unwrap();
    assert_eq!(rendered.png, encoder.preview(&document).unwrap());
    assert!(rendered.unknown.is_empty());
}

#[test]
fn render_reports_unknown_bytes_with_their_offset() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document();
    let encoder = Encoder::new(&profile);
    let base = encoder.encode(&document).unwrap().bytes;
    let mut bytes = base.clone();
    bytes.extend_from_slice(&[0x1B, 0x69]);
    let rendered = encoder.render(&bytes).unwrap();
    assert_eq!(
        rendered.unknown,
        vec![UnknownSpan {
            at: base.len(),
            bytes: vec![0x1B, 0x69],
        }]
    );
    assert_eq!(rendered.png, encoder.render(&base).unwrap().png);
}

#[test]
fn render_ignores_options() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document();
    let raster = Encoder::new(&profile)
        .mode(RenderMode::Raster)
        .encode(&document)
        .unwrap()
        .bytes;
    let native = Encoder::new(&profile).mode(RenderMode::Native);
    assert_eq!(
        native.render(&raster).unwrap().png,
        Encoder::new(&profile).render(&raster).unwrap().png
    );
}

#[test]
fn a_page_too_tall_is_a_render_error() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let feeds = [r#"{"type":"feed","lines":255}"#; 300].join(",");
    let document = Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{feeds}]}}}}"#
    ))
    .unwrap();
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    match Encoder::new(&profile).render(&bytes) {
        Err(Error::Render { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, "the page is taller than 65535 dots");
        }
        other => panic!("expected Error::Render, got {other:?}"),
    }
}

#[test]
fn render_draws_with_the_encoder_painter() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let bytes = Encoder::new(&profile).encode(&document()).unwrap().bytes;
    let face = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../slipkit-render/testdata/IBMPlexMono-Regular.ttf"
    ))
    .expect("the checked-in face loads");
    let painter = slipkit::Painter::with_font_data(face).expect("the face parses");
    let drawn = Encoder::new(&profile).painter(&painter);
    assert_ne!(
        drawn.render(&bytes).unwrap().png,
        Encoder::new(&profile).render(&bytes).unwrap().png
    );
}
