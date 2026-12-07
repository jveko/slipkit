//! Preview tests for the facade.

#![cfg(all(
    feature = "preview",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

use slipkit::{Document, Encoder, Error, profile};

fn document(json: &str) -> Document {
    Document::from_json(json).expect("test document is valid")
}

#[test]
fn preview_is_render_of_the_encoded_bytes() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document(
        r#"{"schema":1,"root":{"type":"column","children":[
            {"type":"text","content":"Hello"},
            {"type":"feed","lines":2},
            {"type":"cut"}
        ]}}"#,
    );
    let bytes = Encoder::new(&profile).encode(&document).unwrap().bytes;
    let ops = slipkit_core::protocol::escpos::decode(&bytes, &profile);
    let expected = slipkit_render::render_png(&ops, &profile).unwrap();
    assert_eq!(Encoder::new(&profile).preview(&document).unwrap(), expected);
}

#[test]
fn preview_has_the_paper_width() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#);
    let png = Encoder::new(&profile).preview(&document).unwrap();
    let page = image::load_from_memory(&png).unwrap();
    assert_eq!(page.width(), 512);
    assert!(page.height() > 0);
}

#[test]
fn an_image_document_fails_like_encode() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"image","data":"AAAA","width":8}}"#);
    let encode_error = Encoder::new(&profile).encode(&document).unwrap_err();
    let preview_error = Encoder::new(&profile).preview(&document).unwrap_err();
    match (encode_error, preview_error) {
        (
            Error::Invalid {
                path: encode_path,
                reason: encode_reason,
            },
            Error::Invalid {
                path: preview_path,
                reason: preview_reason,
            },
        ) => {
            assert_eq!(encode_path, preview_path);
            assert_eq!(encode_reason, preview_reason);
            assert!(encode_path.ends_with(".data"));
        }
        (encode_error, preview_error) => {
            panic!("expected Invalid from both, got {encode_error:?} and {preview_error:?}");
        }
    }
}

#[test]
fn a_page_too_tall_is_a_render_error() {
    let feeds = [r#"{"type":"feed","lines":255}"#; 300].join(",");
    let document = document(&format!(
        r#"{{"schema":1,"root":{{"type":"column","children":[{feeds}]}}}}"#
    ));
    let profile = profile::by_id("TM-T88V").unwrap();
    let error = Encoder::new(&profile).preview(&document).unwrap_err();
    match error {
        Error::Render { path, reason } => {
            assert_eq!(path, None);
            assert_eq!(reason, "the page is taller than 65535 dots");
        }
        other => panic!("expected Error::Render, got {other:?}"),
    }
}

#[test]
fn star_preview_needs_an_escpos_profile() {
    let profile = profile::by_id("TSP100IV").unwrap();
    let document = document(r#"{"schema":1,"root":{"type":"text","content":"Hello"}}"#);
    let expected = "preview needs an ESC/POS profile";
    match Encoder::new(&profile).preview(&document) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, expected);
        }
        other => panic!("expected Unsupported from preview, got {other:?}"),
    }
    let painter = slipkit::Painter::new().expect("the bundled font loads");
    match Encoder::new(&profile).painter(&painter).preview(&document) {
        Err(Error::Unsupported { path, reason }) => {
            assert_eq!(path, None);
            assert_eq!(reason, expected);
        }
        other => panic!("expected Unsupported from the caller painter, got {other:?}"),
    }
}

#[test]
fn a_star_document_error_comes_before_the_preview_guard() {
    let profile = profile::by_id("TSP100IV").unwrap();
    let painter = slipkit::Painter::new().expect("the bundled font loads");
    let document = document(r#"{"schema":1,"root":{"type":"image","data":"AAAA","width":8}}"#);
    match Encoder::new(&profile).painter(&painter).preview(&document) {
        Err(Error::Invalid { path, .. }) => assert!(path.ends_with(".data")),
        other => panic!("expected Invalid, got {other:?}"),
    }
}
