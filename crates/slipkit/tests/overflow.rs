//! Text overflow on the shaped and raster paths.

#![cfg(all(
    feature = "raster",
    feature = "builtin-profiles",
    feature = "bundled-font"
))]

mod common;

fn arabic_painter() -> slipkit::Painter {
    slipkit::Painter::with_font_data(common::naskh_data()).expect("the Naskh subset parses")
}

fn shaped_row(overflow: &str, width: Option<&str>) -> slipkit::Document {
    let width = width
        .map(|w| format!(r#","width":"{w}""#))
        .unwrap_or_default();
    slipkit::Document::from_json(&format!(
        r#"{{"schema":1,"root":{{"type":"row","children":[
        {{"type":"text","content":"مرحبا بالعالم","style":{{"overflow":"{overflow}"{width}}}}},
        {{"type":"text","content":"12.000","style":{{"width":"42ch","flex_shrink":0}}}}]}}}}"#
    ))
    .unwrap()
}

#[test]
fn a_shaped_name_in_a_row_ellipsizes_without_a_width() {
    let painter = arabic_painter();
    let profile = slipkit::profile::by_id("TM-T20III").unwrap();
    let out = slipkit::Encoder::new(&profile)
        .painter(&painter)
        .encode(&shaped_row("ellipsis", None))
        .unwrap();
    assert!(
        out.report
            .substitutions
            .iter()
            .any(|s| matches!(s.kind, slipkit::SubstitutionKind::TextEllipsized))
    );
}

#[test]
fn a_shaped_name_in_a_row_clips_without_a_width() {
    let painter = arabic_painter();
    let profile = slipkit::profile::by_id("TM-T20III").unwrap();
    let out = slipkit::Encoder::new(&profile)
        .painter(&painter)
        .encode(&shaped_row("clip", None))
        .unwrap();
    assert!(
        out.report
            .substitutions
            .iter()
            .any(|s| matches!(s.kind, slipkit::SubstitutionKind::TextClipped))
    );
}

#[test]
fn a_shaped_name_in_a_narrow_box_clips() {
    let painter = arabic_painter();
    let profile = slipkit::profile::by_id("TM-T20III").unwrap();
    let out = slipkit::Encoder::new(&profile)
        .painter(&painter)
        .encode(&shaped_row("clip", Some("6ch")))
        .unwrap();
    assert!(
        out.report
            .substitutions
            .iter()
            .any(|s| matches!(s.kind, slipkit::SubstitutionKind::TextClipped))
    );
}

#[cfg(feature = "preview")]
#[test]
fn a_clipped_receipt_previews() {
    let painter = slipkit::Painter::new().unwrap();
    let doc = slipkit::Document::from_json(
        r#"{"schema":1,"root":{"type":"text",
        "content":"Kopi Senja Special","style":{"width":"12ch","overflow":"clip"}}}"#,
    )
    .unwrap();
    let profile = slipkit::profile::by_id("TM-T88V").unwrap();
    let png = slipkit::Encoder::new(&profile)
        .painter(&painter)
        .preview(&doc)
        .unwrap();
    assert_eq!(&png[..4], b"\x89PNG");
}
