//! Facade tests for a painter that cannot load its face.
//!
//! These build only with `raster` and `builtin-profiles`, and without
//! `bundled-font`, so the default painter fails to load.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    not(feature = "bundled-font")
))]

use slipkit::{Document, Error, RenderMode, encode, profile};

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
    match encode(&document, &profile, RenderMode::Auto) {
        Err(Error::Render { reason, .. }) => assert!(
            reason.contains("no bundled font"),
            "the reason names the missing font: {reason}"
        ),
        other => panic!("the shaped band needs a font, got {other:?}"),
    }
}
